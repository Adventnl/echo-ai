from datetime import datetime, timezone
from http.client import HTTPSConnection
from io import BytesIO
from pathlib import Path
import json
import os
from tempfile import TemporaryDirectory
import ssl
import unittest
from unittest.mock import Mock, patch
from urllib.error import HTTPError

from account import ChatGPTConnection, SignInInProgress, sign_in

from memory import history, memory_command, record_turn, reference
from model import MODEL_ENV, MODEL_FILE_ENV
from speech import speak, transcribe
from turn import ModelUnavailable, UsageLimit, approximate_location, ask, render_turn, reply_events, request_body


class ConnectionTest(unittest.TestCase):
    def test_retries_tls_handshake_without_resetting_request(self):
        connection = ChatGPTConnection("api.openai.com")
        first_socket, second_socket = Mock(), Mock()

        def early_disconnect():
            connection.sock = first_socket
            raise ssl.SSLEOFError("early disconnect")

        def connected():
            connection.sock = second_socket

        with patch.object(HTTPSConnection, "connect", side_effect=[None]) as connect:
            connect.side_effect = lambda: (
                early_disconnect() if connect.call_count == 1 else connected()
            )
            with patch("account.time.sleep"):
                connection.request("POST", "/v1/responses", b"{}")
        first_socket.close.assert_called_once()
        second_socket.sendall.assert_called()
        self.assertEqual(connect.call_count, 2)


class SignInTest(unittest.TestCase):
    def test_second_sign_in_cannot_create_another_client(self):
        with TemporaryDirectory() as directory, patch("account.DIRECTORY", Path(directory)):
            def authorize():
                with self.assertRaises(SignInInProgress):
                    sign_in()

            with patch("account.authorize", side_effect=authorize) as authorize_mock:
                sign_in()
                authorize_mock.assert_called_once()


class ReplyEventsTest(unittest.TestCase):
    def test_returns_completed_reply(self):
        response = BytesIO(
            b'data: {"type":"response.output_text.delta","delta":"Hello"}\n\n'
            b'data: {"type":"response.output_text.delta","delta":" there."}\n\n'
            b'data: {"type":"response.completed"}\n\n'
        )
        self.assertEqual(reply_events(response), "Hello there.")

    def test_reports_chatgpt_sharing_limit_from_either_event(self):
        for event in (
            b'{"type":"error","error":{"code":"subscription_sharing_usage_limit_exceeded"}}',
            b'{"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded"}}}',
        ):
            with self.subTest(event=event), self.assertRaises(UsageLimit):
                reply_events(BytesIO(b"data: " + event + b"\n\n"))

    def test_rejects_incomplete_reply(self):
        response = BytesIO(
            b'data: {"type":"response.output_text.delta","delta":"Partial reply"}\n\n'
            b'data: {"type":"response.failed"}\n\n'
        )
        with self.assertRaises(ValueError):
            reply_events(response)


class VoiceTurnTest(unittest.TestCase):
    def test_chatgpt_request_reads_saved_model_each_turn(self):
        with TemporaryDirectory() as folder, patch.dict(os.environ, {}, clear=True):
            model_file = Path(folder) / "chatgpt-model"
            os.environ[MODEL_FILE_ENV] = str(model_file)
            self.assertEqual(request_body("Hi", [], {}, None)["model"], "gpt-6-luna")
            os.environ[MODEL_ENV] = "gpt-6.1-sol"
            self.assertEqual(request_body("Hi", [], {}, None)["model"], "gpt-6.1-sol")
            model_file.write_text("gpt-6.2-sol", encoding="utf-8")
            self.assertEqual(request_body("Hi", [], {}, None)["model"], "gpt-6.2-sol")
            model_file.write_text("invalid model", encoding="utf-8")
            with self.assertRaises(ValueError):
                request_body("Hi", [], {}, None)

    def test_unavailable_model_has_spoken_recovery(self):
        failure = HTTPError("https://api.openai.com/v1/responses", 400, "", {},
                            BytesIO(b'{"error":{"code":"model_not_found"}}'))
        with patch("turn.OPENAI.open", side_effect=failure), patch("turn.history", return_value=[]), \
                patch("turn.reference", return_value={}):
            with self.assertRaises(ModelUnavailable):
                ask("Hello", "token", "account")
        with TemporaryDirectory() as folder, patch("turn.transcribe", return_value="Hello"), \
                patch("turn.memory_command", return_value=None), \
                patch("turn.ask", side_effect=ModelUnavailable), patch("turn.speak") as speak:
            self.assertEqual(render_turn(Path("input.pcm"), Path(folder) / "reply.pcm",
                                         "token", "account"), 6)
            self.assertIn("Voice settings", speak.call_args.args[0])

    def test_reads_notice_when_chatgpt_quota_is_exhausted(self):
        with TemporaryDirectory() as folder, patch("turn.transcribe", return_value="Hello"), \
                patch("turn.ask", side_effect=UsageLimit), patch("turn.speak") as speak, \
                patch("turn.memory_command", return_value=None), patch("turn.record_turn") as record:
            destination = Path(folder) / "reply.pcm"
            self.assertEqual(render_turn(Path("input.pcm"), destination, "token", "account"), 4)
            self.assertIn("usage limit", speak.call_args.args[0])
            self.assertFalse(destination.with_suffix(".txt").exists())
            self.assertEqual(destination.with_suffix(".transcript").read_text(), "Hello")
            record.assert_not_called()

    def test_transcript_is_bounded_before_the_model_request(self):
        with TemporaryDirectory() as folder, patch("turn.transcribe", return_value="你" * 600), \
                patch("turn.memory_command", return_value=None), patch("turn.ask", side_effect=OSError):
            destination = Path(folder) / "reply.pcm"
            with self.assertRaises(OSError):
                render_turn(Path("input.pcm"), destination, "token", "account")
            self.assertEqual(destination.with_suffix(".transcript").read_text(), "你" * 511 + "…")

    def test_model_reply_is_available_when_speech_fails(self):
        with TemporaryDirectory() as folder, patch("turn.transcribe", return_value="Hello"), \
                patch("memory.DIRECTORY", Path(folder)), patch("turn.ask", return_value="Hi there."), \
                patch("turn.speak", side_effect=ValueError):
            destination = Path(folder) / "reply.pcm"
            self.assertEqual(render_turn(Path("input.pcm"), destination, "token", "account"), 5)
            self.assertEqual(destination.with_suffix(".txt").read_text(), "Hi there.")
            self.assertEqual(history("account"), [("Hello", "Hi there.")])

    def test_remember_runs_without_a_model_request(self):
        with TemporaryDirectory() as folder, patch("memory.DIRECTORY", Path(folder)), \
                patch("turn.transcribe", return_value="Remember that we work on Echo."), \
                patch("turn.ask") as ask, patch("turn.speak") as speak:
            self.assertEqual(render_turn(Path("input.pcm"), Path(folder) / "reply.pcm",
                                         "token", "account"), 0)
            ask.assert_not_called()
            speak.assert_called_once()
            self.assertEqual(reference("account")["saved_facts"], ["we work on Echo"])


class MemoryTest(unittest.TestCase):
    def test_facts_are_persistent_account_scoped_and_removable(self):
        with TemporaryDirectory() as folder, patch("memory.DIRECTORY", Path(folder)):
            memory_command("a", "Remember that Echo has a speaker.")
            memory_command("a", "Remember that echo has a speaker.")
            self.assertEqual(reference("a")["saved_facts"], ["Echo has a speaker"])
            self.assertEqual(reference("b")["saved_facts"], [])
            memory_command("a", "Forget that Echo has a speaker.")
            self.assertEqual(reference("a")["saved_facts"], [])

    def test_retains_only_recent_turns(self):
        with TemporaryDirectory() as folder, patch("memory.DIRECTORY", Path(folder)), \
                patch("memory.time.time", return_value=5000) as clock:
            for index in range(8):
                record_turn("a", str(index), "Reply")
            self.assertEqual(len(history("a")), 6)
            self.assertEqual(history("a")[0][0], "2")
            clock.return_value += 3601
            self.assertEqual(history("a"), [])

    def test_reads_project_notes_on_each_turn(self):
        with TemporaryDirectory() as folder, patch("memory.DIRECTORY", Path(folder)):
            notes = Path(folder) / "voice-projects.md"
            notes.write_text("Echo runs on the Dot.")
            self.assertEqual(reference("a")["project_notes"], "Echo runs on the Dot.")
            notes.write_text("Echo runs on the Dot. Comarchy has dictation.")
            self.assertIn("Comarchy has dictation.", reference("a")["project_notes"])


class SearchTest(unittest.TestCase):
    def test_lookup_supplies_only_approximate_location(self):
        location = {"city": "Reykjavík", "region": "Capital Region", "country": "IS"}
        result = {**location, "ip": "192.0.2.1", "loc": "1.23,4.56", "timezone": "Atlantic/Reykjavik"}
        with patch("turn.OPENAI.open") as open_response, patch("turn.datetime") as clock:
            clock.now.return_value.astimezone.return_value = datetime(2026, 1, 1, tzinfo=timezone.utc)
            open_response.return_value.__enter__.return_value.read.return_value = json.dumps(result)
            self.assertIsNone(approximate_location("What's my project's name?"))
            open_response.assert_not_called()
            self.assertEqual(approximate_location("What's the weather today?"),
                             {"type": "approximate", **location})
            result["timezone"] = "Asia/Tokyo"
            open_response.return_value.__enter__.return_value.read.return_value = json.dumps(result)
            self.assertIsNone(approximate_location("What's the weather today?"))

    def test_request_replays_context_and_enables_web_search_without_location(self):
        body = request_body("What about tomorrow?", [("Weather in York?", "Rain.")],
                            {"saved_facts": ["We work on Echo"]}, None)
        self.assertEqual(body["tools"], [{"type": "web_search"}])
        self.assertEqual([item["role"] for item in body["input"]],
                         ["developer", "user", "assistant", "user"])
        self.assertIn("We work on Echo", body["input"][0]["content"])
        self.assertFalse(body["store"])


class SpeechTest(unittest.TestCase):
    def test_sends_dot_recording_to_apple_dictation(self):
        with TemporaryDirectory() as folder, patch.dict("os.environ", {"ECHO_AI_DICTATION": "/test/dictate",
                                                                     "ECHO_AI_SPEECH_LANGUAGE": "en-US"}), \
                patch("speech.command", return_value="Hi.\n") as command:
            source = Path(folder) / "input.pcm"
            source.write_bytes(b"\x01\x00" * 240)
            self.assertEqual(transcribe(source), "Hi.")
            command.assert_called_once_with("/test/dictate", source.with_suffix(".wav"),
                                            "en-US", capture=True, timeout=12)

    def test_uses_available_neural_voice_for_english(self):
        with TemporaryDirectory() as folder, patch.dict("os.environ", {"ECHO_AI_SPEECH_LANGUAGE": "en",
                                                                     "ECHO_AI_SPEECH_VOICE": ""}), \
                patch("speech.KOKORO_MODEL", Path(folder)), patch("speech.KOKORO_VOICES", Path(folder)), \
                patch("pathlib.Path.is_file", return_value=True), \
                patch("speech.neural_speech", return_value=b"\x02\x00") as neural:
            destination = Path(folder) / "reply.pcm"
            speak("Hello.", destination)
            neural.assert_called_once_with("Hello.")
            self.assertEqual(destination.read_bytes(), b"\x02\x00")


if __name__ == "__main__":
    unittest.main()
