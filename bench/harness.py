#!/usr/bin/env python3
"""PetClinic benchmark harness (driven by bench/run.sh). Python 3 stdlib only, no network
except what Maven needs for the Java builds.

Targets
  jvm        Spring Boot packaged jar, `java -jar` (no devtools: the repackaged jar excludes it)
  vt         same jar + --spring.threads.virtual.enabled=true
  native     Spring Boot GraalVM native image (`./mvnw -Pnative native:compile`)
  ultrafast  apps/petclinic, `cargo build --release`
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

import atexit
import datetime
import glob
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

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench")
WORK = os.path.join(ROOT, "target", "bench")
LOGS = os.path.join(WORK, "logs")
REF = os.environ.get("PETCLINIC_REF", os.path.join(ROOT, "..", "spring-ultrafast-ref", "spring-petclinic"))
JAVA_DIR = os.path.join(WORK, "petclinic-java")
NATIVE_DIR = os.path.join(WORK, "petclinic-native")
STARTER_DIR = os.path.join(WORK, "petclinic-starter")
STARTER_BUILDER = os.path.join(ROOT, "jvm", "starter", "build-petclinic.sh")
RUST_APP_DIR = os.path.join(ROOT, "apps", "petclinic")
RUST_BIN = os.path.join(ROOT, "target", "release", "petclinic")
PROBE_BIN = os.path.join(ROOT, "target", "release", "bench-startup-probe")
PSQL = shutil.which("psql") or "/opt/homebrew/opt/postgresql@17/bin/psql"

ALL_TARGETS = ["jvm", "vt", "native", "ultrafast", "starter"]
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
    """java / petclinic / oha processes that this harness did not start."""
    out = try_sh(["pgrep", "-fl", "java|petclinic|oha|native-image"])
    mine = set(LIVE) | {os.getpid()}
    rows = []
    for line in out.splitlines():
        parts = line.split(None, 1)
        if not parts or not parts[0].isdigit() or int(parts[0]) in mine:
            continue
        cmd = parts[1] if len(parts) > 1 else ""
        if "harness.py" in cmd or "pgrep" in cmd:
            continue
        rows.append(line[:200])
    return rows


def compiler_count():
    out = try_sh(["pgrep", "-x", "rustc"])
    return len([x for x in out.splitlines() if x.strip().isdigit()])


def wait_quiet():
    """Waits (up to QUIET_WAIT s) until no foreign java/petclinic/oha process runs and the 1-minute
    load average is below LOAD_MAX; records the state either way (never hidden)."""
    t0 = time.monotonic()
    while True:
        rows = foreign_processes()
        load = os.getloadavg()[0]
        if (not rows and load < LOAD_MAX) or time.monotonic() - t0 >= QUIET_WAIT:
            break
        time.sleep(5)
    return {"quiet": not rows and load < LOAD_MAX, "waited_s": round(time.monotonic() - t0, 1),
            "foreign": rows, "rustc_processes": compiler_count(),
            "loadavg": [round(x, 2) for x in os.getloadavg()]}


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
        cmd = [os.path.join(java_home(), "bin", "java"), "-jar", jar] + spring_args("uf_bench_java")
        if t == "vt":
            cmd.append("--spring.threads.virtual.enabled=true")
        return cmd, JAVA_DIR, "uf_bench_java"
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

def build(meta):
    os.makedirs(WORK, exist_ok=True)
    blocked = {}
    if SKIP_BUILD:
        log("SKIP_BUILD=1: reusing existing builds")
        meta["builds"] = {"skipped": True}
    else:
        t0 = time.monotonic()
        log("cargo build --release -p petclinic -p bench-startup-probe")
        subprocess.run(["cargo", "build", "--release", "-p", "petclinic", "-p", "bench-startup-probe"],
                       cwd=ROOT, check=True)
        rust_s = time.monotonic() - t0
        log(f"copying {REF} -> {JAVA_DIR}; ./mvnw package")
        mvn_flags = ["-B", "-q", "-DskipTests", "-Dcheckstyle.skip=true", "-Dspring-javaformat.skip=true",
                     "-Djacoco.skip=true"]
        for d in (JAVA_DIR, NATIVE_DIR):
            os.makedirs(d, exist_ok=True)
        subprocess.run(["rsync", "-a", "--delete", "--exclude", ".git", "--exclude", "target", REF + "/",
                        JAVA_DIR + "/"], check=True)
        t0 = time.monotonic()
        subprocess.run(["./mvnw", *mvn_flags, "package"], cwd=JAVA_DIR, check=True,
                       env=dict(os.environ, JAVA_HOME=java_home()))
        jar_s = time.monotonic() - t0
        meta["builds"] = {"skipped": False, "rust_release_s": round(rust_s, 1), "jar_s": round(jar_s, 1)}
        if "native" in TARGETS:
            gh = graalvm_home()
            if not gh:
                blocked["native"] = "BLOCKED-BY-HOST: no GraalVM CE found (set GRAALVM_HOME)"
            else:
                subprocess.run(["rsync", "-a", "--delete", "--exclude", ".git", "--exclude", "target",
                                REF + "/", NATIVE_DIR + "/"], check=True)
                log(f"./mvnw -Pnative native:compile (limit {NATIVE_BUILD_LIMIT}s, log {WORK}/native-build.log)")
                t0 = time.monotonic()
                with open(os.path.join(WORK, "native-build.log"), "w") as lf:
                    try:
                        rc = subprocess.run(["./mvnw", "-B", "-DskipTests", "-Dcheckstyle.skip=true",
                                             "-Dspring-javaformat.skip=true", "-Djacoco.skip=true", "-Pnative",
                                             "native:compile"], cwd=NATIVE_DIR, stdout=lf, stderr=subprocess.STDOUT,
                                            env=dict(os.environ, JAVA_HOME=gh,
                                                     PATH=os.path.join(gh, "bin") + ":" + os.environ["PATH"]),
                                            timeout=NATIVE_BUILD_LIMIT).returncode
                    except subprocess.TimeoutExpired:
                        rc = "timeout"
                meta["builds"]["native_s"] = round(time.monotonic() - t0, 1)
                if rc != 0:
                    tail = open(os.path.join(WORK, "native-build.log")).read().splitlines()[-15:]
                    blocked["native"] = f"BLOCKED-BY-HOST: native:compile exit {rc}: " + " | ".join(tail)
        if "starter" in TARGETS:
            log(f"building PetClinic + starter in {STARTER_DIR}")
            t0 = time.monotonic()
            command_env = dict(os.environ)
            if jh := java_home():
                command_env["JAVA_HOME"] = jh
            subprocess.run(["bash", STARTER_BUILDER, REF, STARTER_DIR], check=True, env=command_env)
            meta["builds"]["starter_s"] = round(time.monotonic() - t0, 1)
    for t in TARGETS:
        if t not in blocked and target_spec(t) is None:
            blocked[t] = f"artifact missing for {t} (build failed or SKIP_BUILD without a build)"
    if not os.path.isfile(PROBE_BIN):
        raise SystemExit("bench-startup-probe not built; run without SKIP_BUILD")
    return blocked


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


def run_target(t, cmd, cwd, db):
    res = {"quiet_before_startup": wait_quiet()}
    reset_db(db)
    if not port_free(PORT):
        raise RuntimeError(f"port {PORT} busy")
    log(f"{t}: startup x{STARTUP_RUNS} (hyperfine)")
    res["startup"] = measure_startup(t, cmd, cwd)
    log(f"{t}: startup median {res['startup']['median_ms']:.0f} ms")
    res["quiet_before_load"] = wait_quiet()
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
    os.makedirs(LOGS, exist_ok=True)
    os.makedirs(os.path.join(BENCH, "results"), exist_ok=True)
    started = datetime.datetime.now().astimezone()
    meta = {}
    blocked = build(meta)
    host = host_meta()
    slug = re.sub(r"[^a-z0-9]+", "-", host["cpu"].lower()).strip("-") + f"-{host['ncpu']}c"
    stem = f"{started.strftime('%Y-%m-%d')}-{slug}"
    if "starter" in TARGETS:
        stem += f"-with-starter-{started.strftime('%H%M%S')}"
    out_path = os.path.join(BENCH, "results", stem + ".json")
    jh, gh = java_home(), graalvm_home()
    jvm_ergonomics = try_sh([os.path.join(jh, "bin", "java"), "-XX:+PrintCommandLineFlags", "-version"])
    doc = {
        "schema": 1,
        "started": started.isoformat(timespec="seconds"),
        "host": host,
        "tools": {
            "rustc": try_sh(["rustc", "-V"]), "cargo": try_sh(["cargo", "-V"]),
            "rust_profile": release_profile(),
            "java": try_sh([os.path.join(jh, "bin", "java"), "-version"]),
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
            "petclinic_ref_commit": try_sh(["git", "-C", REF, "rev-parse", "HEAD"]),
        },
        "config": {"repeats": REPEATS, "startup_runs": STARTUP_RUNS, "startup_url": "/", "duration_s": DURATION,
                   "warmup_s_per_endpoint": WARMUP, "connections": CONNECTIONS, "fixed_rps": FIXED_RPS,
                   "pool_size": POOL_SIZE, "port": PORT, "client": "oha on the same machine, same flags for every target",
                   "endpoints": ENDPOINTS, "targets": TARGETS},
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
        if t in ("jvm", "vt"):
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
        with open(out_path, "w") as f:
            json.dump(doc, f, indent=1)
            f.write("\n")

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
            cmd, cwd, db = target_spec(t)
            log(f"repeat {rep}/{REPEATS}: {t}")
            try:
                run["results"][t] = run_target(t, cmd, cwd, db)
            except Exception as e:  # recorded, never hidden
                run["results"][t] = {"error": f"{type(e).__name__}: {e}"}
                log(f"{t}: ERROR {e}")
            save()
    doc["finished"] = datetime.datetime.now().astimezone().isoformat(timespec="seconds")
    doc["quiet_after"] = {"foreign": foreign_processes()}
    save()
    log(f"wrote {out_path}")
    subprocess.run([sys.executable, os.path.join(BENCH, "report.py"), out_path], check=True)


if __name__ == "__main__":
    main()
