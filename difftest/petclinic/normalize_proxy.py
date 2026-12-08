#!/usr/bin/env python3
"""Normalizing reverse proxy for the PetClinic differential test (Python stdlib only).

`difftest/runner` (owned by the web slice) compares responses after its own normalization
(header filtering, JSON structure, HTML whitespace). The PetClinic adds values that differ on
every run and are not part of the behaviour under test. This proxy sits in front of one app
and replaces them with fixed tokens before the runner sees the response:

- the `JSESSIONID` session id (Tomcat and spring-ultrafast both generate 32 random hex
  digits): in `Set-Cookie`, in `Location` (`;jsessionid=...`) and in HTML links
  (URL rewriting) it becomes `<SESSION>`;
- the `timestamp` of Spring Boot's JSON error body becomes `<TIMESTAMP>`.

In the other direction, a request cookie `JSESSIONID=<SESSION>` is replaced with the session
id the app issued last, so a case file can follow a redirect with its flash message
(`POST /owners/new` then `GET /owners/11`) without knowing the real id.

usage: normalize_proxy.py LISTEN_PORT UPSTREAM_PORT
"""

import http.client
import http.server
import json
import re
import socketserver
import sys

SESSION_TOKEN = "<SESSION>"
SESSION_RE = re.compile(r"(?i)(jsessionid=)[0-9A-Fa-f]{16,}")


class State:
    last_session: "str | None" = None


def normalize_text(text: str) -> str:
    return SESSION_RE.sub(lambda m: m.group(1) + SESSION_TOKEN, text)


def normalize_body(body: bytes, content_type: str) -> bytes:
    ct = content_type.lower()
    if "json" in ct:
        try:
            value = json.loads(body)
        except ValueError:
            return body
        if isinstance(value, dict) and "timestamp" in value:
            value["timestamp"] = "<TIMESTAMP>"
        return json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()
    if ct.startswith("text/") or "html" in ct or "xml" in ct:
        return normalize_text(body.decode("utf-8", "replace")).encode()
    return body


def make_handler(upstream_port: int):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, format, *args):  # keep the runner output clean
            pass

        def _proxy(self):
            length = int(self.headers.get("Content-Length") or 0)
            body = self.rfile.read(length) if length else None
            headers = {}
            for k, v in self.headers.items():
                lk = k.lower()
                if lk in ("host", "connection", "content-length", "accept-encoding"):
                    continue
                if lk == "cookie" and SESSION_TOKEN in v:
                    v = v.replace(SESSION_TOKEN, State.last_session or "none")
                headers[k] = v
            conn = http.client.HTTPConnection("127.0.0.1", upstream_port, timeout=60)
            try:
                conn.request(self.command, self.path, body=body, headers=headers)
                res = conn.getresponse()
                data = res.read()
                out_headers = res.getheaders()
                status = res.status
            finally:
                conn.close()
            content_type = res.getheader("Content-Type") or ""
            data = normalize_body(data, content_type)
            self.send_response_only(status)
            for k, v in out_headers:
                lk = k.lower()
                if lk in ("content-length", "transfer-encoding", "date", "connection"):
                    if lk == "connection" and v.lower() == "close":
                        self.send_header(k, v)
                    continue
                if lk == "set-cookie":
                    m = re.match(r"JSESSIONID=([0-9A-Fa-f]+)", v)
                    if m:
                        State.last_session = m.group(1)
                        v = v.replace(m.group(1), SESSION_TOKEN)
                if lk == "location":
                    v = normalize_text(v)
                self.send_header(k, v)
            # Tomcat streams rendered pages (chunked) while hyper sends a length, and the
            # lengths differ with insignificant whitespace; the proxy always answers chunked
            # so the runner ignores `Content-Length` and compares the normalized bodies.
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            if self.command != "HEAD":
                if data:
                    self.wfile.write(b"%x\r\n%s\r\n" % (len(data), data))
                self.wfile.write(b"0\r\n\r\n")

        do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do_HEAD = do_OPTIONS = _proxy

    return Handler


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def main():
    listen, upstream = int(sys.argv[1]), int(sys.argv[2])
    Server(("127.0.0.1", listen), make_handler(upstream)).serve_forever()


if __name__ == "__main__":
    main()
