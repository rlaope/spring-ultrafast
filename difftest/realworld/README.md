# RealWorld drop-in differential

```sh
difftest/realworld/run.sh --jvm-only   # two independent JVMs, no CLI needed
difftest/realworld/run.sh --dropin     # JVM vs native; also the default
```

The runner needs a JDK that can build Java 25, Python 3, curl, Git, Node.js,
`npm` and `npx`. The source is a fresh archive of
`raeperd/realworld-springboot-java@c3db51391d5365ad2795dff4a38f9ab3da1775df`
from `REALWORLD_REF` (default `../spring-ultrafast-ref/realworld`, relative to
the Ultrafast checkout). It never writes to the checkout of that app. Before
building, `--dropin` prints a recursive `git diff --no-index`: the only change
is the plugin id in `build.gradle`, including no change to the version or
`settings.gradle`. Gradle resolves the native plugin from `--include-build`;
`ULTRAFAST=/absolute/path/to/ultrafast` can select a checkout-built CLI.

Each run has its own `target/difftest/realworld.*` directory (printed at
startup) with source copies, build/server logs, the original Newman reports,
and the comparison. `metrics.txt` records the artifact size in bytes, the
elapsed monotonic time to the first successful `/tags` probe (milliseconds),
and process RSS just after that probe (KiB). The 200 ms poll interval limits
startup precision; a single run is not a benchmark. The process on each side
owns fresh in-memory H2 state;
the peer uses the same loopback port after the JVM is stopped. Override the
chosen port with `REALWORLD_PORT` if needed. The upstream
`doc/run-api-tests.sh` calls `npx newman` with its entire collection and original
500 ms delay. The comparison checks every named execution, its request, HTTP
response and Newman assertions; failed assertions, missing responses or a
truncated collection fail the run. The pinned collection contains 31 requests.

The extra trace uses real registration and login responses for subsequent JWT
authentication and replays actual session cookies and comment IDs. It covers
authentication, request validation, CORS, missing resources, page boundaries,
article ownership, following, favorites, and comments. Some invalid inputs and
anonymous comment reads on the pinned JVM return empty 403 responses because
security denies error redispatch; the trace compares those actual responses.

The comparator keeps body bytes (including JSON member order, whitespace and
array order), status, and application header values. It normalizes only:

- Valid JWTs at `user.token` and on matching request authorization fields:
  keep the header and decoded stable claims, mask the numeric expiry and
  signature after checking signature format; use the real token on the wire.
- Valid ISO-8601 response timestamps at article/comment DTO fields and in the
  stock error envelope: keep the timezone offset and presence of fractional
  seconds. The extra trace checks article creation/update ordering on each side.
- The HTTP `Date` value and the opaque `JSESSIONID` cookie value; keep header
  presence, cookie attributes and repeated header values. Ignore only HTTP
  transport/framing headers (`Connection`, `Keep-Alive`, `Transfer-Encoding`,
  `Content-Length`), not application/cache/CORS headers.

An unsupported native build is a failure, not a parity result. The build
log retains CLI diagnostic locations and issue links. Once native packaging
succeeds, compare it with the same unmodified JVM and HTTP traces.

`python3 difftest/realworld/mvc_fixture.py` separately compares the mounted
Boot converter, validation, singleton factory, and Pageable seams on a small
Boot 4.1 fixture. It uses the pinned wrapper and a checkout-built CLI. The
fixture is not a substitute for the unchanged RealWorld application.
