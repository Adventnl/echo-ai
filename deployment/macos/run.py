"""Build and run Echo AI and its Wi-Fi controller on a Mac."""

import argparse
import getpass
from hashlib import sha256
import ipaddress
import json
import os
from pathlib import Path
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from urllib.error import URLError
from urllib.request import ProxyHandler, build_opener

from chatgpt.model import DEFAULT_MODEL, MODEL_ENV, MODEL_FILE_ENV
from chatgpt.work import DATABASE_ENV


ROOT = Path(__file__).resolve().parents[2]
BRIDGE = ROOT / "integrations/echomuse-controller-bridge/launch.py"
TARGET = ROOT / "target"
CHATGPT = ROOT / "deployment/macos/chatgpt"
CORE_HEALTH = "http://127.0.0.1:8780/health"


def voice_token():
    directory = Path.home() / ".config/echo-ai"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    token_path = directory / "voice-token"
    if not token_path.exists():
        with tempfile.NamedTemporaryFile(mode="w", dir=directory) as temporary:
            temporary.write(secrets.token_hex(32) + "\n")
            temporary.flush()
            try:
                os.link(temporary.name, token_path)
            except FileExistsError:
                pass
    return token_path.read_text().strip()


def controller_environment(interface):
    env = os.environ.copy()
    address = env.get("SERVER_IP") or subprocess.check_output(
        ["/usr/sbin/ipconfig", "getifaddr", interface], text=True, timeout=5,
    ).strip()
    if ipaddress.IPv4Address(address).is_loopback:
        raise ValueError("set SERVER_IP to the Mac's Wi-Fi address")
    env["SERVER_IP"] = address
    env["ECHO_AI_VOICE_TOKEN"] = voice_token()
    env.pop("OPENAI_API_KEY", None)
    return env


def healthy(opener):
    try:
        with opener.open(CORE_HEALTH, timeout=0.5) as response:
            return response.status == 200
    except (URLError, OSError):
        return False


def stop_processes(processes):
    for process in reversed(processes):
        if process.poll() is None:
            process.terminate()
    for process in reversed(processes):
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def chatgpt_config(env):
    directory = Path.home() / ".config/echo-ai"
    python = directory / "chatgpt-venv/bin/python"
    if not python.is_file():
        raise ValueError("Install the ChatGPT voice dependencies first. See README.md.")
    whisper = (directory / "ggml-tiny.bin").is_file() and shutil.which("whisper-cli")
    if env.get("ECHO_AI_SPEECH_LANGUAGE") != "auto":
        dictation = prepare_dictation()
        if dictation:
            env["ECHO_AI_DICTATION"] = str(dictation)
    if "ECHO_AI_DICTATION" not in env and not whisper:
        raise ValueError("Set up Apple dictation or Whisper first. See README.md.")
    if not (directory / "chatgpt-account.json").is_file():
        raise ValueError("Authorize Echo AI with ChatGPT first. See README.md.")
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return (
        'listen = "127.0.0.1:8780"\nmax_turns = 1\n[provider]\n'
        'type = "local_command"\n'
        f'program = {json.dumps(str(python), ensure_ascii=False)}\n'
        f'script = {json.dumps(str(CHATGPT / "turn.py"), ensure_ascii=False)}\n'
    )


def work_command(repository, env):
    codex = shutil.which("codex")
    if not codex:
        raise ValueError("Install Codex CLI and sign in with ChatGPT to use work mode.")
    repository = repository.expanduser().resolve()
    root = subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=repository,
                          capture_output=True, text=True, timeout=5, check=False)
    if root.returncode or Path(root.stdout.rstrip()).resolve() != repository:
        raise ValueError("--work-repo must point to the root of a Git checkout.")
    config = Path.home() / ".config/echo-ai"
    key = sha256(os.fsencode(repository)).hexdigest()
    database = config / f"work-{key}.sqlite3"
    env[DATABASE_ENV] = str(database)
    return [config / "chatgpt-venv/bin/python", "-B", CHATGPT / "work_worker.py",
            database, repository, Path(codex).resolve()]


def prepare_dictation():
    if int(os.uname().release.split(".", 1)[0]) < 25:
        return None
    source = CHATGPT / "dictate.swift"
    helper = TARGET / "release/echo-dictate"
    if not helper.is_file() or helper.stat().st_mtime_ns < source.stat().st_mtime_ns:
        try:
            with tempfile.TemporaryDirectory(dir=helper.parent) as work:
                binary = Path(work) / "echo-dictate"
                subprocess.run(
                    ["xcrun", "swiftc", "-parse-as-library", "-O", source, "-o", binary],
                    check=True, timeout=30,
                )
                binary.replace(helper)
        except (OSError, subprocess.SubprocessError):
            print("Apple dictation is unavailable. Install current Xcode tools or use Whisper.", file=sys.stderr)
            return None
    return helper


def legacy_controller(args, env):
    checkout = args.echomuse.expanduser().resolve()
    python = checkout / "controller/.venv/bin/python"
    command = [str(python), "-B", str(BRIDGE), "--echomuse", str(checkout)]
    if args.device_id:
        command.extend(["--device-id", args.device_id])
    env["SERVER_HOST"] = env["SERVER_IP"]
    env["SERVER_TLS_PORT"] = str(args.device_port)
    env.setdefault("SERVER_PORT", "8767")
    runtime = Path.home() / ".config/echo-ai/oww_runtime"
    if (runtime / "libonnxruntime.so").is_file():
        env.setdefault("EM_OWW_RUNTIME_DIR", str(runtime))
    subprocess.run([*command, "--check"], cwd=ROOT, env=env, check=True)
    return command


def run(args):
    if args.echomuse is not None and args.lan_dashboard:
        raise ValueError("--lan-dashboard requires the native controller.")
    if args.work_repo is not None and not args.chatgpt:
        raise ValueError("--work-repo requires --chatgpt.")
    if args.lan_dashboard and not (args.chatgpt or args.realtime):
        args.mock = True
    env = controller_environment(args.interface)
    env["ECHO_AI_MODE"] = "mock" if args.mock else "chatgpt" if args.chatgpt else "realtime"
    if args.chatgpt:
        env[MODEL_ENV] = env.get(MODEL_ENV) or DEFAULT_MODEL
        env[MODEL_FILE_ENV] = str(Path.home() / ".config/echo-ai/chatgpt-model")
    opener = build_opener(ProxyHandler({}))
    if healthy(opener):
        raise ValueError("Core is already running on port 8780. Stop it before launching.")
    packages = ["-p", "echo-ai-core"]
    if args.echomuse is not None:
        command = legacy_controller(args, env)
    else:
        if args.device_id:
            raise ValueError("Select the Dot with import-dot --device-id.")
        packages.extend(["-p", "echo-ai-controller"])
        command = [str(TARGET / "release/echo-ai-controller")]
        if args.state is not None:
            command.extend(["--state", str(args.state.expanduser().resolve())])
        command.extend([
            "serve", "--wifi-ip", env["SERVER_IP"], "--device-port", str(args.device_port),
            "--discovery-port", env.get("SERVER_PORT", "8767"), "--mode", env["ECHO_AI_MODE"],
            "--dashboard-port", str(args.dashboard_port),
        ])
        if args.lan_dashboard:
            command.append("--lan-dashboard")
    subprocess.run(
        ["cargo", "build", "--locked", "--release", *packages, "--target-dir", TARGET],
        cwd=ROOT, env=env, check=True,
    )

    core_env = env.copy()
    core_env.pop(DATABASE_ENV, None)
    work = work_command(args.work_repo, core_env) if args.work_repo is not None else None
    config = Path("config/development.example.toml" if args.mock else "config/openai.example.toml")
    chatgpt = chatgpt_config(core_env) if args.chatgpt else None
    if not (args.mock or args.chatgpt):
        key = os.environ.get("OPENAI_API_KEY")
        if not key and sys.stdin.isatty():
            key = getpass.getpass("OpenAI API key: ")
        if not key:
            raise ValueError("set OPENAI_API_KEY or start from an interactive terminal")
        core_env["OPENAI_API_KEY"] = key

    processes = []
    temporary_config = None
    try:
        if chatgpt is not None:
            temporary_config = tempfile.NamedTemporaryFile(mode="w")
            temporary_config.write(chatgpt)
            temporary_config.flush()
            config = Path(temporary_config.name)
        if work:
            processes.append(subprocess.Popen(work, cwd=ROOT, env=core_env, start_new_session=True))
        core = subprocess.Popen(
            [TARGET / "release/echo-ai-core", "--config", config],
            cwd=ROOT, env=core_env,
        )
        processes.append(core)
        deadline = time.monotonic() + 10
        while not healthy(opener):
            if core.poll() is not None or time.monotonic() >= deadline:
                raise ValueError("Core failed to start. Check its output and retry.")
            time.sleep(0.1)
        controller = subprocess.Popen(command, cwd=ROOT, env=env)
        processes.append(controller)
        while all(process.poll() is None for process in processes):
            time.sleep(0.25)
        raise ValueError("An Echo AI process stopped. Check its output and retry.")
    finally:
        stop_processes(processes)
        if temporary_config is not None:
            temporary_config.close()


def stop(_signal, _frame):
    raise KeyboardInterrupt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--echomuse", type=Path, help="Roll back to the pinned controller checkout")
    parser.add_argument("--state", type=Path, help="Native controller state database")
    parser.add_argument("--device-port", type=int, default=8770, help="Dot TLS port")
    parser.add_argument("--dashboard-port", type=int, default=8768, help="Native dashboard port")
    parser.add_argument("--lan-dashboard", action="store_true", help="Open the native dashboard on Wi-Fi without sign-in (defaults to mock voice)")
    parser.add_argument("--interface", default="en0", help="Wi-Fi interface")
    parser.add_argument("--device-id", help="Device selection for the rollback controller")
    parser.add_argument("--work-repo", type=Path, help="Git checkout for read-only Codex work")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--mock", action="store_true", help="Reply with a test tone")
    mode.add_argument("--chatgpt", action="store_true", help="Use an authorized ChatGPT plan")
    mode.add_argument("--realtime", action="store_true", help="Use OpenAI Realtime with an API key")
    signal.signal(signal.SIGTERM, stop)
    try:
        run(parser.parse_args())
    except KeyboardInterrupt:
        return
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
