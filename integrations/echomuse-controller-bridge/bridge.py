"""Forward one EchoMuse turn to the local Rust Core."""

import asyncio
import contextlib
import ipaddress
import json
import logging
from urllib.parse import urlsplit

from websockets.asyncio.client import connect
from websockets.exceptions import InvalidStatus, WebSocketException
from websockets.protocol import State


VOICE_PATH = "/v1/connect/voice"
MIC_FORMAT = "pcm16_mono_16000"
SPEAKER_FORMAT = "pcm16_mono_48000"
MAX_FRAME_BYTES = 8192
TURN_OUTCOMES = {"completed": "ok", "no_speech": "no_speech", "cancelled": "cancelled"}
CORE_ERRORS = {
    "invalid_message", "unsupported_audio", "audio_limit", "timeout",
    "provider_authentication", "provider_unavailable", "provider_response",
}
log = logging.getLogger("echomuse.echo_ai")
wire_log = logging.getLogger("echo_ai.wire")
wire_log.disabled = True


class VoiceError(Exception):
    pass


class UsageLimit(VoiceError):
    pass


class Interrupted(VoiceError):
    pass


def core_url(address: str) -> str:
    url = urlsplit(f"ws://{address}")
    if (url.username is not None or url.path or url.query or url.fragment
            or not ipaddress.ip_address(url.hostname or "").is_loopback or not url.port):
        raise ValueError("Core address must be a loopback IP and port")
    return f"ws://{url.netloc}{VOICE_PATH}"


class CoreVoiceBackend:
    def __init__(self, url, token, vad_end, vad_timeout, *, record=None):
        self._url = url
        self._headers = {"Authorization": f"Bearer {token}"}
        self._vad_end = vad_end
        self._vad_timeout = vad_timeout
        self._record = record

    def _failure(self, device, message):
        log.warning("%s", message)
        if self._record is not None:
            self._record(device.device_id, message, "warning")

    @staticmethod
    def can_serve(device) -> bool:
        return (device is not None and device.mic_capable and not device.muted
                and device.control_ws.state is State.OPEN and device.data_ws is not None
                and device.data_ws.state is State.OPEN)

    async def turn(self, device, on_thinking, post_turn_play, preroll_discard):
        device.last_wake = None
        if device.muted or device.cancel_event.is_set():
            device.last_turn_outcome = "cancelled"
            return
        if not self.can_serve(device):
            device.last_turn_outcome = "stream_timeout"
            self._failure(device, "Voice turn started without an active microphone link.")
            return

        data_link = device.data_ws
        exchange = asyncio.create_task(self._exchange(
            device, data_link, on_thinking, post_turn_play, preroll_discard,
        ))
        stops = [
            asyncio.create_task(device.cancel_event.wait()),
            asyncio.create_task(device.control_ws.wait_closed()),
            asyncio.create_task(data_link.wait_closed()),
        ]
        try:
            async with asyncio.timeout(85):
                done, _ = await asyncio.wait([exchange, *stops], return_when=asyncio.FIRST_COMPLETED)
                self._require_active(device, data_link)
                if any(stop in done for stop in stops):
                    raise Interrupted
                device.last_turn_outcome = TURN_OUTCOMES[exchange.result()]
        except Interrupted:
            device.last_turn_outcome = "cancelled"
            if not device.cancel_event.is_set() and not device.muted:
                log.info("Echo link dropped during voice turn")
        except TimeoutError:
            device.last_turn_outcome = "timeout"
            self._failure(device, "Voice turn timed out. Check Core and retry.")
        except InvalidStatus as error:
            device.last_turn_outcome = "tts_error"
            self._failure(device, f"Core refused the voice connection (HTTP {error.response.status_code}).")
        except UsageLimit:
            device.last_turn_outcome = "tts_error"
            self._failure(device, "Voice provider usage limit reached. Try again after it resets.")
        except (VoiceError, OSError, WebSocketException) as error:
            device.last_turn_outcome = "tts_error"
            reason = str(error) if isinstance(error, VoiceError) else type(error).__name__
            self._failure(device, f"Voice turn failed ({reason}). Check Core and retry.")
        finally:
            await stop_tasks(exchange, *stops)

    @staticmethod
    def _require_active(device, data_link):
        if (device.cancel_event.is_set() or device.muted or device.data_ws is not data_link
                or device.control_ws.state is not State.OPEN or data_link.state is not State.OPEN):
            raise Interrupted

    async def _exchange(self, device, data_link, on_thinking, post_turn_play, preroll_discard):
        async with connect(
            self._url, additional_headers=self._headers, proxy=None, compression=None,
            open_timeout=4, close_timeout=0.5, max_size=MAX_FRAME_BYTES, max_queue=4,
            write_limit=16 * 1024, logger=wire_log,
        ) as ws:
            try:
                self._require_active(device, data_link)
                await send_event(ws, "start", input=MIC_FORMAT, output=SPEAKER_FORMAT)
                ready = await receive_event(ws)
                if (ready.get("type") != "ready" or ready.get("input") != MIC_FORMAT
                        or ready.get("output") != SPEAKER_FORMAT):
                    raise VoiceError("unexpected Core voice handshake")

                event = await self._capture_until_reply(ws, device, data_link, preroll_discard)
                if event.get("type") == "finished":
                    return outcome(event, allow_complete=False)
                if event.get("type") != "thinking":
                    raise VoiceError("expected Core thinking event")
                self._require_active(device, data_link)
                await on_thinking()
                if (await receive_event(ws)).get("type") != "speaking":
                    raise VoiceError("expected Core speaking event")
                return await self._play(ws, device, data_link, post_turn_play)
            except (Interrupted, asyncio.CancelledError):
                with contextlib.suppress(TimeoutError, OSError, WebSocketException):
                    async with asyncio.timeout(0.25):
                        await send_event(ws, "cancel")
                raise

    async def _capture_until_reply(self, ws, device, data_link, preroll_discard):
        mic = asyncio.create_task(self._send_microphone(ws, device, data_link, preroll_discard))
        reply = asyncio.create_task(receive_event(ws))
        try:
            done, _ = await asyncio.wait((mic, reply), return_when=asyncio.FIRST_COMPLETED)
            if mic in done and mic.result() == "no_speech":
                return {"type": "finished", "outcome": "no_speech"}
            return await reply
        finally:
            await stop_tasks(mic, reply)

    async def _send_microphone(self, ws, device, data_link, preroll_discard):
        while True:
            frame = await device.voice_queue.get()
            self._require_active(device, data_link)
            if frame == self._vad_timeout:
                await send_event(ws, "cancel")
                return "no_speech"
            if frame is None or frame == self._vad_end:
                await send_event(ws, "finish_input")
                return None
            if preroll_discard:
                preroll_discard -= 1
                continue
            validate_pcm(frame)
            await ws.send(bytes(frame))

    async def _play(self, ws, device, data_link, post_turn_play):
        result = None

        async def chunks():
            nonlocal result
            while True:
                message = await ws.recv()
                self._require_active(device, data_link)
                if isinstance(message, bytes):
                    validate_pcm(message)
                    yield message
                else:
                    result = outcome(decode_event(message), allow_complete=True)
                    return

        try:
            async with contextlib.aclosing(chunks()) as pcm:
                played = await post_turn_play(pcm)
            self._require_active(device, data_link)
        except (VoiceError, OSError, WebSocketException, asyncio.CancelledError):
            await device.send_control({"type": "speaker_flush"})
            raise
        if result != "completed" or not played:
            raise VoiceError("incomplete Core playback")
        log.info("Echo voice playback sent %d PCM bytes", played)
        return result


async def stop_tasks(*tasks):
    for task in tasks:
        if not task.done():
            task.cancel()
    await asyncio.gather(*tasks, return_exceptions=True)


async def send_event(ws, event, **fields):
    await ws.send(json.dumps({"type": event, **fields}))


async def receive_event(ws):
    return decode_event(await ws.recv())


def decode_event(message):
    if not isinstance(message, str):
        raise VoiceError("expected a Core control message")
    try:
        event = json.loads(message)
    except ValueError as error:
        raise VoiceError("invalid Core control message") from error
    if not isinstance(event, dict):
        raise VoiceError("invalid Core control message")
    if event.get("type") == "error":
        code = event.get("code")
        if code == "provider_usage_limit":
            raise UsageLimit
        if isinstance(code, str) and code in CORE_ERRORS:
            raise VoiceError(f"Core reported {code}")
        raise VoiceError("Core reported a voice error")
    return event


def validate_pcm(frame):
    if not isinstance(frame, bytes) or not 0 < len(frame) <= MAX_FRAME_BYTES or len(frame) % 2:
        raise VoiceError("invalid PCM frame")


def outcome(event, *, allow_complete):
    value = event.get("outcome")
    if (event.get("type") != "finished" or not isinstance(value, str)
            or value not in TURN_OUTCOMES or (value == "completed" and not allow_complete)):
        raise VoiceError("unexpected Core turn result")
    return value
