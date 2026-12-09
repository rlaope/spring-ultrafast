# Spring Boot app corpus

`apps.toml` pins 30 runnable upstream projects by full Git commit, including the
PetClinic and RealWorld drop-in targets, a PetClinic REST variant, and complete
Spring guide applications. The set includes Maven and Gradle, Java 17 and 25,
Boot 3.x and 4.x, and examples using MVC, WebFlux, Data JPA/REST, security,
Thymeleaf, Actuator, messaging, caching, and generated SOAP code. Each entry
points to the license text in its pinned tree. This repository does not vendor
any of the application code.

```sh
export JAVA_HOME=/path/to/a/jdk-with-java-25-support
cargo xtask corpus
cargo xtask corpus --app realworld
```

The runner executes upstream build logic. Run it only against reviewed pins,
without deployment credentials, in an isolated development or CI environment.
It needs Git, network access to GitHub and upstream artifact repositories, the
projects' wrapper prerequisites, and `curl` for HTTP smoke. Make a JDK 17
available to Gradle toolchains for the older guide apps. On the baseline macOS
host, OpenJDK 26 ran the front end and `GRADLE_OPTS=-Dorg.gradle.java.home=/opt/homebrew/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home`
selected the installed Java 17 for Gradle daemons.

Each run fetches only the pinned commit into a temporary directory beneath
`target/corpus/`, verifies its HEAD, analyzes the unchanged checkout, and
removes the checkout. `ULTRAFAST_CORPUS_WORK_DIR` can put the checkouts on a
scratch volume; `ULTRAFAST_CORPUS_JOBS` sets parallelism (default 2, range 1–8).
Maven and Gradle may retain downloaded dependencies in their normal caches.
The full command replaces `dashboard.md` and `dashboard.json`. `--app` updates
one row and retains results for other unchanged manifest entries; run the whole
corpus for a comparable snapshot after upgrading the front end or translator.
A successful command writes the report; it does **not** mean the applications
passed. The per-app status and error details are in the JSON.

- If an `ultrafast` executable advertises `build --check-only` (local debug or
  release target, or `PATH`), the runner uses it. Set `ULTRAFAST_CORPUS_CLI` to
  select a specific executable. Observed `UF0001` symbol occurrences are
  aggregated; a fail-fast report may omit later unsupported APIs. A failed
  native check is not retried as Java attribution.
- Without that CLI, the runner resolves `src/main/java` against each pinned
  Maven or Gradle compile classpath using `ultrafast-javac`. Reference counts
  are sites, not distinct symbols. This fallback does not run annotation
  processors or source generation and does not measure native coverage. A
  null histogram means unsupported translation APIs were not measured.
- For a passing native check with configured smoke URLs, the runner requests an
  executable via `ultrafast build --java . --out <file>`, builds the upstream
  Java JAR and compares sequential GETs against both on the same loopback
  origin. It compares status (2xx/3xx required), content type, redirect target
  and raw response bytes without following redirects. `default` keeps upstream
  profile configuration; other profile values are passed to both processes.
  Empty URL lists identify non-HTTP examples. Some apps need external services
  or stable response fixtures. No HTTP smoke result replaces the full PetClinic
  or RealWorld differential suites.

The dashboard is generated output. Change the pins or runner, then regenerate
both artifacts with `cargo xtask corpus`; do not edit individual results by hand.
