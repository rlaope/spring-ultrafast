# PetClinic soak and benchmark

The benchmark compares one application across six targets:

| Target | What runs |
|---|---|
| `jvm` | Spring Boot executable jar, `java -jar`, JVM defaults, no devtools |
| `vt` | The same jar with `--spring.threads.virtual.enabled=true` |
| `native` | Spring Boot GraalVM native image (`./mvnw -Pnative native:compile`) |
| `ultrafast` | The hand port (`apps/petclinic`, `cargo build --release`) |
| `dropin` | The unchanged Java app built by swapping only the Spring Boot Maven plug-in |
| `starter` | The JVM jar with only the [Ultrafast starter](../jvm/starter/README.md) dependency added; Hyper serves HTTP and Spring MVC runs on the JVM |

The Java builds use an archive of PetClinic commit `1a87d2987d2cb7bd4247859db286b068cad1c40c`
from `PETCLINIC_REF` (default `../spring-ultrafast-ref/spring-petclinic`). The reference checkout
is not changed. `DROPIN_BIN` must be built from this same app revision; do not substitute the hand
port or a binary left in the shared generated target directory.

## 24-hour soak

Build the unchanged drop-in once with the [Maven differential harness](../difftest/petclinic/README.md)
(`difftest/petclinic/run.sh --dropin`), then copy `target/difftest/dropin/petclinic-native/target/spring-petclinic`
to a stable path outside `target/`. Retain the binary and its build SHA for reuse in the benchmark.
Create a fresh, dedicated `uf_soak_*` database in local PostgreSQL. The runner does not create,
reset or drop the database. Set `DATABASE_URL` to its PostgreSQL URL on `127.0.0.1`, then run:

```sh
bench/soak.sh "$DROPIN_BIN" /path/to/new-soak-directory --repo-commit "$DROPIN_COMMIT"
```

Keep the host awake. The runner binds to loopback, waits for all three routes to return HTTP 200,
then offers 300 HTTP requests/s aggregate (32 connections) to the equally weighted URL list `/`,
`/vets`, `/owners?lastName=`. One-minute `oha` windows bound client memory; each window records
actual response counts and drains in-flight requests. Process memory is sampled once per minute
from the same server PID: on macOS the physical footprint from `proc_pid_rusage` (the number
Activity Monitor shows), on Linux `VmRSS`. macOS `ps` RSS is still recorded but never judged: it
falls when the kernel compresses or swaps pages, so a server that leaked 9 GB once read 0.77 GB. The JSON is checkpointed during the run; the terminal verdict and Markdown
report are written to the new directory. `--minutes 1` is a smoke test and cannot yield a pass.

The 24-hour gate requires all 1,440 memory/traffic slots, at least 99% of scheduled requests observed,
zero non-200/transport errors, and memory growth **strictly below 5%** (last-hour mean versus
second-hour mean, excluding the first hour). Wall-clock jumps greater than two minutes are
flagged and invalidate a pass. Keep the result JSON and its generated report in a new directory
under `bench/results/`, preserving both filenames and all historical reports.

## Run the benchmark after the soak

Local only: JDK, GraalVM CE, Maven Central access, PostgreSQL, `hyperfine` and `oha`. CI does not
run the benchmark. It does not use Docker.

```sh
export DROPIN_BIN=/path/to/stable/spring-petclinic
export DROPIN_COMMIT="$BUILD_SHA"   # the full spring-ultrafast source SHA used for this binary
REPEATS=3 bench/run.sh

# Check every requested artifact without measuring:
bench/run.sh --build-only

# For development only:
TARGETS=jvm,ultrafast REPEATS=1 DURATION=5 WARMUP=5 bench/run.sh
```

A missing or failed target stays in the JSON and report with a reason; it is not silently
removed. `--build-only` checks buildability only. `SKIP_BUILD=1` reuses an existing build under
`BENCH_WORK` (default `target/bench`) and `target/release`; use only artifacts of known provenance.
`BENCH_RESULTS_DIR` changes the result destination (default `bench/results`).

Other environment settings: `STARTUP_RUNS` (10), `DURATION` seconds per load run (15), `WARMUP`
seconds per endpoint (30), `CONNECTIONS` (64), `FIXED_RPS` (1,000), `POOL_SIZE` (10), `BENCH_PORT`
(18180), `QUIET_WAIT` (300), `LOAD_MAX` (cores / 2), `NATIVE_BUILD_LIMIT` (2700 s), `PETCLINIC_REF`,
`GRAALVM_HOME`, `JAVA_HOME`, and `DATABASE_URL` (local PostgreSQL admin connection).

## Benchmark method

Targets run one at a time, in rotating order across repeats:

1. **Quiet check.** Before startup and load, wait at most `QUIET_WAIT` seconds for the 1-minute
   load average to fall below `LOAD_MAX` and for other Java, PetClinic, `oha`, or build processes
   to finish. If the check times out, skip that measurement and record the reason and host state.
2. **Fresh database for each repeat.** The harness drops and recreates only its dedicated
   `uf_bench_java`, `uf_bench_rust`, `uf_bench_dropin` or `uf_bench_starter` databases on the
   same PostgreSQL server. The app loads its schema/data with a connection pool of `POOL_SIZE`.
3. **Startup.** `hyperfine -N --warmup 1 --runs STARTUP_RUNS` uses `bench-startup-probe`
   (`bench/rust/startup-probe`) to spawn the server, poll `GET /` every 2 ms until HTTP 200, then
   stop it. The probe overhead is the same for every target.
4. **Idle RSS.** Start once more, wait for HTTP 200, settle two seconds, then sample with `ps`.
5. **Warm-up.** Send `WARMUP` seconds of max-rate `oha` traffic per route before measurement, on
   all targets, so JVM runtimes can compile hot paths.
6. **Load.** For each of `/vets`, `/owners?lastName=` and `/`, measure `DURATION` seconds at the
   common fixed rate (`--latency-correction`) and at max rate, with `CONNECTIONS` connections.
   Capture throughput, p50/p90/p99/p99.9/max latency, HTTP status counts and client errors.
7. **RSS after load**, then stop the server process group.

The JSON includes host and tool versions, source revisions, artifact sizes, redacted target
commands and raw repeats. The drop-in's provenance includes its build SHA and executable digest.
`bench/report.py` generates the Markdown report and SVG charts from the JSON. Reported numerical
metrics include the median and spread, `(max − min) / median`; spread above **5%** is flagged.
Result filenames include a UTC timestamp with microseconds, so new results do not replace old ones.

## Fairness notes

- Spring's `@Cacheable("vets")` uses an in-memory result for repeated `/vets` requests. The hand
  port still queries PostgreSQL for `/vets`. `/owners?lastName=` queries PostgreSQL on each target.
- The load client shares a machine with the server and competes for CPU during max-rate runs.
- GraalVM CE and the JDK used by the JVM targets can differ; both versions are recorded.
- The hand port reports its on-disk `static/` bytes separately. The packaged Jar, GraalVM binary
  and drop-in executable embed resources.
