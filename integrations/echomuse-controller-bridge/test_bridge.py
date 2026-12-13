import asyncio
import json
import unittest

from websockets.asyncio.server import serve
from websockets.protocol import State

from bridge import CoreVoiceBackend, core_url, send_event
from launch import install_backend


MIC_PCM = b"\x01\x05" * 1280
SPEAKER_PCM = b"\x11\x22" * 1920
TOKEN = "test-voice-token-for-bridge-contract-tests"


class Link:
    def __init__(self):
        self.state = State.OPEN
        self.closed = asyncio.Event()

    async def wait_closed(self):
        await self.closed.wait()

    def close(self):
        self.state = State.CLOSED
        self.closed.set()


class Dot:
    def __init__(self):
        self.device_id = "echo"
        self.mic_capable = True
        self.muted = False
        self.cancel_event = asyncio.Event()
        self.control_ws = Link()
        self.data_ws = Link()
        self.voice_queue = asyncio.Queue(maxsize=256)
        self.last_turn_outcome = None
        self.last_wake = None
        self.thinking = False
        self.playback = bytearray()
        self.control_messages = []

    async def think(self):
        self.thinking = True

    async def play(self, pcm):
        async for frame in pcm:
            self.playback.extend(frame)
        return len(self.playback)

    async def send_control(self, event):
        self.control_messages.append(event)


class EchoMuseHooks:
    VOICE_PREROLL_DISCARD = 3

    def __init__(self):
        self.upstream_turns = []

    def can_serve_turn(self, device_id):
        return device_id == "other"

    async def trigger_voice_turn(self, device, *_):
        self.upstream_turns.append(device.device_id)
        return True


class BridgeTests(unittest.IsolatedAsyncioTestCase):
    async def start(self, handler):
        self.server_failure = None
        self.server_finished = asyncio.Event()

        async def guarded(ws):
            try:
                self.assertEqual(ws.request.path, "/v1/connect/voice")
                self.assertEqual(ws.request.headers["Authorization"], f"Bearer {TOKEN}")
                start = json.loads(await ws.recv())
                self.assertEqual(start, {"type": "start", "input": "pcm16_mono_16000", "output": "pcm16_mono_48000"})
                await send_event(ws, "ready", input=start["input"], output=start["output"], session_id="test")
                await handler(ws)
            except Exception as error:
                self.server_failure = error
            finally:
                self.server_finished.set()

        server = await serve(guarded, "127.0.0.1", 0)
        self.addAsyncCleanup(server.wait_closed)
        self.addCleanup(server.close)
        port = server.sockets[0].getsockname()[1]
        return CoreVoiceBackend(core_url(f"127.0.0.1:{port}"), TOKEN, "end", "no-speech")

    async def finish(self):
        await asyncio.wait_for(self.server_finished.wait(), 2)
        if self.server_failure is not None:
            raise self.server_failure

    async def test_routes_and_streams_a_turn(self):
        async def handler(ws):
            self.assertEqual(await ws.recv(), MIC_PCM)
            self.assertEqual(json.loads(await ws.recv()), {"type": "finish_input"})
            await send_event(ws, "thinking")
            await send_event(ws, "speaking")
            await ws.send(SPEAKER_PCM)
            await send_event(ws, "finished", outcome="completed")

        backend = await self.start(handler)
        dot = Dot()
        other = Dot()
        other.device_id = "other"
        hooks = EchoMuseHooks()
        events = []
        install_backend(backend, hooks, {"echo": dot, "other": other}, "echo",
                        lambda device, message: events.append((device, message)))
        self.assertTrue(hooks.can_serve_turn("echo"))
        dot.voice_queue.put_nowait(b"\0\0")
        dot.voice_queue.put_nowait(MIC_PCM)
        dot.voice_queue.put_nowait("end")
        self.assertFalse(await asyncio.wait_for(hooks.trigger_voice_turn(dot, dot.think, dot.play, "wakeword-dev(0.9)", preroll_discard=1), 2))
        self.assertTrue(dot.thinking)
        self.assertEqual(dot.playback, SPEAKER_PCM)
        self.assertEqual(dot.last_turn_outcome, "ok")
        self.assertTrue(await hooks.trigger_voice_turn(other, other.think, other.play))
        self.assertEqual(hooks.upstream_turns, ["other"])
        self.assertEqual(events, [("echo", "Wake word · listening"), ("echo", "Thinking"),
                                  ("echo", "Speaking"), ("echo", "Turn ended · ok")])
        await self.finish()

    async def test_mute_blocks_queued_pcm_and_cancels_the_turn(self):
        dot = Dot()

        async def handler(ws):
            self.assertEqual(await ws.recv(), MIC_PCM)
            dot.muted = True
            dot.voice_queue.put_nowait(MIC_PCM)
            dot.cancel_event.set()
            self.assertEqual(json.loads(await ws.recv()), {"type": "cancel"})

        backend = await self.start(handler)
        dot.muted = True
        self.assertFalse(backend.can_serve(dot))
        await backend.turn(dot, dot.think, dot.play, 0)
        self.assertEqual(dot.last_turn_outcome, "cancelled")
        self.assertFalse(self.server_finished.is_set())

        dot.muted = False
        dot.voice_queue.put_nowait(MIC_PCM)
        await asyncio.wait_for(backend.turn(dot, dot.think, dot.play, 0), 2)
        self.assertEqual(dot.last_turn_outcome, "cancelled")
        self.assertFalse(dot.playback)
        await self.finish()

    async def test_data_link_drop_during_playback_flushes_the_speaker(self):
        dot = Dot()
        playing = asyncio.Event()

        async def play(pcm):
            async for frame in pcm:
                dot.playback.extend(frame)
                playing.set()

        async def handler(ws):
            self.assertEqual(await ws.recv(), MIC_PCM)
            await send_event(ws, "thinking")
            await send_event(ws, "speaking")
            await ws.send(SPEAKER_PCM)
            await playing.wait()
            dot.data_ws.close()
            self.assertEqual(json.loads(await ws.recv()), {"type": "cancel"})

        backend = await self.start(handler)
        dot.voice_queue.put_nowait(MIC_PCM)
        await asyncio.wait_for(backend.turn(dot, dot.think, play, 0), 2)
        self.assertEqual(dot.last_turn_outcome, "cancelled")
        self.assertEqual(dot.control_messages, [{"type": "speaker_flush"}])
        await self.finish()

    def test_core_url_must_be_local(self):
        self.assertEqual(core_url("[::1]:8780"), "ws://[::1]:8780/v1/connect/voice")
        for address in ["example.com:8780", "192.168.3.34:8780", "user@127.0.0.1:8780", "127.0.0.1:8780/other"]:
            with self.assertRaises(ValueError):
                core_url(address)
