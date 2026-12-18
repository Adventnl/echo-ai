"""Transcribe Dot audio and render the reply as bounded 24 kHz mono PCM."""

import os
import subprocess
import sys
import unicodedata
import wave

from account import DIRECTORY


RATE = 24_000
MAX_OUTPUT_FRAMES = RATE * 40
MODEL = DIRECTORY / "ggml-tiny.bin"
KOKORO_MODEL = DIRECTORY / "kokoro-v1.0.int8.onnx"
KOKORO_VOICES = DIRECTORY / "voices-v1.0.bin"


def command(*args, input_text=None, capture=False, timeout=15):
    return subprocess.run(args, input=input_text, text=True, check=True, timeout=timeout,
                          stdout=subprocess.PIPE if capture else subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL).stdout


def transcribe(source):
    original = source.with_suffix(".wav")
    language = os.environ.get("ECHO_AI_SPEECH_LANGUAGE", "")
    with wave.open(str(original), "wb") as output:
        output.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        output.writeframes(source.read_bytes())
    if (native := os.environ.get("ECHO_AI_DICTATION")) and language != "auto":
        try:
            return command(native, original, language, capture=True, timeout=12).strip()
        except (OSError, subprocess.SubprocessError):
            print("Apple dictation failed. Trying Whisper.", file=sys.stderr)
            if not MODEL.is_file():
                raise
    converted = source.with_name("speech.wav")
    transcript = source.with_name("transcript")
    command("/usr/bin/afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1",
            original, converted)
    command("whisper-cli", "-m", MODEL, "-f", converted, "-l", language or "en",
            "-nt", "-otxt", "-of", transcript, timeout=20)
    return transcript.with_suffix(".txt").read_text().strip()


def neural_speech(text):
    from kokoro_onnx import Kokoro
    import numpy as np

    engine = Kokoro(str(KOKORO_MODEL), str(KOKORO_VOICES))
    samples, rate = engine.create(text, voice="af_heart", speed=1.0, lang="en-us")
    if rate != RATE or samples.ndim != 1 or not 0 < samples.size <= MAX_OUTPUT_FRAMES:
        raise ValueError("Unexpected neural speech output format or duration")
    return (np.clip(samples, -1, 1) * 32767).astype("<i2").tobytes()


def speak(text, destination):
    voice = os.environ.get("ECHO_AI_SPEECH_VOICE")
    language = os.environ.get("ECHO_AI_SPEECH_LANGUAGE", "en")
    if (not voice and language.lower().startswith("en")
            and KOKORO_MODEL.is_file() and KOKORO_VOICES.is_file()
            and all(not char.isalpha() or "LATIN" in unicodedata.name(char, "") for char in text)):
        try:
            pcm = neural_speech(text)
        except Exception as error:
            print(f"Neural speech failed ({type(error).__name__}). Trying the Mac voice.", file=sys.stderr)
        else:
            destination.write_bytes(pcm)
            return
    rendered = destination.with_suffix(".wav")
    options = ["-v", voice] if voice else []
    command("/usr/bin/say", *options, "-o", rendered, "--data-format=LEI16@24000", "-f", "-",
            input_text=text)
    with wave.open(str(rendered), "rb") as audio:
        if (audio.getnchannels(), audio.getsampwidth(), audio.getframerate()) != (1, 2, RATE):
            raise ValueError("Unexpected speech output format")
        if not 0 < audio.getnframes() <= MAX_OUTPUT_FRAMES:
            raise ValueError("Speech output exceeds the audio budget")
        destination.write_bytes(audio.readframes(audio.getnframes()))
