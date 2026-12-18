from contextlib import closing
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from turn import render_turn
from work import DATABASE_ENV, MAX_ACTIVE, claim, connect, finish, interrupt_running, work_command
from work_worker import run_job


class WorkTest(unittest.TestCase):
    def setUp(self):
        folder = self.enterContext(TemporaryDirectory())
        self.root = Path(folder)
        self.path = self.root / "work.sqlite3"
        self.enterContext(patch.dict(os.environ, {DATABASE_ENV: str(self.path)}))

    def test_voice_turn_queues_without_chatgpt_sign_in_and_reads_result(self):
        source = self.root / "input.pcm"
        destination = self.root / "reply.pcm"
        prompt = "Explain how this repo handles deadlines."
        with patch("turn.transcribe", side_effect=[f"In work mode, {prompt}", "Work status 1."]), \
                patch("turn.authorization") as authorize, patch("turn.speak") as speak:
            self.assertEqual(render_turn(source, destination), 0)
            self.assertIn("Queued work job 1", destination.with_suffix(".txt").read_text())
            with closing(connect(self.path)) as database:
                self.assertEqual(claim(database), (1, prompt))
                self.assertEqual(work_command("Work status"), "Codex is working on job 1.")
                finish(database, 1, "done", "Core enforces the deadline.")
            self.assertEqual(render_turn(source, destination), 0)
            speak.assert_called_with("Work job 1 finished. Core enforces the deadline.", destination)
            authorize.assert_not_called()

    def test_conversation_does_not_create_work(self):
        for prompt in ("What is work mode?", "Explain work mode.", "Work model options"):
            self.assertIsNone(work_command(prompt))
        self.assertFalse(self.path.exists())
        self.assertIsNone(work_command("Remember that I use work mode."))

    def test_regular_turn_still_uses_the_signed_in_chat_account(self):
        destination = self.root / "reply.pcm"
        with patch("turn.transcribe", return_value="What's my favorite color?"), \
                patch("turn.authorization", return_value=("token", "main-account")), \
                patch("turn.memory_command", return_value=None), patch("turn.record_turn"), \
                patch("turn.ask", return_value="Blue.") as ask, patch("turn.speak") as speak:
            self.assertEqual(render_turn(self.root / "input.pcm", destination), 0)
        ask.assert_called_once_with("What's my favorite color?", "token", "main-account")
        speak.assert_called_once_with("Blue.", destination)

    def test_disabled_mode_does_not_fall_back_to_chat(self):
        del os.environ[DATABASE_ENV]
        self.assertIn("Work mode is off", work_command("Work mode, inspect the repo."))

    def test_queue_is_bounded_and_interrupted_work_is_not_replayed(self):
        for number in range(1, MAX_ACTIVE + 1):
            self.assertIn(f"job {number}", work_command(f"Work mode, investigate task {number}."))
        self.assertIn("queue is full", work_command("Work mode, investigate another task."))
        with closing(connect(self.path)) as database:
            self.assertEqual(claim(database)[0], 1)
            interrupt_running(database)
        self.assertIn("Work stopped", work_command("Work status 1"))
        with closing(connect(self.path)) as database:
            self.assertEqual(claim(database)[0], 2)

    def fake_codex(self, source):
        codex = self.root / "codex"
        codex.write_text(f"#!{sys.executable}\n" + source)
        codex.chmod(0o700)
        return codex

    def test_worker_uses_fixed_read_only_cli_and_returns_spoken_summary(self):
        codex = self.fake_codex(r"""
import os
from pathlib import Path
import sys

assert sys.argv[1:6] == ['-a', 'never', 'exec', '--sandbox', 'read-only']
assert '--ignore-user-config' in sys.argv
assert 'OPENAI_API_KEY' not in os.environ and 'ECHO_AI_VOICE_TOKEN' not in os.environ
assert sys.argv[-1] == '-'
assert sys.stdin.read().endswith('Look at the timeout. $(exit 1)')
assert Path.cwd().joinpath('repo-marker').is_file()
Path(sys.argv[sys.argv.index('--output-last-message') + 1]).write_text('Core sets the timeout.\n')
""")
        (self.root / "repo-marker").touch()
        with patch.dict(os.environ, {"OPENAI_API_KEY": "test", "ECHO_AI_VOICE_TOKEN": "test"}):
            self.assertEqual(run_job(codex, self.root, "Look at the timeout. $(exit 1)"),
                             ("done", "Core sets the timeout."))

    def test_worker_reports_error_and_timeout(self):
        codex = self.fake_codex("raise SystemExit(1)\n")
        self.assertIn("couldn't finish", run_job(codex, self.root, "Task")[1])
        codex = self.fake_codex("import time\ntime.sleep(10)\n")
        with patch("work_worker.TIMEOUT", 0.05):
            self.assertIn("out of time", run_job(codex, self.root, "Task")[1])
