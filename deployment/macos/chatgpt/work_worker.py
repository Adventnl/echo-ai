"""Run queued work outside the voice-turn deadline."""

from contextlib import closing, suppress
import fcntl
import os
from pathlib import Path
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

from work import claim, connect, finish, interrupt_running


TIMEOUT = 300
REPLY_CHARS = 300
ENV_NAMES = ("HOME", "PATH", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "CODEX_HOME")
INSTRUCTIONS = (
    "Investigate the following voice request in the configured repository in read-only mode. "
    "Keep credentials private and do not use apps, browser tools or external services. "
    "Give a plain-text summary of up to two short spoken sentences in the user's language. "
    "Mention anything that prevented you from completing the request.\n\n"
)


def run_job(codex, repository, prompt):
    env = {key: os.environ[key] for key in ENV_NAMES if key in os.environ}
    with TemporaryDirectory(prefix="echo-work-") as directory:
        reply = Path(directory) / "reply.txt"
        command = [
            codex, "-a", "never", "exec", "--sandbox", "read-only", "--ignore-user-config",
            "--disable", "hooks", "--disable", "apps", "--disable", "multi_agent",
            "--disable", "in_app_browser", "-c", 'web_search="disabled"',
            "-c", 'model_provider="openai"', "-c", 'forced_login_method="chatgpt"',
            "--ephemeral", "--color", "never",
            "--output-last-message", reply, "-",
        ]
        try:
            with subprocess.Popen(command, cwd=repository, env=env, start_new_session=True,
                                  stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL) as process:
                try:
                    process.communicate((INSTRUCTIONS + prompt).encode(), timeout=TIMEOUT)
                finally:
                    if process.returncode is None:
                        with suppress(ProcessLookupError):
                            os.killpg(process.pid, signal.SIGKILL)
                        process.wait()
                if process.returncode:
                    return "failed", "Codex couldn't finish. Check its ChatGPT sign-in and try again."
            if reply.is_file():
                with reply.open(encoding="utf-8", errors="replace") as file:
                    answer = " ".join(file.read(REPLY_CHARS + 1).split())
                if answer:
                    return "done", answer if len(answer) <= REPLY_CHARS else answer[:REPLY_CHARS - 1] + "…"
        except subprocess.TimeoutExpired:
            return "failed", "Codex ran out of time. Try a smaller task."
        except OSError:
            return "failed", "Codex couldn't run. Check the installation and work repository."
        return "failed", "Codex returned no summary. Try the task again."


def worker(path, repository, codex):
    with path.with_suffix(".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with closing(connect(path)) as database:
            try:
                interrupt_running(database)
                while True:
                    if job := claim(database):
                        job_id, prompt = job
                        finish(database, job_id, *run_job(codex, repository, prompt))
                    else:
                        time.sleep(0.5)
            finally:
                interrupt_running(database)


def stop(_signal, _frame):
    raise KeyboardInterrupt


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, stop)
    try:
        worker(*(Path(arg) for arg in sys.argv[1:]))
    except KeyboardInterrupt:
        pass
