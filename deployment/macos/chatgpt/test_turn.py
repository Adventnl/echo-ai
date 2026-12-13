from http.client import HTTPSConnection
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
import ssl
import unittest
from unittest.mock import Mock, patch

from account import ChatGPTConnection, SignInInProgress, sign_in

from turn import UsageLimit, reply_events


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


if __name__ == "__main__":
    unittest.main()
