"""Authorize Echo AI to use a ChatGPT plan on this host."""

import base64
from contextlib import contextmanager
import fcntl
import hashlib
from http.client import HTTPSConnection
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import secrets
import ssl
import sys
import tempfile
import time
from urllib.error import HTTPError
from urllib.parse import parse_qs, urlencode, urlsplit
from urllib.request import HTTPSHandler, HTTPRedirectHandler, Request, build_opener
from uuid import uuid4
import webbrowser

import jwt
import truststore


DIRECTORY = Path.home() / ".config/echo-ai"
ACCOUNT = DIRECTORY / "chatgpt-account.json"
ISSUER = "https://auth.openai.com"
RESOURCE = "https://api.openai.com/v1"
PLAN_SCOPE = "chatgpt.tokens.use.direct"
DYNAMIC_CLIENT = "dynamic_agent_client"


class SignInInProgress(Exception):
    pass


class ChatGPTConnection(HTTPSConnection):
    def connect(self):
        # Retry early TLS disconnects before sending an authorization code or request body.
        for attempt in range(4):
            try:
                return super().connect()
            except ssl.SSLEOFError:
                if self.sock is not None:
                    self.sock.close()
                    self.sock = None
                if attempt == 3:
                    raise
                time.sleep(0.25)


class ChatGPTHTTPSHandler(HTTPSHandler):
    def https_open(self, request):
        return self.do_open(ChatGPTConnection, request, context=TLS)


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, request, response, code, message, headers, new_url):
        return None


TLS = truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
OPENAI = build_opener(ChatGPTHTTPSHandler(context=TLS), NoRedirect())


def save(path, record):
    with tempfile.NamedTemporaryFile(mode="w", dir=DIRECTORY, delete=False) as output:
        temporary = Path(output.name)
        try:
            json.dump(record, output)
            output.flush()
            os.fsync(output.fileno())
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


@contextmanager
def account_lock():
    DIRECTORY.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (DIRECTORY / "chatgpt.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def exchange(**form):
    request = Request(
        ISSUER + "/api/accounts/oauth/token",
        data=urlencode(dict(form, resource=RESOURCE)).encode(),
        headers={"Content-Type": "application/x-www-form-urlencoded"},
    )
    with OPENAI.open(request, timeout=12) as response:
        tokens = json.load(response)
    return tokens


def credentials(tokens, previous):
    scopes = tokens.get("scope", previous.get("scope", "")).split()
    if PLAN_SCOPE not in scopes or "resource.invoke" not in scopes:
        raise ValueError("ChatGPT plan permission was not granted")
    if tokens["token_type"].lower() != "bearer":
        raise ValueError("Unexpected ChatGPT token type")
    return {
        **previous,
        "access_token": tokens["access_token"],
        "refresh_token": tokens["refresh_token"],
        "scope": " ".join(scopes),
        "expires": time.time() + int(tokens["expires_in"]),
    }


def authorization():
    with account_lock():
        account = json.loads(ACCOUNT.read_text())
        if account["expires"] <= time.time() + 60:
            tokens = exchange(grant_type="refresh_token", client_id=account["client_id"],
                              refresh_token=account["refresh_token"])
            account = credentials(tokens, account)
            save(ACCOUNT, account)
        return account["access_token"], account["sub"]


def callback(state, authorization):
    result = {}

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_GET(self):
            url = urlsplit(self.path)
            query = parse_qs(url.query)
            returned_state = query.get("state", [])
            if url.path != "/auth/callback" or len(returned_state) != 1 or not secrets.compare_digest(
                returned_state[0], state
            ):
                self.send_error(400, "Invalid authorization callback")
                return
            result.update({key: values[0] for key, values in query.items() if len(values) == 1})
            self.send_response(200)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.end_headers()
            self.wfile.write(b"Return to Echo AI to see the sign-in result.")

        def setup(self):
            self.request.settimeout(3)
            super().setup()

    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        server.timeout = 1
        redirect = f"http://127.0.0.1:{server.server_port}/auth/callback"
        address = ISSUER + "/api/accounts/authorize?" + urlencode(
            dict(authorization, redirect_uri=redirect, state=state)
        )
        if not webbrowser.open(address):
            print(address, flush=True)
        deadline = time.monotonic() + 300
        while not result and time.monotonic() < deadline:
            server.handle_request()
    return redirect, result


def signing_keys():
    for attempt in range(4):
        try:
            with OPENAI.open(ISSUER + "/.well-known/jwks.json", timeout=5) as response:
                return jwt.PyJWKSet.from_dict(json.load(response))
        except OSError:
            if attempt == 3:
                raise
            time.sleep(0.5)


def sign_in():
    DIRECTORY.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (DIRECTORY / "chatgpt-signin.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise SignInInProgress from None
        authorize()


def authorize():
    keys = signing_keys()
    with account_lock():
        existing = json.loads(ACCOUNT.read_text()) if ACCOUNT.exists() else {}
        host = DIRECTORY / "chatgpt-host.json"
        if not host.exists():
            save(host, f"urn:uuid:{uuid4()}")
        host_id = json.loads(host.read_text())

    client = existing.get("client_id", DYNAMIC_CLIENT)
    nonce, state, verifier = (secrets.token_urlsafe(32) for _ in range(3))
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest())
    params = {
        "client_id": client, "response_type": "code", "ext_agent_host_id": host_id,
        "scope": f"openid profile email offline_access resource.invoke {PLAN_SCOPE}",
        "resource": RESOURCE, "nonce": nonce, "code_challenge_method": "S256",
        "code_challenge": challenge.decode().rstrip("="),
    }
    if client == DYNAMIC_CLIENT:
        params["agent_name_hint"] = "Echo AI"
    redirect, result = callback(state, params)
    issued = result.get("client_id", client)
    if result.get("error") == "access_denied":
        raise ValueError("ChatGPT plan access was declined")
    if "error" in result or "code" not in result or issued == DYNAMIC_CLIENT:
        raise ValueError("ChatGPT authorization did not complete")
    if client != DYNAMIC_CLIENT and issued != client:
        raise ValueError("ChatGPT returned an unexpected client")
    tokens = exchange(grant_type="authorization_code", client_id=issued, code=result["code"],
                      redirect_uri=redirect, code_verifier=verifier)
    identity = verify_identity(tokens["id_token"], issued, nonce, keys)
    if existing and existing["sub"] != identity["sub"]:
        raise ValueError("ChatGPT returned a different account")
    account = credentials(tokens, {"client_id": issued, "sub": identity["sub"]})
    with account_lock():
        if not existing and ACCOUNT.exists():
            raise ValueError("Another sign-in completed first")
        save(ACCOUNT, account)
    print("Echo AI is connected to ChatGPT.")


def verify_identity(token, client, nonce, keys):
    kid = jwt.get_unverified_header(token)["kid"]
    try:
        key = keys[kid]
    except KeyError:
        key = signing_keys()[kid]
    claims = jwt.decode(token, key.key, algorithms=["RS256"], audience=client, issuer=ISSUER,
                        options={"require": ["exp", "iat", "sub", "nonce"]})
    if not secrets.compare_digest(claims["nonce"], nonce):
        raise ValueError("Invalid ChatGPT sign-in nonce")
    return claims


if __name__ == "__main__":
    try:
        sign_in()
    except HTTPError as error:
        sys.exit(f"ChatGPT sign-in request failed (HTTP {error.code}).")
    except SignInInProgress:
        sys.exit("A ChatGPT sign-in is already in progress on this Mac.")
    except (OSError, ValueError, KeyError, jwt.PyJWTError) as error:
        sys.exit(f"ChatGPT sign-in failed ({type(error).__name__}). Check consent and connectivity.")
