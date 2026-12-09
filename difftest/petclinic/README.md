# PetClinic differential test

`difftest/petclinic/run.sh` checks that `apps/petclinic` (spring-ultrafast) answers like the
Spring PetClinic reference (Spring Boot 4.2, Java) on PostgreSQL. It is **local only**: it
needs a JDK, a local PostgreSQL and (the first time) Maven Central. CI does not run it; CI
runs `cargo test -p petclinic`.

## Native Maven swap (PostgreSQL)

```sh
difftest/petclinic/run.sh --dropin
```

This is separate from the hand-port test. It pins PetClinic at
`1a87d2987d2cb7bd4247859db286b068cad1c40c`, takes two copies of the same git archive,
and changes only the active Maven plugin coordinates in the native copy. The runner prints the
`git diff --no-index` for the POM, verifies the Java/resource trees, installs the checkout plugin,
and runs Maven `package` for both copies. The native side never executes the JVM app or the hand
port. `ULTRAFAST` can name a prebuilt checkout CLI. The same PostgreSQL cases and normalization
are used unchanged; `SKIP_BUILD` does not bypass the Maven swap.

The `Drop-in Maven` workflow runs this gate on Linux when dispatched. Until its compiler coverage
is complete, unsupported calls fail Maven with their original located `UF0001` diagnostics and
no HTTP parity is claimed. Once both processes start, the run prints packaged bytes, time to the
first successful `/vets` request and the target process's RSS. Logs and the measurement receipt
are under `target/difftest/dropin/`.

## Default profile (H2)

```sh
difftest/petclinic/run.sh --profile default
```

This runs four read-only cases from `cases-default/01-h2.yaml`: `GET /vets`, `/vets.html`,
`/owners?lastName=` and `/owners/1`. The status, relevant headers and response bodies are
compared with the regular runner and proxy normalization; no response body is excluded.
The unchanged Java PetClinic uses its `default` profile and real H2. The hand-ported Rust app
excludes its manual JDBC beans and starts with Boot JDBC auto-configuration and no datasource
URL. Boot compiles the pinned upstream H2 `schema.sql` and `data.sql` and loads them on its
embedded SQLite connection. This profile neither needs nor resets PostgreSQL.

This subset validates the hand port's database wiring, not the Java plugin-swap build.

## What the PostgreSQL run does

1. Copies the Java reference checkout (`PETCLINIC_REF`, default
   `../spring-ultrafast-ref/spring-petclinic`) to `target/difftest/petclinic-java` and builds
   it there. The reference checkout is never modified.
2. Drops and re-creates two databases, `uf_petclinic_java` and `uf_petclinic_rust`. Both apps
   create the schema and load the data from the same `db/postgres/schema.sql` and `data.sql`
   at startup (`spring.sql.init.mode=always` in the Java `postgres` profile).
3. Starts the Java app with
   `./mvnw spring-boot:run -Dspring-boot.run.profiles=postgres` (devtools' development
   defaults switched off, see below) and the Rust app, each behind
   `normalize_proxy.py`.
4. Runs every case in `cases/*.yaml` through `difftest/runner`. Files run in name order and
   cases in file order, so the POST sequences (create owner, add pet, book visit) hit both
   fresh databases in the same order and get the same generated ids.
5. Stops everything (each service runs in its own process group).

Exit code 0 means every case was identical.

## Normalization

`difftest/runner` already ignores `Date`, `Server`, `Transfer-Encoding`, trace headers and
`Content-Length` when either side is chunked, compares JSON structurally and HTML with
whitespace normalized. `normalize_proxy.py` adds what is specific to the PetClinic and differs
on every run:

- the `JSESSIONID` session id (32 random hex digits on both sides) in `Set-Cookie`, in
  `Location` and in URL-rewritten links (`;jsessionid=...`) becomes `<SESSION>`; a request
  cookie `JSESSIONID=<SESSION>` is mapped back to the id the app issued last, so a case can
  follow a redirect and see its flash message;
- the `timestamp` of Spring Boot's JSON error body becomes `<TIMESTAMP>`;
- responses are re-sent chunked, so the runner compares bodies, not lengths that differ only
  by insignificant whitespace.

Cases may also list `ignore_headers` / `ignore_body` (runner options). They are used for:

- `Last-Modified` on static files (the file time of each copy);
- `GET /owners/1/pets/2/edit` (a pet of another owner): Java fails while Thymeleaf is already
  writing the page and sends a 500 with an empty body; the Rust app sends the 500 with Spring
  Boot's error body. Only the status is compared.

### devtools

`spring-boot:run` puts `spring-boot-devtools` on the classpath, and devtools turns on
development defaults: stack traces and exception messages in error responses
(`server.error.include-stacktrace`, `include-message`), Thymeleaf cache off, restarts. The run
passes `--spring.devtools.add-properties=false --spring.devtools.restart.enabled=false`, so the
Java app behaves like the packaged jar (production defaults), which is what the Rust app
implements.

## Running it

```sh
difftest/petclinic/run.sh                 # build, start, compare, stop
SKIP_BUILD=1 difftest/petclinic/run.sh    # reuse the builds
```

Logs: `target/difftest/petclinic-java.log`, `target/difftest/petclinic-rust.log`.
Environment: `DATABASE_URL` (admin connection, default the ultrafast-jdbc default URL),
`JAVA_HOME`, `JAVA_PORT`/`RUST_PORT` (18090/18091), `JAVA_PROXY_PORT`/`RUST_PROXY_PORT`
(18092/18093), `PETCLINIC_REF`.
