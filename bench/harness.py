#!/usr/bin/env python3
"""PetClinic benchmark harness (driven by bench/run.sh). Python 3 stdlib only, no network
except what Maven needs for the Java builds.

Targets
  jvm        Spring Boot packaged jar, `java -jar` (no devtools: the repackaged jar excludes it)
  vt         same jar + --spring.threads.virtual.enabled=true
  native     Spring Boot GraalVM native image (`./mvnw -Pnative native:compile`)
  ultrafast  apps/petclinic, `cargo build --release`
  dropin     unchanged PetClinic, built by swapping only the Spring Boot Maven plug-in
  starter    Spring Boot packaged jar plus Ultrafast's Hyper HTTP connector

Per repeat and target (targets rotate order each repeat so no target always runs first):
  1. reset the target's database (fresh schema + data; uf_bench_java, uf_bench_rust or uf_bench_starter)
  2. startup: hyperfine -N --warmup 1 --runs STARTUP_RUNS of bench-startup-probe
     (process start -> first HTTP 200 on GET /)
  3. start one long-running server, wait for 200, settle 2 s, idle RSS (ps -o rss)
  4. warm-up: oha max rate, WARMUP seconds per endpoint, results discarded
  5. per endpoint: oha fixed rate (FIXED_RPS, --latency-correction) and oha max rate,
     DURATION seconds each, CONNECTIONS connections
  6. RSS after load, stop the server
Every run is written to bench/results/<date>-<host>.json; bench/report.py turns that JSON into
the markdown summary and SVG charts. No number is ever written by hand.
"""

import argparse
import atexit
import datetime
import glob
import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
import urllib.parse
import urllib.request

from soak import PETCLINIC_REV

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench")
WORK = os.path.abspath(os.environ.get("BENCH_WORK", os.path.join(ROOT, "target", "bench")))
RESULTS = os.path.abspath(os.environ.get("BENCH_RESULTS_DIR", os.path.join(BENCH, "results")))
LOGS = os.path.join(WORK, "logs")
REF = os.environ.get("PETCLINIC_REF", os.path.join(ROOT, "..", "spring-ultrafast-ref", "spring-petclinic"))
JAVA_DIR = os.path.join(WORK, "petclinic-java")
NATIVE_DIR = os.path.join(WORK, "petclinic-native")
STARTER_DIR = os.path.join(WORK, "petclinic-starter")
REFERENCE_DIR = os.path.join(WORK, "reference")
STARTER_BUILDER = os.path.join(ROOT, "jvm", "starter", "build-petclinic.sh")
RUST_APP_DIR = os.path.join(ROOT, "apps", "petclinic")
RUST_BIN = os.path.join(ROOT, "target", "release", "petclinic")
PROBE_BIN = os.path.join(ROOT, "target", "release", "bench-startup-probe")
DROPIN_BIN = os.path.realpath(os.environ["DROPIN_BIN"]) if os.environ.get("DROPIN_BIN") else None
DROPIN_COMMIT = os.environ.get("DROPIN_COMMIT", "")
PSQL = shutil.which("psql") or "/opt/homebrew/opt/postgresql@17/bin/psql"

ALL_TARGETS = ["jvm", "vt", "native", "ultrafast", "dropin", "starter"]
TARGETS = [t for t in os.environ.get("TARGETS", ",".join(ALL_TARGETS)).split(",") if t]
REPEATS = int(os.environ.get("REPEATS", "3"))
STARTUP_RUNS = int(os.environ.get("STARTUP_RUNS", "10"))
DURATION = int(os.environ.get("DURATION", "15"))
WARMUP = int(os.environ.get("WARMUP", "30"))
CONNECTIONS = int(os.environ.get("CONNECTIONS", "64"))
FIXED_RPS = int(os.environ.get("FIXED_RPS", "1000"))
POOL_SIZE = int(os.environ.get("POOL_SIZE", "10"))
PORT = int(os.environ.get("BENCH_PORT", "18180"))
QUIET_WAIT = int(os.environ.get("QUIET_WAIT", "300"))
LOAD_MAX = float(os.environ.get("LOAD_MAX", str((os.cpu_count() or 4) / 2)))
SKIP_BUILD = os.environ.get("SKIP_BUILD", "0") == "1"
NATIVE_BUILD_LIMIT = int(os.environ.get("NATIVE_BUILD_LIMIT", "2700"))

ENDPOINTS = [
    {"name": "vets_json", "path": "/vets", "desc": "GET /vets (JSON, database)"},
    {"name": "owners_html", "path": "/owners?lastName=", "desc": "GET /owners?lastName= (HTML, database, paged list)"},
    {"name": "welcome_html", "path": "/", "desc": "GET / (HTML welcome page, no database)"},
]

# Method caveats that belong next to the numbers (text only; the report prints them verbatim).
NOTES = [
    "Both apps run as shipped. The Java PetClinic's VetRepository is @Cacheable(\"vets\") (JCache), so "
    "after the first request Java serves GET /vets from an in-memory cache; the spring-ultrafast port has "
    "no cache yet and queries PostgreSQL on every GET /vets. The /vets rows compare a cache hit (Java) "
    "with a database round trip (Rust).",
    "GET /owners?lastName= hits the database on every request on all targets (no cache in either app).",
    "The JVM targets run on the Homebrew OpenJDK; the native target is built with GraalVM CE, whose JDK "
    "version differs (both versions are recorded under tools).",
    "Server and client (oha) share the same machine; the client's CPU use is the same for every target "
    "at a fixed rate but competes with the server at max rate.",
    "Startup includes the probe's own overhead (one process spawn, a 2 ms polling interval and a SIGKILL), "
    "identical for every target.",
]

LIVE = set()  # process-group ids we started


def log(msg):
    print(f"[bench {time.strftime('%H:%M:%S')}] {msg}", flush=True)


def sh(cmd, **kw):
    return subprocess.run(cmd, check=True, text=True, capture_output=True, **kw).stdout


def try_sh(cmd, **kw):
    try:
        p = subprocess.run(cmd, text=True, capture_output=True, **kw)
        return (p.stdout + p.stderr).strip()
    except OSError as e:
        return f"unavailable: {e}"


# ---------------------------------------------------------------- processes

def start(cmd, cwd, logname, env=None):
    logf = open(os.path.join(LOGS, logname), "w")
    p = subprocess.Popen(cmd, cwd=cwd, stdout=logf, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                         start_new_session=True, env=env)
    LIVE.add(p.pid)
    return p


def stop(p):
    if p is None:
        return
    try:
        os.killpg(p.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        p.wait(timeout=20)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        p.wait()
    LIVE.discard(p.pid)


def stop_all():
    for pgid in list(LIVE):
        try:
            os.killpg(pgid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    LIVE.clear()


atexit.register(stop_all)
signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))


def http_status(url):
    try:
        with urllib.request.urlopen(url, timeout=10) as r:
            return r.status, r.headers.get("Content-Type", "")
    except urllib.error.HTTPError as e:
        return e.code, e.headers.get("Content-Type", "")
    except Exception:
        return None, ""


def wait_200(p, url, limit=180):
    t0 = time.monotonic()
    while time.monotonic() - t0 < limit:
        if http_status(url)[0] == 200:
            return time.monotonic() - t0
        if p.poll() is not None:
            raise RuntimeError(f"server exited early with {p.returncode}")
        time.sleep(0.05)
    raise RuntimeError(f"no HTTP 200 from {url} within {limit}s")


def rss_kb(pid):
    out = try_sh(["ps", "-o", "rss=", "-p", str(pid)])
    return int(out) if out.isdigit() else None


def port_free(port):
    import socket
    with socket.socket() as s:
        return s.connect_ex(("127.0.0.1", port)) != 0


def foreign_processes():
    """Relevant workloads not started by this harness, without leaking command arguments."""
    names = {"java", "petclinic", "spring-petclinic", "oha", "native-image", "rustc", "cargo", "gradle", "mvn"}
    if DROPIN_BIN:
        names.add(os.path.basename(DROPIN_BIN))
    rows = []
    for line in sh(["ps", "-axo", "pid=,comm="]).splitlines():
        pid, exe = line.split(None, 1)
        name = os.path.basename(exe)
        if name in names and int(pid) not in LIVE:
            rows.append(f"{pid} {name}")
    return rows


def host_noise():
    rows = foreign_processes()
    load = os.getloadavg()
    return {"quiet": not rows and load[0] < LOAD_MAX, "foreign": rows,
            "rustc_processes": sum(row.endswith(" rustc") for row in rows),
            "loadavg": [round(x, 2) for x in load]}


def wait_quiet():
    """Wait up to QUIET_WAIT seconds before measuring; retain the decision in the JSON."""
    t0 = time.monotonic()
    deadline = t0 + QUIET_WAIT
    while True:
        info = host_noise()
        now = time.monotonic()
        if info["quiet"] or now >= deadline:
            return {**info, "waited_s": round(now - t0, 1)}
        time.sleep(min(5, deadline - now))


# ---------------------------------------------------------------- database

def db_params():
    url = os.environ.get("DATABASE_URL")
    if not url:
        src = open(os.path.join(ROOT, "crates", "ultrafast-jdbc", "src", "datasource.rs")).read()
        url = re.search(r'pub const DEFAULT_URL: &str = "(.*)";', src).group(1)
    u = urllib.parse.urlparse(url)
    return {"user": urllib.parse.unquote(u.username or "postgres"),
            "password": urllib.parse.unquote(u.password or ""),
            "host": u.hostname or "localhost", "port": u.port or 5432}


DB = db_params()


def reset_db(name):
    env = dict(os.environ, PGPASSWORD=DB["password"])
    sh([PSQL, f"host={DB['host']} port={DB['port']} user={DB['user']} dbname=postgres", "-q",
        "-v", "ON_ERROR_STOP=1", "-c", f"DROP DATABASE IF EXISTS {name} WITH (FORCE)",
        "-c", f"CREATE DATABASE {name}"], env=env)


# ---------------------------------------------------------------- targets

def java_home():
    jh = os.environ.get("JAVA_HOME")
    if not jh and os.path.isdir("/opt/homebrew/opt/openjdk"):
        jh = "/opt/homebrew/opt/openjdk"
    return jh


def graalvm_home():
    gh = os.environ.get("GRAALVM_HOME")
    if gh:
        return gh
    hits = sorted(glob.glob(os.path.join(ROOT, "..", "spring-ultrafast-ref", "graalvm",
                                         "graalvm-community-*", "Contents", "Home")))
    return os.path.abspath(hits[-1]) if hits else None


def java_jar(directory=JAVA_DIR):
    hits = sorted(glob.glob(os.path.join(directory, "target", "spring-petclinic-*.jar")))
    hits = [h for h in hits if not h.endswith("-plain.jar")]
    return hits[-1] if hits else None


def native_bin():
    p = os.path.join(NATIVE_DIR, "target", "spring-petclinic")
    return p if os.path.isfile(p) and os.access(p, os.X_OK) else None


def spring_args(db):
    return [f"--server.port={PORT}", "--spring.profiles.active=postgres",
            f"--spring.datasource.url=jdbc:postgresql://{DB['host']}:{DB['port']}/{db}",
            f"--spring.datasource.username={DB['user']}", f"--spring.datasource.password={DB['password']}",
            f"--spring.datasource.hikari.maximum-pool-size={POOL_SIZE}"]


def target_spec(t):
    """(cmd, cwd, database) for a target; None when the artifact is missing."""
    if t in ("jvm", "vt"):
        jar = java_jar()
        if not jar:
            return None
        jh = java_home()
        java = os.path.join(jh, "bin", "java") if jh else "java"
        cmd = [java, "-jar", jar] + spring_args("uf_bench_java")
        if t == "vt":
            cmd.append("--spring.threads.virtual.enabled=true")
        return cmd, JAVA_DIR, "uf_bench_java"
    if t == "dropin":
        if not DROPIN_BIN or not os.path.isfile(DROPIN_BIN) or not os.access(DROPIN_BIN, os.X_OK):
            return None
        db = "uf_bench_dropin"
        return [DROPIN_BIN] + spring_args(db), WORK, db
    if t == "starter":
        jar = java_jar(STARTER_DIR)
        if not jar:
            return None
        db = "uf_bench_starter"
        jh = java_home()
        java = os.path.join(jh, "bin", "java") if jh else "java"
        cmd = [java, "--enable-native-access=ALL-UNNAMED", "-jar", jar]
        return cmd + spring_args(db), STARTER_DIR, db
    if t == "native":
        nb = native_bin()
        return ([nb] + spring_args("uf_bench_java"), NATIVE_DIR, "uf_bench_java") if nb else None
    if t == "ultrafast":
        if not os.access(RUST_BIN, os.X_OK):
            return None
        cmd = [RUST_BIN, f"--server.port={PORT}",
               f"--spring.datasource.url=jdbc:postgresql://{DB['host']}:{DB['port']}/uf_bench_rust",
               f"--spring.datasource.username={DB['user']}", f"--spring.datasource.password={DB['password']}",
               f"--spring.datasource.hikari.maximum-pool-size={POOL_SIZE}"]
        return cmd, RUST_APP_DIR, "uf_bench_rust"
    raise ValueError(t)


def redact(cmd):
    """Shell-quoted command line with the repo path shortened and DB credentials masked (by argument,
    never by substring: the password may be a common word)."""
    out = []
    for c in cmd:
        for key in ("--spring.datasource.username=", "--spring.datasource.password="):
            if c.startswith(key):
                c = key + "***"
        out.append(shlex.quote(c.replace(ROOT, "<repo>")))
    return " ".join(out)


# ---------------------------------------------------------------- builds

def require_disk():
    if shutil.disk_usage(ROOT).free < 4 * 2**30:
        raise SystemExit("BLOCKED-BY-HOST: less than 4 GiB free")


def extract_reference(dest):
    os.makedirs(dest, exist_ok=True)
    with subprocess.Popen(["git", "-C", REF, "archive", PETCLINIC_REV], stdout=subprocess.PIPE) as source:
        assert source.stdout is not None
        subprocess.run(["tar", "-xf", "-", "-C", dest], stdin=source.stdout, check=True)
        source.stdout.close()
        if source.wait() != 0:
            raise RuntimeError(f"could not archive pinned PetClinic {PETCLINIC_REV}")


def build(meta, targets):
    os.makedirs(LOGS, exist_ok=True)
    require_disk()
    blocked = {}
    meta["builds"] = {"skipped": SKIP_BUILD}
    env = dict(os.environ, CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="3",
               CARGO_TARGET_DIR=os.path.join(ROOT, "target"))
    if jh := java_home():
        env["JAVA_HOME"] = jh

    def step(name, affected, run):
        require_disk()
        t0 = time.monotonic()
        log(f"building {name} (log {LOGS}/{name}-build.log)")
        try:
            run()
        except (RuntimeError, OSError, subprocess.SubprocessError) as e:
            message = f"{name} build failed: {type(e).__name__}; see {name}-build.log"
            if isinstance(e, subprocess.CalledProcessError):
                message += f" (exit {e.returncode})"
            if isinstance(e, subprocess.TimeoutExpired):
                message += f" (limit {e.timeout}s)"
            for t in affected:
                blocked[t] = message
            log(message)
        meta["builds"][f"{name}_s"] = round(time.monotonic() - t0, 1)

    def command(name, cmd, cwd=ROOT, environ=env, timeout=None):
        with open(os.path.join(LOGS, f"{name}-build.log"), "w") as out:
            subprocess.run(cmd, check=True, cwd=cwd, env=environ, stdout=out,
                           stderr=subprocess.STDOUT, timeout=timeout)

    def java_build(name, dest, cmd, environ, timeout=None):
        if os.path.exists(dest):
            # Bench build outputs only; do not reuse a previously built artifact after a failed build.
            shutil.rmtree(dest)
        extract_reference(dest)
        command(name, cmd, dest, environ, timeout)

    if not SKIP_BUILD:
        step("startup-probe", [t for t in targets], lambda: command(
            "startup-probe", ["cargo", "build", "--locked", "--release", "-p", "bench-startup-probe"]))
        if "ultrafast" in targets:
            step("hand-port", ["ultrafast"], lambda: command(
                "hand-port", ["cargo", "build", "--locked", "--release", "-p", "petclinic"]))
        mvn = ["./mvnw", "-B", "-DskipTests", "-Dcheckstyle.skip=true", "-Dspring-javaformat.skip=true",
               "-Djacoco.skip=true"]
        if any(t in targets for t in ("jvm", "vt")):
            step("jvm", ["jvm", "vt"], lambda: java_build("jvm", JAVA_DIR, mvn + ["package"], env))
        if "native" in targets:
            gh = graalvm_home()
            if not gh:
                blocked["native"] = "BLOCKED-BY-HOST: no GraalVM CE found (set GRAALVM_HOME)"
            else:
                step("native", ["native"], lambda: java_build(
                    "native", NATIVE_DIR, mvn + ["-Pnative", "native:compile"],
                    dict(env, JAVA_HOME=gh, PATH=os.path.join(gh, "bin") + ":" + env["PATH"]),
                    NATIVE_BUILD_LIMIT))
        if "starter" in targets:
            def starter_build():
                extract_reference(REFERENCE_DIR)
                command("starter", ["bash", STARTER_BUILDER, REFERENCE_DIR, STARTER_DIR])
            step("starter", ["starter"], starter_build)
    else:
        log("SKIP_BUILD=1: reusing existing builds")

    if "dropin" in targets and not re.fullmatch(r"[0-9a-f]{40}", DROPIN_COMMIT):
        blocked["dropin"] = "set DROPIN_BIN to the pinned Maven artifact and DROPIN_COMMIT to its full build SHA"
    for t in targets:
        if target_spec(t) is None:
            blocked.setdefault(t, f"artifact missing for {t} (build failed or no prebuilt artifact)")
        if not os.access(PROBE_BIN, os.X_OK):
            blocked.setdefault(t, "bench-startup-probe artifact is missing")
    return {t: blocked[t] for t in targets if t in blocked}


# ---------------------------------------------------------------- measurements

def measure_startup(t, cmd, cwd):
    out = os.path.join(WORK, f"hyperfine-{t}.json")
    probe = [PROBE_BIN, f"http://127.0.0.1:{PORT}/", cwd] + cmd
    subprocess.run(["hyperfine", "-N", "--warmup", "1", "--runs", str(STARTUP_RUNS), "--style", "basic",
                    "--command-name", t, "--export-json", out, " ".join(shlex.quote(c) for c in probe)],
                   check=True, stdout=subprocess.DEVNULL)
    r = json.load(open(out))["results"][0]
    os.remove(out)
    if "summary" in r:  # hyperfine 2.x
        s = r["summary"]["time_wall_clock"]
        times = [m["time_wall_clock"]["value"] for m in r["measurements"]]
        med, mean, sd, lo, hi = s["median"], s["mean"], s["stddev"], s["min"], s["max"]
    else:  # hyperfine 1.x
        times = r["times"]
        med, mean, sd, lo, hi = r["median"], r["mean"], r["stddev"], r["min"], r["max"]
    return {"median_ms": med * 1000, "mean_ms": mean * 1000, "stddev_ms": (sd or 0) * 1000,
            "min_ms": lo * 1000, "max_ms": hi * 1000, "runs_ms": [x * 1000 for x in times]}


def oha(url, duration, rate=None):
    cmd = ["oha", "--no-tui", "--output-format", "json", "-z", f"{duration}s", "-c", str(CONNECTIONS), "-w"]
    if rate:
        cmd += ["-q", str(rate), "--latency-correction"]
    d = json.loads(sh(cmd + [url]))
    s, lp = d["summary"], d["latencyPercentiles"]
    ms = lambda v: None if v is None else v * 1000
    return {"rps": s["requestsPerSec"], "success_rate": s["successRate"], "p50_ms": ms(lp.get("p50")),
            "p90_ms": ms(lp.get("p90")), "p99_ms": ms(lp.get("p99")), "p999_ms": ms(lp.get("p99.9")),
            "max_ms": ms(s.get("slowest")), "bytes_per_request": s.get("sizePerRequest"),
            "status": d.get("statusCodeDistribution", {}), "errors": d.get("errorDistribution", {})}


def run_target(t, cmd, cwd, db, res):
    require_disk()
    res["quiet_before_startup"] = wait_quiet()
    if not res["quiet_before_startup"]["quiet"]:
        raise RuntimeError("host not quiet before startup; measurement skipped")
    if not port_free(PORT):
        raise RuntimeError(f"port {PORT} busy")
    reset_db(db)
    log(f"{t}: startup x{STARTUP_RUNS} (hyperfine)")
    res["startup"] = measure_startup(t, cmd, cwd)
    log(f"{t}: startup median {res['startup']['median_ms']:.0f} ms")
    res["quiet_before_load"] = wait_quiet()
    if not res["quiet_before_load"]["quiet"]:
        raise RuntimeError("host not quiet before load; measurement skipped")
    p = start(cmd, cwd, f"{t}.log")
    try:
        wait_200(p, f"http://127.0.0.1:{PORT}/")
        if t == "starter":
            with open(os.path.join(LOGS, "starter.log")) as server_log:
                if "Ultrafast Hyper HTTP/1 listener started" not in server_log.read():
                    raise RuntimeError("PetClinic did not start with the Ultrafast Hyper connector")
        time.sleep(2)
        res["rss_idle_kb"] = rss_kb(p.pid)
        res["content_types"] = {e["name"]: http_status(f"http://127.0.0.1:{PORT}{e['path']}")[1] for e in ENDPOINTS}
        log(f"{t}: warm-up {WARMUP}s per endpoint")
        for e in ENDPOINTS:
            oha(f"http://127.0.0.1:{PORT}{e['path']}", WARMUP)
        res["rss_after_warmup_kb"] = rss_kb(p.pid)
        res["load"] = {}
        for e in ENDPOINTS:
            url = f"http://127.0.0.1:{PORT}{e['path']}"
            fixed = oha(url, DURATION, FIXED_RPS)
            maxr = oha(url, DURATION)
            res["load"][e["name"]] = {"fixed": fixed, "max": maxr}
            log(f"{t}: {e['name']} max {maxr['rps']:.0f} rps p99 {maxr['p99_ms']:.2f} ms; "
                f"fixed {FIXED_RPS} rps p99 {fixed['p99_ms']:.2f} ms")
        res["rss_after_load_kb"] = rss_kb(p.pid)
    finally:
        stop(p)
    return res


# ---------------------------------------------------------------- metadata

def sysctl(key):
    return try_sh(["sysctl", "-n", key])


def host_meta():
    cpu = sysctl("machdep.cpu.brand_string")
    return {"cpu": cpu, "ncpu": int(sysctl("hw.ncpu") or 0), "memsize_bytes": int(sysctl("hw.memsize") or 0),
            "os": f"{try_sh(['sw_vers', '-productName'])} {try_sh(['sw_vers', '-productVersion'])} "
                  f"({try_sh(['sw_vers', '-buildVersion'])})",
            "kernel": platform.release(), "arch": platform.machine()}


def release_profile():
    txt = open(os.path.join(ROOT, "Cargo.toml")).read()
    sections = re.findall(r"(?ms)^\[profile\.release[^\]]*\].*?(?=^\[|\Z)", txt)
    return {"profile": "release (cargo build --release)",
            "overrides_in_Cargo_toml": [s.strip() for s in sections] or "none (Cargo defaults: opt-level=3, "
            "lto=false, codegen-units=16, debug=false, strip=none, panic=unwind)"}


def size_of(path):
    return os.path.getsize(path) if path and os.path.isfile(path) else None


def dir_size(path):
    return sum(os.path.getsize(os.path.join(d, f)) for d, _, fs in os.walk(path) for f in fs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-only", action="store_true", help="check artifacts without measuring")
    args = parser.parse_args()
    if not TARGETS or set(TARGETS) - set(ALL_TARGETS) or len(TARGETS) != len(set(TARGETS)):
        parser.error(f"TARGETS must be a nonempty unique subset of {','.join(ALL_TARGETS)}")
    if DB["host"] not in ("localhost", "127.0.0.1"):
        parser.error("benchmark resets dedicated databases; DATABASE_URL must point to local PostgreSQL")
    started = datetime.datetime.now(datetime.timezone.utc)
    meta = {}
    blocked = build(meta, TARGETS)
    if args.build_only:
        print(json.dumps({t: blocked.get(t) or "artifact ready" for t in TARGETS}, indent=2))
        return 1 if blocked else 0
    os.makedirs(RESULTS, exist_ok=True)
    host = host_meta()
    slug = re.sub(r"[^a-z0-9]+", "-", host["cpu"].lower()).strip("-") + f"-{host['ncpu']}c"
    stem = f"{started.strftime('%Y-%m-%d')}-{slug}-{started.strftime('%H%M%S%fZ')}"
    out_path = os.path.join(RESULTS, stem + ".json")
    # Reserve a new result; rolling saves may replace only this invocation's JSON.
    with open(out_path, "x"):
        pass
    jh, gh = java_home(), graalvm_home()
    java = os.path.join(jh, "bin", "java") if jh else "java"
    jvm_ergonomics = try_sh([java, "-XX:+PrintCommandLineFlags", "-version"])
    doc = {
        "schema": 1,
        "started": started.isoformat(timespec="seconds"),
        "host": host,
        "tools": {
            "rustc": try_sh(["rustc", "-V"]), "cargo": try_sh(["cargo", "-V"]),
            "rust_profile": release_profile(),
            "java": try_sh([java, "-version"]),
            "jvm_flags": "JVM defaults (ergonomics below); starter adds --enable-native-access=ALL-UNNAMED"
            if "starter" in TARGETS else "none (JVM defaults; ergonomics below)",
            "jvm_ergonomics": jvm_ergonomics,
            "graalvm": try_sh([os.path.join(gh, "bin", "native-image"), "--version"]) if gh else None,
            "oha": try_sh(["oha", "--version"]), "hyperfine": try_sh(["hyperfine", "--version"]),
            "postgres_server": try_sh([PSQL, f"host={DB['host']} port={DB['port']} user={DB['user']} dbname=postgres",
                                       "-tAc", "SHOW server_version"], env=dict(os.environ, PGPASSWORD=DB["password"])),
            "python": platform.python_version(),
        },
        "sources": {
            "repo_commit": try_sh(["git", "-C", ROOT, "rev-parse", "HEAD"]),
            "petclinic_ref_commit": PETCLINIC_REV,
        },
        "config": {"repeats": REPEATS, "startup_runs": STARTUP_RUNS, "startup_url": "/", "duration_s": DURATION,
                   "warmup_s_per_endpoint": WARMUP, "connections": CONNECTIONS, "fixed_rps": FIXED_RPS,
                   "pool_size": POOL_SIZE, "port": PORT, "client": "oha on the same machine, same flags for every target",
                   "quiet_wait_s": QUIET_WAIT, "load_max": LOAD_MAX, "endpoints": ENDPOINTS, "targets": TARGETS},
        "builds": meta.get("builds"),
        "notes": NOTES + ([
            "The starter uses the same OpenJDK as jvm/vt and adds only the starter dependency and "
            "--enable-native-access=ALL-UNNAMED. Its executable jar contains the Hyper cdylib."
        ] if "starter" in TARGETS else []),
        "targets": {},
        "runs": [],
    }
    for t in TARGETS:
        info = {"blocked": blocked.get(t)}
        spec = target_spec(t)
        if spec:
            info["command"] = redact(spec[0])
            info["database"] = spec[2]
        if t == "dropin":
            info["artifact"] = {"kind": "Rust Maven drop-in executable (resources embedded)",
                                "bytes": size_of(DROPIN_BIN), "repo_commit": DROPIN_COMMIT or None,
                                "sha256": hashlib.sha256(open(DROPIN_BIN, "rb").read()).hexdigest()
                                if DROPIN_BIN and os.path.isfile(DROPIN_BIN) else None}
        elif t in ("jvm", "vt"):
            info["artifact"] = {"kind": "Spring Boot executable jar", "bytes": size_of(java_jar())}
        elif t == "starter":
            info["artifact"] = {"kind": "Spring Boot executable jar including Hyper cdylib",
                                "bytes": size_of(java_jar(STARTER_DIR))}
        elif t == "native":
            info["artifact"] = {"kind": "GraalVM native executable", "bytes": size_of(native_bin())}
        else:
            info["artifact"] = {"kind": "Rust release executable (templates embedded)", "bytes": size_of(RUST_BIN),
                                "static_dir_bytes": dir_size(os.path.join(RUST_APP_DIR, "static")),
                                "note": "static/ (CSS, images, webjars) is served from disk; the jar and native "
                                        "image embed theirs"}
        doc["targets"][t] = info

    def save():
        tmp = out_path + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(doc, f, indent=1)
            f.write("\n")
        os.replace(tmp, out_path)

    save()
    runnable = [t for t in TARGETS if not blocked.get(t)]
    for t, why in blocked.items():
        log(f"{t}: {why[:300]}")
    for rep in range(1, REPEATS + 1):
        k = (rep - 1) % max(1, len(runnable))
        order = runnable[k:] + runnable[:k]
        run = {"repeat": rep, "order": order, "results": {}}
        doc["runs"].append(run)
        for t in order:
            spec = target_spec(t)
            log(f"repeat {rep}/{REPEATS}: {t}")
            result = run["results"][t] = {}
            try:
                if not spec:
                    raise RuntimeError("artifact became unavailable after build")
                run_target(t, *spec, result)
            except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as e:
                # A hyperfine command can include DB credentials; keep command arguments out of evidence.
                result["error"] = (f"{type(e).__name__} (exit {e.returncode})" if isinstance(e, subprocess.CalledProcessError)
                                   else f"{type(e).__name__} (limit {e.timeout}s)")
            except (RuntimeError, OSError, ValueError) as e:
                result["error"] = f"{type(e).__name__}: {e}"
            if "error" in result:
                log(f"{t}: ERROR {result['error']}")
            save()
    doc["finished"] = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    doc["quiet_after"] = {"foreign": foreign_processes()}
    save()
    log(f"wrote {out_path}")
    subprocess.run([sys.executable, os.path.join(BENCH, "report.py"), out_path], check=True)
    return 1 if blocked or any("error" in x for r in doc["runs"] for x in r["results"].values()) else 0


if __name__ == "__main__":
    raise SystemExit(main())
