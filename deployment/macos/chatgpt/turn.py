"""Convert one local voice turn to a ChatGPT text request and back."""

from http.client import HTTPException
import json
import os
from pathlib import Path
import subprocess
import sys
from urllib.error import HTTPError, URLError
from urllib.request import Request
import wave

from account import DIRECTORY, OPENAI, RESOURCE, access_token


MODEL = DIRECTORY / "ggml-tiny.bin"
RATE = 24_000
MAX_TEXT = 4_000
MAX_EVENT_LINE = 2_000_000


class UsageLimit(Exception):
    pass


def command(*args, input_text=None, timeout=15):
    subprocess.run(args, input=input_text, text=True, check=True, timeout=timeout,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def transcribe(source):
    original = source.with_suffix(".wav")
    converted = source.with_name("speech.wav")
    transcript = source.with_name("transcript")
    with wave.open(str(original), "wb") as output:
        output.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        output.writeframes(source.read_bytes())
    command("/usr/bin/afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1",
            original, converted)
    command("whisper-cli", "-m", MODEL, "-f", converted, "-l",
            os.environ.get("ECHO_AI_SPEECH_LANGUAGE", "en"),
            "-nt", "-otxt", "-of", transcript, timeout=20)
    return transcript.with_suffix(".txt").read_text().strip()[:MAX_TEXT]


def reply_events(stream):
    text = []
    length = 0
    while line := stream.readline(MAX_EVENT_LINE + 1):
        if len(line) > MAX_EVENT_LINE:
            raise ValueError("ChatGPT response event too large")
        if not line.startswith(b"data:"):
            continue
        data = line[5:].strip()
        if not data or data == b"[DONE]":
            continue
        event = json.loads(data)
        if event["type"] == "response.output_text.delta":
            delta = event["delta"]
            length += len(delta)
            if length > MAX_TEXT:
                raise ValueError("ChatGPT reply too long")
            text.append(delta)
        elif event["type"] == "response.completed":
            reply = "".join(text).strip()
            if reply:
                return reply
            break
        elif event["type"] in {"error", "response.failed", "response.incomplete"}:
            error = event.get("error") or (event.get("response") or {}).get("error") or {}
            if error.get("code") == "subscription_sharing_usage_limit_exceeded":
                raise UsageLimit
            break
    raise ValueError("ChatGPT reply did not complete")


def ask(prompt, token):
    body = json.dumps({
        "model": os.environ.get("ECHO_AI_CHATGPT_MODEL", "gpt-6.1-sol"),
        "input": [{"role": "user", "content": prompt}],
        "instructions": "You answer from a speaker. Reply in the user's language in at most "
                        "three short sentences of plain text. Say when you cannot verify an answer.",
        "store": False,
        "stream": True,
    }).encode()
    request = Request(RESOURCE + "/responses", data=body, headers={
        "Authorization": f"Bearer {token}", "Content-Type": "application/json",
        "Accept": "text/event-stream",
    })
    with OPENAI.open(request, timeout=30) as response:
        return reply_events(response)


def speak(text, destination):
    rendered = destination.with_suffix(".wav")
    command("/usr/bin/say", "-o", rendered, "--data-format=LEI16@24000", "-f", "-",
            input_text=text)
    with wave.open(str(rendered), "rb") as audio:
        if (audio.getnchannels(), audio.getsampwidth(), audio.getframerate()) != (1, 2, RATE):
            raise ValueError("Unexpected speech output format")
        if not 0 < audio.getnframes() <= RATE * 40:
            raise ValueError("Speech output exceeds the audio budget")
        destination.write_bytes(audio.readframes(audio.getnframes()))


def main(source, destination):
    try:
        token = access_token()
    except HTTPError as error:
        print(f"ChatGPT token refresh failed (HTTP {error.code}).", file=sys.stderr)
        sys.exit(3 if error.code in {400, 401, 403} else 1)
    except (FileNotFoundError, ValueError, KeyError):
        sys.exit(3)
    except OSError as error:
        print(f"ChatGPT token refresh failed ({type(error).__name__}).", file=sys.stderr)
        sys.exit(1)
    try:
        prompt = transcribe(source)
        answer = ask(prompt, token) if prompt else "I didn't catch that. Please try again."
        speak(answer, destination)
    except UsageLimit:
        print("ChatGPT sharing usage limit reached.", file=sys.stderr)
        sys.exit(4)
    except HTTPError as error:
        if error.code in {401, 403}:
            sys.exit(3)
        print(f"ChatGPT request failed (HTTP {error.code}).", file=sys.stderr)
        sys.exit(1)
    except URLError as error:
        print(f"ChatGPT connection failed ({type(error.reason).__name__}).", file=sys.stderr)
        sys.exit(1)
    except (OSError, HTTPException, EOFError, KeyError, ValueError, subprocess.SubprocessError, wave.Error) as error:
        print(f"ChatGPT voice turn failed ({type(error).__name__}).", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main(*(Path(arg) for arg in sys.argv[1:]))
