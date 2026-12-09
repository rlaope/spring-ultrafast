#!/usr/bin/env python3
"""Replay one ordered HTTP trace against fresh JVM and native applications."""
import argparse
import contextlib
import dataclasses
import http.client
import pathlib
import re
import socket
import subprocess
import tempfile
import time
import urllib.parse
from typing import Optional
from http.cookies import SimpleCookie


@dataclasses.dataclass(frozen=True)
class Case:
    name: str
    path: str
    status: int = 200
    witness: str = ""
    form: Optional[dict] = None


CASES = (
    Case("view seeded entry", "/entries/1", witness="Alpha"),
    Case("view bean configuration", "/entries/2", witness="MiniMVC:Entries"),
    Case("view another entity", "/entries/3", witness="Beta"),
    Case("view missing entity", "/entries/99", 404, "Unknown entry"),
    Case("form prefill", "/entries/1/edit", witness='value="Alpha"'),
    Case("form missing entity", "/entries/99/edit", 404, "Unknown entry"),
    Case("blank name", "/entries/1/edit", witness="Name is required", form={"name": ""}),
    Case("space-only name", "/entries/1/edit", witness="Name is required", form={"name": "  "}),
    Case("oversized name", "/entries/1/edit", witness="Name is too long", form={"name": "x" * 26}),
    Case("invalid date", "/entries/1/edit", witness="not-a-date", form={"name": "Ok", "date": "not-a-date"}),
    Case("validation did not update row", "/api/entries/1", witness="Alpha"),
    Case("JPQL scalar label", "/api/entries/2", witness="Alpine"),
    Case("advice handles REST exception", "/api/entries/99", 404, "Unknown entry"),
    Case("first page", "/api/find?prefix=Al&page=0&size=1", witness="2:1"),
    Case("second page", "/api/find?prefix=Al&page=1&size=1", witness="2:1"),
    Case("page beyond end", "/api/find?prefix=Al&page=2&size=1", witness="2:0"),
    Case("both matches", "/api/find?prefix=Al&page=0&size=5", witness="2:2"),
    Case("literal percent", "/api/find?prefix=%25&page=0&size=5", witness="0:0"),
    Case("literal underscore", "/api/find?prefix=_&page=0&size=5", witness="0:0"),
    Case("absent match", "/api/find?prefix=Z&page=0&size=5", witness="0:0"),
    Case("cache miss", "/api/cache/1", witness="load-1"),
    Case("cache hit", "/api/cache/1", witness="load-1"),
    Case("distinct cache key", "/api/cache/2", witness="load-2"),
    Case("original cache key", "/api/cache/1", witness="load-1"),
    Case("transaction commit inserts", "/api/entries/7", 201, "stored", {"name": "Delta"}),
    Case("read committed row", "/api/entries/7", witness="Delta"),
    Case("transaction rollback inserts", "/api/entries/8", 404, "Unknown entry", {"name": "Epsilon", "rollback": "true"}),
    Case("rolled-back insert absent", "/api/entries/8", 404, "Unknown entry"),
    Case("transaction rollback updates", "/api/entries/7", 404, "Unknown entry", {"name": "Wrong", "rollback": "true"}),
    Case("rolled-back update unchanged", "/api/entries/7", witness="Delta"),
    Case("edited name and flash", "/entries/1/edit", 302, form={"name": "<New & Name>", "date": "2024-02-29", "extra": "ignored"}),
    Case("redirect consumes flash", "/entries/1", witness="2024-02-29"),
    Case("flash not replayed", "/entries/1", witness="&lt;New &amp; Name&gt;"),
    Case("saved name visible in REST", "/api/entries/1", witness="<New & Name>"),
    Case("derived query observes update", "/api/find?prefix=Al&page=0&size=5", witness="1:1"),
)

# Dates, transport framing, connection negotiation, and opaque session ids are
# not application payloads. Compare framework-visible headers and exact bodies.
HEADERS = ("Content-Type", "Location", "Cache-Control", "Content-Language", "Vary")


def exchange(port, case, cookies):
    headers = {"Host": "minimvc.test", "Accept-Language": "en"}
    if cookies:
        headers["Cookie"] = "; ".join(f"{name}={value}" for name, value in cookies.items())
    body = None
    if case.form is not None:
        headers["Content-Type"] = "application/x-www-form-urlencoded"
        body = urllib.parse.urlencode(case.form).encode()
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        conn.request("POST" if body is not None else "GET", case.path, body, headers)
        response = conn.getresponse()
        cookie_shapes = []
        for name, value in response.getheaders():
            if name.lower() != "set-cookie":
                continue
            cookie = SimpleCookie(value)
            for key, morsel in cookie.items():
                cookies[key] = morsel.value
                cookie_shapes.append((key, tuple((k, v) for k, v in morsel.items() if v)))
        visible = tuple(response.getheader(name) for name in HEADERS)
        if visible[1] is not None:
            location = re.sub(r"(;jsessionid=)[A-Za-z0-9._-]+", r"\g<1><session>", visible[1])
            visible = (visible[0], location, *visible[2:])
        return response.status, visible, cookie_shapes, response.read()
    finally:
        conn.close()


@contextlib.contextmanager
def server(command, directory, log_path):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with log_path.open("w+") as log:
        proc = subprocess.Popen([*command, f"--server.port={port}", "--server.address=127.0.0.1"],
                                cwd=directory, stdout=log, stderr=subprocess.STDOUT)
        try:
            until = time.monotonic() + 60
            while proc.poll() is None and time.monotonic() < until:
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                        break
                except OSError:
                    time.sleep(0.1)
            else:
                log.seek(0)
                raise RuntimeError(f"server did not listen: {command}\n{log.read()}")
            yield port
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def replay(command, directory, log_path):
    cookies = {}
    with server(command, directory, log_path) as port:
        return [exchange(port, case, cookies) for case in CASES]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--java", required=True)
    parser.add_argument("--jar", required=True, type=pathlib.Path)
    parser.add_argument("--native", type=pathlib.Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="minimvc-") as scratch:
        directory = pathlib.Path(scratch)
        jvm = replay([args.java, "-jar", str(args.jar.resolve())], directory, directory / "jvm.log")
        oracle_errors = 0
        for case, oracle in zip(CASES, jvm):
            flash_replayed = case.name == "flash not replayed" and b"2024-02-29" in oracle[3]
            missing_redirect = case.name == "edited name and flash" and (
                oracle[1][1] != "/entries/1;jsessionid=<session>" or not oracle[2]
            )
            if oracle[0] != case.status or case.witness.encode() not in oracle[3] or flash_replayed or missing_redirect:
                oracle_errors += 1
                print(f"JVM oracle error: {case.name}\n{oracle!r}")
        if oracle_errors:
            raise SystemExit(f"{len(CASES)} JVM cases: {oracle_errors} oracle errors")
        if args.native is None:
            print(f"{len(CASES)} JVM cases passed; no native comparison")
            return
        native = replay([str(args.native.resolve())], directory, directory / "native.log")
        differences = 0
        for case, oracle, actual in zip(CASES, jvm, native):
            if oracle != actual:
                differences += 1
                print(f"DIFF {case.name}\nJVM:    {oracle!r}\nNative: {actual!r}")
        print(f"{len(CASES)} cases: {len(CASES) - differences} identical, {differences} different")
        raise SystemExit(bool(differences))


if __name__ == "__main__":
    main()
