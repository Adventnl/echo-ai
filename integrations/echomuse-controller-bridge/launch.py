"""Launch the pinned EchoMuse controller with a local voice backend."""

import argparse
import asyncio
import logging
import os
from pathlib import Path
import subprocess
import sys

from bridge import CoreVoiceBackend, core_url


PINNED_REVISION = "ff7a65a07d6e71ba6173b47c6890fe009efef1ee"
TOKEN_ENV = "ECHO_AI_VOICE_TOKEN"


def checked_controller(checkout):
    def git(*args):
        return subprocess.run(
            ["git", "-C", str(checkout), *args], check=True,
            text=True, stdout=subprocess.PIPE, timeout=5,
        ).stdout.strip()

    if git("rev-parse", "HEAD") != PINNED_REVISION:
        raise ValueError(f"EchoMuse controller must match {PINNED_REVISION}")
    if git("status", "--porcelain", "--untracked-files=no", "--", "controller"):
        raise ValueError("tracked EchoMuse controller files differ from the supported revision")
    controller = checkout / "controller"
    if not (controller / "em_controller.py").is_file():
        raise ValueError("EchoMuse controller source directory is missing")
    return controller


def install_backend(backend, esphome, devices, selected_device, record):
    upstream_can_serve = esphome.can_serve_turn
    upstream_turn = esphome.trigger_voice_turn

    def selected(device_id):
        return selected_device is None or device_id == selected_device

    def can_serve_turn(device_id):
        if selected(device_id):
            return backend.can_serve(devices.get(device_id))
        return upstream_can_serve(device_id)

    async def trigger_voice_turn(
        device, on_thinking, post_turn_play, trigger_label="unknown",
        preroll_discard=esphome.VOICE_PREROLL_DISCARD,
    ):
        if not selected(device.device_id):
            return await upstream_turn(device, on_thinking, post_turn_play, trigger_label, preroll_discard)
        def event(message):
            record(device.device_id, message)

        async def thinking():
            event("Thinking")
            await on_thinking()

        async def speaking(chunks):
            event("Speaking")
            return await post_turn_play(chunks)

        trigger = "Wake word" if trigger_label.startswith("wakeword") else "Action button"
        event(f"{trigger} · listening")
        try:
            await backend.turn(device, thinking, speaking, preroll_discard)
        finally:
            result = device.last_turn_outcome or "cancelled"
            event(f"Turn ended · {result}")
        return False

    esphome.can_serve_turn = can_serve_turn
    esphome.trigger_voice_turn = trigger_voice_turn


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--echomuse", type=Path, required=True, help="EchoMuse Git checkout")
    parser.add_argument("--core-address", default="127.0.0.1:8780", help="Local Core IP and port")
    parser.add_argument("--device-id", help="Route only this approved device to Echo AI")
    parser.add_argument("--check", action="store_true", help="Check checkout and imports without starting")
    args = parser.parse_args()
    try:
        controller = checked_controller(args.echomuse.expanduser().resolve())
        url = core_url(args.core_address)
        token = os.environ.get(TOKEN_ENV, "")
        if not args.check and (not 32 <= len(token) <= 256 or not all(33 <= ord(c) <= 126 for c in token)):
            raise ValueError(f"set {TOKEN_ENV} to the same token used by Core")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(2, f"{error}\n")

    # EchoMuse resolves its existing database and assets relative to this directory.
    os.chdir(controller)
    sys.path.insert(0, str(controller))
    import em_controller
    import em_esphome
    import em_state

    import dashboard
    import em_db
    import em_dbwriter
    import em_leds
    import ring

    if args.check:
        print(f"Compatible EchoMuse controller {PINNED_REVISION[:7]}")
        return

    def record(device_id, message, level="info"):
        em_dbwriter.submit(em_db.log_device, device_id, level, "echo-ai", message)

    def selected(key):
        return args.device_id is None or key == args.device_id

    backend = CoreVoiceBackend(url, token, em_esphome.VAD_SENTINEL_END,
                               em_esphome.VAD_SENTINEL_TIMEOUT, record=record)
    install_backend(backend, em_esphome, em_state.devices, args.device_id, record)
    profiles = ring.Profiles(Path.home() / ".config/echo-ai/ring.sqlite3")
    ring.install(profiles, selected, em_leds)
    dashboard.install(profiles, backend, f"http://{args.core_address}/health",
                      os.environ.get("ECHO_AI_MODE", "custom"), selected)
    logging.getLogger("echomuse.echo_ai").info("Echo AI voice backend active at %s", url)
    asyncio.run(em_controller.main())


if __name__ == "__main__":
    main()
