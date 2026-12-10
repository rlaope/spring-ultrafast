#!/usr/bin/env python3
"""Fixed-rate PetClinic soak driven by soak.sh (Python 3 stdlib plus oha)."""
import argparse
import ctypes
import datetime as dt
import hashlib
import http.client
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import socket
import statistics
import subprocess
import time
from urllib.parse import unquote, urlsplit

MINUTE = 60
FULL_MINUTES = 24 * 60
PATHS = ("/", "/vets", "/owners?lastName=")
PETCLINIC_REV = "1a87d2987d2cb7bd4247859db286b068cad1c40c"


def utc(ts):
    return dt.datetime.fromtimestamp(ts, dt.timezone.utc).isoformat(timespec="milliseconds")


def arguments():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path, help="prebuilt one-line Maven drop-in executable")
    p.add_argument("output", type=Path, help="new directory for logs, JSON and report")
    p.add_argument("--repo-commit", required=True, help="full spring-ultrafast build SHA")
    p.add_argument("--port", type=int, default=18480)
    p.add_argument("--rps", type=int, default=300, help="aggregate requests per second, not per URL")
    p.add_argument("--connections", type=int, default=32)
    p.add_argument("--minutes", type=int, default=FULL_MINUTES, help="shorter runs are smoke only")
    a = p.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", a.repo_commit):
        p.error("--repo-commit must be a full SHA")
    if not (0 < a.minutes <= FULL_MINUTES and a.rps > 0 and a.connections > 0 and 0 < a.port < 65536):
        p.error("invalid duration, rate, connection count or port")
    a.binary = a.binary.resolve()
    if not a.binary.is_file() or not os.access(a.binary, os.X_OK):
        p.error("binary must be an executable file")
    try:
        a.db = urlsplit(os.environ.get("DATABASE_URL", ""))
        if (a.db.scheme not in ("postgres", "postgresql") or a.db.hostname != "127.0.0.1"
                or not a.db.username or a.db.query or a.db.fragment
                or not re.fullmatch(r"/uf_soak_[a-z0-9_]+", a.db.path)):
            raise ValueError
        _ = a.db.port
    except ValueError:
        p.error("DATABASE_URL must point to a fresh uf_soak_* database on 127.0.0.1 (no URL options)")
    return a


def free_port(port):
    with socket.socket() as s:
        s.bind(("127.0.0.1", port))


def ready(server, port):
    deadline = time.monotonic() + 180
    # No redirects: every endpoint must return HTTP 200, just as in the load phase.
    while time.monotonic() < deadline:
        if server.poll() is not None:
            raise RuntimeError(f"binary exited at startup ({server.returncode}); see server.log")
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
        try:
            for path in PATHS:
                conn.request("GET", path)
                response = conn.getresponse()
                response.read()
                if response.status != 200:
                    break
            else:
                return
        except OSError:
            pass
        finally:
            conn.close()
        time.sleep(0.2)
    raise RuntimeError("readiness timed out; see server.log")


def rss_kib(pid):
    value = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)], text=True, timeout=5))
    if value <= 0:
        raise RuntimeError("resident memory could not be sampled")
    return value


class _RusageInfoV4(ctypes.Structure):
    # <sys/resource.h> struct rusage_info_v4; ri_phys_footprint is the 9th field.
    _fields_ = [("ri_uuid", ctypes.c_uint8 * 16)] + [
        (name, ctypes.c_uint64) for name in (
            "ri_user_time", "ri_system_time", "ri_pkg_idle_wkups", "ri_interrupt_wkups",
            "ri_pageins", "ri_wired_size", "ri_resident_size", "ri_phys_footprint",
            "ri_proc_start_abstime", "ri_proc_exit_abstime", "ri_child_user_time",
            "ri_child_system_time", "ri_child_pkg_idle_wkups", "ri_child_interrupt_wkups",
            "ri_child_pageins", "ri_child_elapsed_abstime", "ri_diskio_bytesread",
            "ri_diskio_byteswritten", "ri_cpu_time_qos_default", "ri_cpu_time_qos_maintenance",
            "ri_cpu_time_qos_background", "ri_cpu_time_qos_utility", "ri_cpu_time_qos_legacy",
            "ri_cpu_time_qos_user_initiated", "ri_cpu_time_qos_user_interactive",
            "ri_billed_system_time", "ri_serviced_system_time", "ri_logical_writes",
            "ri_lifetime_max_phys_footprint", "ri_instructions", "ri_cycles",
            "ri_billed_energy", "ri_serviced_energy", "ri_interval_max_phys_footprint",
            "ri_runnable_time", "ri_flags")]


MEMORY_METRIC = ("physical footprint (proc_pid_rusage)" if platform.system() == "Darwin"
                 else "VmRSS (/proc/<pid>/status)")


def memory_kib(pid):
    """Memory charged to the process. macOS `ps rss` drops when pages are compressed or
    swapped, so a leaking server can look flat or even shrink; the physical footprint
    (what Activity Monitor shows) keeps counting them."""
    if platform.system() == "Darwin":
        info = _RusageInfoV4()
        libc = ctypes.CDLL("/usr/lib/libSystem.B.dylib", use_errno=True)
        if libc.proc_pid_rusage(int(pid), 4, ctypes.byref(info)) != 0:
            raise RuntimeError(f"proc_pid_rusage failed: errno {ctypes.get_errno()}")
        value = info.ri_phys_footprint // 1024
    else:
        status = Path(f"/proc/{pid}/status").read_text(encoding="ascii")
        value = int(re.search(r"^VmRSS:\s+(\d+) kB$", status, re.M)[1])
    if value <= 0:
        raise RuntimeError("process memory could not be sampled")
    return value


def wait_until(deadline):
    while (remaining := deadline - time.monotonic()) > 0:
        time.sleep(remaining)


def mean_window(samples, start):
    values = [s["memory_kib"] for s in samples if start <= s["minute"] < start + 60]
    return statistics.mean(values) if len(values) == 60 else None


def summarize(doc):
    samples, intervals = doc["rss_samples"], doc["load_intervals"]
    second = mean_window(samples, 60)
    last = mean_window(samples, FULL_MINUTES - 60)
    growth = (last - second) * 100 / second if second and last is not None else None
    status, transport = {}, {}
    for interval in intervals:
        for key, total in (("http_status", status), ("transport_errors", transport)):
            for k, v in interval[key].items():
                total[k] = total.get(k, 0) + v
    requests = sum(status.values()) + sum(transport.values())
    errors = requests - status.get("200", 0)
    expected_requests = doc["config"]["rps"] * MINUTE * doc["config"]["minutes"]
    coverage = requests / expected_requests
    complete = (doc["finished"] is not None and not doc["failure"] and not doc["clock_gaps"]
                and len(samples) == len(intervals) == doc["config"]["minutes"])
    return {"memory_metric": MEMORY_METRIC,
            "memory_second_hour_mean_kib": second, "memory_last_hour_mean_kib": last,
            "memory_growth_pct": growth, "requests": requests, "errors": errors,
            "http_status": status, "transport_errors": transport,
            "fraction_of_scheduled_requests": coverage, "complete": complete,
            "passed": (complete and errors == 0 and coverage >= 0.99
                       and growth is not None and growth < 5)}


def checkpoint(out, doc):
    doc["summary"] = summarize(doc)
    tmp = out / "soak.json.tmp"
    tmp.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    tmp.replace(out / "soak.json")


def report(out, doc):
    s = doc["summary"]
    def number(value):
        return "not measured" if value is None else f"{value:,.3f}"
    verdict = ("PASS" if s["passed"] else "FAIL" if doc["config"]["minutes"] == FULL_MINUTES
               else "SMOKE ONLY (not a 24-hour verdict)")
    rows = ["# PetClinic Maven drop-in soak", "", f"**{verdict}** — [raw JSON](soak.json)", "",
            f"- Source: spring-ultrafast `{doc['repo_commit']}`; PetClinic `{doc['petclinic_commit']}`.",
            f"- Binary SHA-256: `{doc['binary_sha256']}`.",
            f"- UTC interval: {doc['started']} to {doc['finished'] or 'incomplete'}.",
            f"- Traffic: {doc['config']['rps']} req/s aggregate, one evenly weighted URL list, "
            f"{doc['config']['connections']} connections; {s['requests']:,} requests recorded "
            f"({s['fraction_of_scheduled_requests']:.2%} of schedule).",
            f"- Errors: **{s['errors']:,}** (non-200 responses and transport errors); "
            f"HTTP status counts `{s['http_status']}`, transport counts `{s['transport_errors']}`.",
            f"- Memory ({s['memory_metric']}) samples: {len(doc['rss_samples'])}; second-hour mean "
            f"{number(s['memory_second_hour_mean_kib'])} KiB; last-hour mean "
            f"{number(s['memory_last_hour_mean_kib'])} KiB; growth percent "
            f"{number(s['memory_growth_pct'])}. `ps` RSS is recorded beside it for reference only.",
            f"- Clock gaps (>120 seconds or a backwards clock): {len(doc['clock_gaps'])}.",
            f"- Runner failure: {doc['failure'] or 'none'}.", "",
            "A pass requires all 1,440 minute slots, at least 99% of scheduled requests, "
            "no clock gaps or errors, and last-hour mean memory growth strictly below 5% against "
            "the second hour. The traffic phase excludes readiness. A short run never passes."]
    (out / "soak.md").write_text("\n".join(rows) + "\n", encoding="utf-8")


def load_minute(cmd, seconds):
    # Each oha invocation retains results in memory; cap that at one minute and drain
    # in-flight requests rather than discarding them as deadline aborts.
    t0 = time.monotonic()
    ms = max(1, int(seconds * 1000))
    result = subprocess.run(cmd + ["-z", f"{ms}ms"], check=True, capture_output=True,
                            text=True, timeout=seconds + 15)
    raw = json.loads(result.stdout)
    status, errors = raw["statusCodeDistribution"], raw["errorDistribution"]
    if not (sum(status.values()) + sum(errors.values())):
        raise RuntimeError("oha reported zero requests")
    return {"scheduled_load_ms": ms, "elapsed_s": round(time.monotonic() - t0, 3),
            "http_status": status, "transport_errors": errors}


def exercise(a, out, doc):
    free_port(a.port)
    if shutil.disk_usage(out).free < 4 * 2**30:
        raise RuntimeError("BLOCKED-BY-HOST: less than 4 GiB free")
    urls = out / "urls.txt"
    urls.write_text("".join(f"http://127.0.0.1:{a.port}{p}\n" for p in PATHS), encoding="ascii")
    load = ["oha", "--no-tui", "--output-format", "json", "--urls-from-file", str(urls),
            "-q", str(a.rps), "-c", str(a.connections), "-w", "-t", "5s", "--worker-threads", "2"]
    server_args = [str(a.binary), "--server.address=127.0.0.1", f"--server.port={a.port}",
                   "--spring.profiles.active=postgres",
                   f"--spring.datasource.url=jdbc:postgresql://127.0.0.1:{a.db.port or 5432}{a.db.path}",
                   f"--spring.datasource.username={unquote(a.db.username)}",
                   f"--spring.datasource.password={unquote(a.db.password or '')}",
                   "--spring.datasource.hikari.maximum-pool-size=10"]
    with (out / "server.log").open("x", encoding="utf-8") as log:
        server = subprocess.Popen(server_args, cwd=out, stdout=log, stderr=subprocess.STDOUT)
        try:
            ready(server, a.port)
            start, prev = time.monotonic(), time.time()
            doc.update(started=utc(prev), expected_end=utc(prev + a.minutes * MINUTE), pid=server.pid)
            print(f"STARTED: {doc['started']} expected end {doc['expected_end']} pid {server.pid}", flush=True)
            for i in range(a.minutes + 1):
                wait_until(start + i * MINUTE)
                now = time.time()
                elapsed = time.monotonic() - start
                if now - prev > 120 or now < prev:
                    doc["clock_gaps"].append({"from": utc(prev), "to": utc(now), "wall_s": round(now - prev, 3)})
                prev = now
                if server.poll() is not None:
                    raise RuntimeError(f"binary exited during soak ({server.returncode}); see server.log")
                if i == a.minutes:
                    doc["finished"] = utc(now)
                    doc["elapsed_s"] = round(elapsed, 3)
                    break
                if shutil.disk_usage(out).free < 4 * 2**30:
                    raise RuntimeError("BLOCKED-BY-HOST: less than 4 GiB free")
                remaining = start + (i + 1) * MINUTE - time.monotonic()
                if remaining <= 0:
                    raise RuntimeError(f"missed traffic/RSS slot {i}")
                doc["rss_samples"].append({"minute": i, "utc": utc(now), "elapsed_s": round(elapsed, 3),
                                           "memory_kib": memory_kib(server.pid),
                                           "rss_kib": rss_kib(server.pid)})
                checkpoint(out, doc)
                interval = load_minute(load, start + (i + 1) * MINUTE - time.monotonic())
                doc["load_intervals"].append({"minute": i, **interval})
                if i == 0 or (i + 1) % 10 == 0:
                    print(f"minute {i + 1}/{a.minutes}: memory {doc['rss_samples'][-1]['memory_kib']} KiB; "
                          f"HTTP {interval['http_status']}; transport {interval['transport_errors']}", flush=True)
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()


def interrupted(*_):
    raise InterruptedError("soak interrupted")


def main():
    a = arguments()
    out = a.output.resolve()
    out.mkdir(mode=0o700)
    doc = {"schema": 2, "memory_metric": MEMORY_METRIC, "repo_commit": a.repo_commit, "petclinic_commit": PETCLINIC_REV,
           "binary_sha256": hashlib.sha256(a.binary.read_bytes()).hexdigest(),
           "binary_bytes": a.binary.stat().st_size, "host": platform.platform(),
           "oha": subprocess.check_output(["oha", "--version"], text=True, timeout=5).strip(),
           "config": {"minutes": a.minutes, "sample_interval_s": MINUTE, "rps": a.rps,
                      "connections": a.connections, "paths": PATHS, "port": a.port,
                      "profile": "postgres", "pool_size": 10},
           "started": None, "finished": None, "clock_gaps": [], "failure": None,
           "rss_samples": [], "load_intervals": []}
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    try:
        exercise(a, out, doc)
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as e:
        doc["failure"] = f"{type(e).__name__}: {e}"
    checkpoint(out, doc)
    report(out, doc)
    summary = doc["summary"]
    print(json.dumps(summary), flush=True)
    print(f"Wrote {out / 'soak.json'} and {out / 'soak.md'}", flush=True)
    if a.minutes == FULL_MINUTES:
        return 0 if summary["passed"] else 1
    return 0 if summary["complete"] and not summary["errors"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
