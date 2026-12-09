# bench/ — PetClinic benchmark harness

Compares the same application, Spring PetClinic, across five targets:

| target | what runs |
|---|---|
| `jvm` | Spring Boot executable jar (`./mvnw package`), `java -jar`, JVM defaults, no devtools (the repackaged jar excludes it) |
| `vt` | the same jar plus `--spring.threads.virtual.enabled=true` |
| `native` | Spring Boot GraalVM native image (`./mvnw -Pnative native:compile`, GraalVM CE for JDK 25) |
| `ultrafast` | `apps/petclinic` built with `cargo build --release` |
| `starter` | The packaged PetClinic JVM jar with the [Ultrafast starter](../jvm/starter/README.md) dependency; Rust Hyper handles HTTP, and Spring MVC remains on the JVM |

The Java sources are the unmodified reference checkout (`PETCLINIC_REF`, default
`../spring-ultrafast-ref/spring-petclinic`), copied to `target/bench/petclinic-java` and
`target/bench/petclinic-native` before building, so the reference checkout is never touched.
The starter build uses `target/bench/petclinic-starter`, with only the dependency added to `pom.xml`.

Local only: it needs a JDK, Maven Central access, GraalVM CE (for `native`), a local PostgreSQL,
`hyperfine` and `oha`. CI does not run it. It never calls Docker.

## Run

```sh
bench/run.sh                    # build everything, 3 repeats, write bench/results/
SKIP_BUILD=1 bench/run.sh       # reuse the builds under target/bench and target/release
TARGETS=jvm,ultrafast REPEATS=1 DURATION=5 WARMUP=5 bench/run.sh   # a quick look
```

Knobs (env): `REPEATS` (3), `STARTUP_RUNS` (10), `DURATION` seconds per load run (15), `WARMUP`
seconds per endpoint (30), `CONNECTIONS` (64), `FIXED_RPS` (1000), `POOL_SIZE` (10),
`BENCH_PORT` (18180), `QUIET_WAIT` (300), `LOAD_MAX` (cores / 2), `NATIVE_BUILD_LIMIT` (2700 s),
`PETCLINIC_REF`, `GRAALVM_HOME`, `JAVA_HOME`, `DATABASE_URL`.

## Method

For each of `REPEATS` repeats, the selected targets run one after another; the order rotates each
repeat so no target always runs first. For each target:

1. **Quiet check.** Wait (up to `QUIET_WAIT` s) until no other `java`/`petclinic`/`oha` process
   runs and the 1-minute load average is below `LOAD_MAX`. The state (load average, foreign
   processes, `rustc` count) is recorded in the JSON either way, and the summary lists every
   measurement that started on a noisy host.
2. **Fresh database.** `DROP DATABASE … WITH (FORCE)` / `CREATE DATABASE`; the app's own
   `spring.sql.init` (Java) or `SqlInitializer` (Rust) loads the same `schema.sql` / `data.sql`.
   JVM, VT and native use `uf_bench_java`, the Rust target `uf_bench_rust`, and the starter
   `uf_bench_starter` on the same PostgreSQL server.
   The connection pool is `POOL_SIZE` on every target (`spring.datasource.hikari.maximum-pool-size`,
   which the Rust data source reads too).
3. **Startup.** `hyperfine -N --warmup 1 --runs STARTUP_RUNS` of `bench-startup-probe`
   (`bench/rust/startup-probe`, std only): it spawns the server, polls `GET /` every 2 ms with a
   raw HTTP/1.1 request until it gets a 200, then kills the server. The time is process start
   to first HTTP 200, plus a small probe overhead that is the same for every target.
4. **Idle RSS.** Start the server once more, wait for a 200, sleep 2 s, `ps -o rss`.
5. **Warm-up.** `WARMUP` s of max-rate `oha` load on every endpoint; results are discarded. This
   lets the JIT compile the hot paths for `jvm`/`vt`/`starter`. It runs for every target so the procedure is
   identical.
6. **Load.** Per endpoint, two `oha` runs of `DURATION` s with `CONNECTIONS` connections:
   fixed rate (`-q FIXED_RPS --latency-correction`, so latency includes queueing and avoids
   coordinated omission) and max rate. Recorded: req/s, p50/p90/p99/p99.9, max, status codes,
   errors.
7. **RSS after load**, then stop the server (its whole process group).

Endpoints: `GET /vets` (JSON, database), `GET /owners?lastName=` (HTML, database, first page of
the paged owner list), `GET /` (HTML welcome page, no database).

Artifact size: the jar, the native executable, and the Rust release executable (the Rust app's
templates are compiled in; its `static/` directory is served from disk and reported separately).
The starter artifact is an executable jar that includes the native HTTP library.

The JSON records the host (`sysctl` CPU, cores, memory), OS, `rustc`, Cargo release profile,
`java -version`, JVM flags (none beyond the defaults) and their ergonomics, `native-image
--version`, `oha`, `hyperfine`, PostgreSQL version, commits of both apps, every setting above,
the redacted command line of every target, and every individual measurement.

## Output

`bench/results/<date>-<cpu>-<cores>c.json` holds every raw number. Starter-inclusive runs append
`-with-starter-<HHMMSS>` to keep earlier baseline results intact. `bench/report.py <json>`
(Python stdlib) generates from it, next to the JSON:

- `<stem>.md`: setup, caveats, median of the repeats per metric and target, per-repeat values,
  spread = (max − min) / median across repeats, flagged with ⚠ when above 5 %, and every non-200
  response or noisy-host measurement;
- `<stem>-*.svg`: bar charts of the medians.

No number in `bench/results/` is edited by hand; rerun `report.py` to regenerate the summary.

## Fairness notes

- The Java PetClinic caches `GET /vets` (`@Cacheable("vets")`); the Rust port has no cache yet, so
  that endpoint compares a cache hit with a database round trip. `GET /owners?lastName=` queries the
  database on every target.
- Client and server share one machine. Fixed-rate runs give every target the same client load;
  max-rate runs let the client compete with the server for CPU.
- The `native` target uses GraalVM CE's JDK (25), the `jvm`/`vt`/`starter` targets the Homebrew OpenJDK; both
  versions are in the JSON.
