"""Run the independently built Spring Boot and native Security samples on loopback."""
import base64
import hashlib
import hmac
import http.cookiejar
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import HTTPCookieProcessor, HTTPRedirectHandler, Request, build_opener

KEY = b"spring-ultrafast-twin-only-key-123456"


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def token(claims, key=KEY):
    def b64(raw):
        return base64.urlsafe_b64encode(raw).rstrip(b"=")
    message = b64(b'{"alg":"HS256"}') + b"." + b64(json.dumps(claims).encode())
    return (message + b"." + b64(hmac.new(key, message, hashlib.sha256).digest())).decode()


def loopback_port():
    with socket.socket() as server:
        server.bind(("127.0.0.1", 0))
        return server.getsockname()[1]


def probes(base):
    jar = http.cookiejar.CookieJar()
    client = build_opener(NoRedirect(), HTTPCookieProcessor(jar))
    outcomes = {}

    def probe(label, path, expected, *, form=None, headers=None):
        request = Request(base + path, data=None if form is None else urlencode(form).encode(),
                          headers={"Accept": "application/json", **(headers or {})})
        try:
            response = client.open(request, timeout=4)
        except HTTPError as error:
            response = error
        with response:
            status = response.getcode()
            assert status is not None
            raw = response.read().decode()
            normalized = raw
            if raw and "application/json" in response.headers.get("Content-Type", "") and (status >= 400 or path == "/csrf"):
                raw = json.loads(raw)
                normalized = raw
                if isinstance(raw, dict):
                    raw.pop("timestamp", None)
                    if "token" in raw:
                        assert isinstance(raw["token"], str) and raw["token"], label
                        normalized = {**raw, "token": "<dynamic>"}
            location = response.headers.get("Location", "")
            parsed = urlsplit(location)
            redirect = parsed.path + ("?" + parsed.query if parsed.query else "")
            challenge = response.headers.get("WWW-Authenticate", "")
            code = re.search(r'\berror="([^"]+)"', challenge)
            outcomes[label] = (response.status, redirect, challenge.split(" ")[0], code[1] if code else "", normalized)
            assert response.status == expected, (label, expected, outcomes[label])
            return raw

    probe("anonymous-redirect", "/who", 302)
    # Start a new browser so the anonymous request cache doesn't affect the default redirect case.
    jar.clear()
    first = probe("csrf-token", "/csrf", 200)
    probe("login-csrf-denied", "/login", 403, form={"username": "alice", "password": "fixture-password"})
    with_csrf = {"username": "alice", first["parameterName"]: first["token"]}
    probe("login-bad-password", "/login", 302, form={**with_csrf, "password": "wrong"})
    probe("login-ok", "/login", 302, form={**with_csrf, "password": "fixture-password"})
    probe("session-who", "/who", 200)
    probe("role-denied", "/admin", 403)
    probe("write-missing-csrf", "/write", 403, form={})
    probe("write-stale-csrf", "/write", 403, form={first["parameterName"]: first["token"]})
    fresh = probe("rotated-csrf-token", "/csrf", 200)
    assert fresh["token"] != first["token"]
    probe("write-ok", "/write", 200, form={}, headers={fresh["headerName"]: fresh["token"]})
    jar.clear()
    probe("jwt-anonymous", "/api/who", 401)
    good = {"sub": "alice", "scope": "read", "exp": int(time.time()) + 600}
    probe("jwt-valid", "/api/who", 200, headers={"Authorization": "Bearer " + token(good)})
    probe("jwt-wrong-scope", "/api/who", 403, headers={"Authorization": "Bearer " + token({**good, "scope": "write"})})
    probe("jwt-wrong-key", "/api/who", 401, headers={"Authorization": "Bearer " + token(good, b"a different test-only key")})
    probe("jwt-expired", "/api/who", 401, headers={"Authorization": "Bearer " + token({**good, "exp": 1})})
    probe("jwt-not-saved-in-session", "/api/who", 401)
    assert outcomes["session-who"][-1] == outcomes["jwt-valid"][-1] == "alice"
    return outcomes


def main(native, jar):
    with tempfile.TemporaryDirectory() as temp:
        servers = []
        try:
            outcomes = []
            for name, command in [("java", [str(Path(os.environ["JAVA_HOME"]) / "bin/java"), "-jar", jar]),
                                  ("native", [native])]:
                port = loopback_port()
                args = [f"--server.port={port}", "--server.address=127.0.0.1"] if name == "java" else [str(port)]
                logfile = Path(temp) / f"{name}.log"
                with logfile.open("w") as log:
                    child = subprocess.Popen(command + args, stdout=log, stderr=log)
                servers.append(child)
                base = f"http://127.0.0.1:{port}"
                for _ in range(200):
                    if child.poll() is not None:
                        raise RuntimeError(logfile.read_text())
                    try:
                        request = Request(base + "/ready")
                        with build_opener(NoRedirect()).open(request, timeout=1) as response:
                            if response.read() == b"ready":
                                break
                    except URLError:
                        time.sleep(0.15)
                else:
                    raise RuntimeError(logfile.read_text())
                outcomes.append(probes(base))
            different = 0
            for case, jvm in outcomes[0].items():
                rust = outcomes[1][case]
                if jvm != rust:
                    different += 1
                    print(f"{case}: Java {jvm!r} != Rust {rust!r}")
            print(f"{len(outcomes[0])} cases: {len(outcomes[0]) - different} identical, {different} different")
            return int(different != 0)
        finally:
            for child in servers:
                child.terminate()
            for child in servers:
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
