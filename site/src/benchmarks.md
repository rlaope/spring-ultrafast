---
title: Benchmarks
description: Committed PetClinic benchmark results with their measurement conditions and caveats.
---

# Benchmarks {#benchmarks}

This page shows only numbers committed in [`bench/results/`](https://github.com/rlaope/spring-ultrafast/tree/main/bench/results). The tables are computed when the site is built from the same raw JSON that `bench/report.py` uses for the committed summaries. If this page and a summary ever disagree, the summary wins.

::: danger Read before quoting a number
- **The Rust target is a hand-written port.** Every "spring-ultrafast" number below measures [`apps/petclinic`](https://github.com/rlaope/spring-ultrafast/tree/main/apps/petclinic), PetClinic ported to Rust by hand, not a binary produced by the build plugin. The <Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms startup and <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB idle memory are measurements of that port.
- **The starter run was measured once on a busy host.** It has a single repeat and every measurement phase started on a host that was not quiet.
- **Throughput and latency are not reliable in either run.** Use them as "measured once on a noisy machine", not as a performance claim.
:::

## What is compared {#targets}

The same application, [Spring PetClinic](https://github.com/spring-projects/spring-petclinic) at commit `1a87d2987d`, on these targets:

| Target | What runs |
|---|---|
| Spring Boot JVM | The unmodified Java PetClinic (Spring Boot 4.2), `java -jar`, JVM defaults |
| JVM + virtual threads | The same jar with `--spring.threads.virtual.enabled=true` |
| GraalVM native | The same sources built with `./mvnw -Pnative native:compile` |
| spring-ultrafast (hand port) | `apps/petclinic`, `cargo build --release` |
| JVM + Ultrafast starter | The unmodified PetClinic plus the starter dependency and `--enable-native-access=ALL-UNNAMED` (second run only) |

The hand port answers the same requests the same way: `difftest/petclinic/run.sh` compares <Fact k="difftest.petclinic" /> requests between the Java and the Rust application and reports no differences. It runs locally, not in CI.

## Run 1: four targets, three repeats {#hand-port-run}

Started <Fact k="bench.hand.started" />. Values are medians of <Fact k="bench.hand.repeats" /> repeats; ⚠ marks a spread above 5 % between repeats and gives the spread.

<BenchTable run="hand" />

Conditions:

- Host: <Fact k="bench.hand.host" />. Server, database and load generator on the same machine.
- Rust: <Fact k="bench.hand.rustc" />, release profile with Cargo defaults. JVM targets: OpenJDK <Fact k="bench.hand.java" />, no JVM flags. The native image is built with GraalVM CE for JDK 25, so the JVM and native targets use different JDKs.
- PostgreSQL 17 on the same machine, connection pool size <Fact k="bench.hand.poolSize" /> on every target. Fresh database before each target.
- Startup: process start to first HTTP 200 on `/`, `hyperfine` median of <Fact k="bench.hand.startupRuns" /> runs per repeat. The probe's own overhead (a process spawn, 2 ms polling) is the same for every target.
- Load: `oha` with <Fact k="bench.hand.connections" /> connections, <Fact k="bench.hand.durationS" /> s per run, after a <Fact k="bench.hand.warmupS" /> s warm-up per endpoint that lets the JIT compile hot paths.
- Commits: spring-ultrafast <Fact k="bench.hand.commit" />, PetClinic <Fact k="bench.hand.petclinicCommit" />.
- Host noise: <Fact k="bench.hand.noisy" /> of <Fact k="bench.hand.phases" /> measurement phases started after the quiet-host wait timed out.

The startup and memory figures differ between targets by an order of magnitude or more, so the comparison holds despite the spread; the exact digits do not. The Rust executable embeds its templates and serves `static/` from disk; the jar and the native image embed their static files.

<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-startup.svg" alt="Startup to first HTTP 200, median of 3 repeats">
<img class="uf-chart" src="https://raw.githubusercontent.com/rlaope/spring-ultrafast/main/bench/results/2026-12-08-apple-m4-pro-14c-rss-idle.svg" alt="RSS idle after startup, median of 3 repeats">

## Run 2: with the JVM starter {#starter-run}

Started <Fact k="bench.starter.started" />. **One repeat**: no spread can be estimated, and <Fact k="bench.starter.noisy" /> of <Fact k="bench.starter.phases" /> measurement phases started on a host that was not quiet (other builds were compiling). Load runs lasted <Fact k="bench.starter.durationS" /> s after a <Fact k="bench.starter.warmupS" /> s warm-up, and startup used <Fact k="bench.starter.startupRuns" /> runs. Commit <Fact k="bench.starter.commit" />.

<BenchTable run="starter" throughput />

What this run shows, and does not show:

- With the starter, the application still starts and holds memory like a JVM application; in this run its startup and RSS were in the same range as the plain JVM targets.
- The throughput row for `GET /vets` is not like-for-like in either run: Java PetClinic caches it with `@Cacheable("vets")`, while the hand port queries PostgreSQL on every request.
- Treat the throughput rows as a single noisy sample. Re-run `SKIP_BUILD=1 bench/run.sh` on an idle host before drawing conclusions.

## Throughput and latency {#throughput}

Both summaries also record max-rate requests per second and p50/p99 latency at max rate and at a fixed 1000 req/s, for `GET /vets` (JSON), `GET /owners?lastName=` (HTML from the database) and `GET /` (HTML, no database). These values are not reliable:

- another build session was compiling during both runs;
- in the three-repeat run, most throughput and latency values vary by more than 5 % across repeats, and some by more than 1000 %;
- the load generator shares the CPU with the server at max rate.

They are in the committed summaries ([run 1](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-08-apple-m4-pro-14c.md), [run 2](https://github.com/rlaope/spring-ultrafast/blob/main/bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md)) with per-repeat values and the noise log. For why steady-state throughput differs less than startup and memory, see [How it works](./how-it-works.md#performance).

## Reproduce {#reproduce}

```sh
bench/run.sh                 # builds everything, 3 repeats, about 2 h with quiet waits
SKIP_BUILD=1 bench/run.sh    # reuse target/bench and target/release builds
python3 bench/report.py bench/results/<stem>.json   # regenerate the summary and charts
```

Requirements: a JDK, Maven Central access, GraalVM CE for the native target, a local PostgreSQL, `hyperfine` and `oha`. The harness uses no Docker, and CI does not run it. Method details: [`docs/benchmarks.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/benchmarks.md) and [`bench/README.md`](https://github.com/rlaope/spring-ultrafast/blob/main/bench/README.md).

<p class="uf-source">Sources: <code>bench/results/2026-12-08-apple-m4-pro-14c.{json,md}</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.{json,md}</code>, <code>docs/benchmarks.md</code>.</p>
