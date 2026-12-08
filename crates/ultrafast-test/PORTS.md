# Spring Test and Spring Core Test ports

Framework reference: Spring Framework `v7.0.11`. Ledger entries identify upstream methods and runnable Rust integration tests, not a claim of module-wide compatibility. Missing ledger entries are unported, not passing or automatically inapplicable. The `not-applicable` rows are narrowly scoped to the named JVM-only tests.

## Exact adjustments in the counted Spring Test ports

| Upstream methods | What the Rust test does and does not assert |
| --- | --- |
| `JsonPathResultMatchersTests` (all counted entries) | The fixture uses standard JSON double quotes in place of Jayway's permissive single quotes. Hamcrest matchers are explicit Rust predicates. Failure tests check Rust diagnostic text, not the Java `AssertionError` format or class. Java target-type and number coercion tests are not counted. The short-prefix test uses four ASCII bytes (`test`), without the Servlet writer/ISO-8859-1 round-trip. |
| `ContentResultMatchersTests#string`, `#stringMatcher`, `#stringMatcherNoMatch` | Compares UTF-8 directly instead of passing through Java strings, the Servlet output stream and Hamcrest. The upstream `stringNoMatch` method actually asserts Java charset lookup behavior and is not counted. |
| `ContentResultMatchersTests#jsonLenientMatch`, `#jsonUtf8Match` | Use an explicit `Lenient` enum; the implicit Java default overload is not exercised. No deprecated boolean-flag variants are counted. JSON number types compare using `serde_json::Value`, not Java JSONAssert coercion. |
| `StatusResultMatchersTests#httpStatusCodeResultMatchers` | Iterates Rust's `HttpStatus::VALUES` and checks exact status acceptance and neighbor rejection. Does not reflect over a separate named matcher per Java enum constant, or claim constants missing from the Rust enum. |
| `StatusResultMatchersTests#statusRanges` | Checks all Rust status constants with the matching numeric series, and rejects a different series. There are no five distinct Java method names. |
| `MockMvcResultMatchersTests` (counted redirect methods) | Checks `Location` on 301/302/303/307/308, not fields on a Java mock response. `redirectNonMatchingBecauseNotRedirect` uses an ordinary 200 with the same `Location` instead of a servlet forward. Failure diagnostics are Rust-native. No forward, URL-template or Ant-pattern cases are counted. |
| `MockHttpServletRequestBuilderTests#uri` | Asserts authority through `Host`, raw path, query and decoded parameter. The Servlet scheme/server-name/port/absolute-URL getters are not ported separately. |
| `MockHttpServletRequestBuilderTests#emptyPath`, `#arbitraryMethod` | Uses the Rust routing path rather than Servlet `contextPath`/`servletPath`/`pathInfo`; the latter two are not represented. The custom mixed-case method uses the already-expanded `/foo/42`. |
| `MockHttpServletRequestBuilderTests#formField`, `#formFieldMap`, `#formFieldsAreEncoded` | Checks the UTF-8 Content-Type, wire bytes and decoded ordered name/value pairs. `Request` keeps form data in the body, not in the Servlet parameter map; the Rust handler's form extractor consumes it. |
| `MockHttpServletRequestBuilderTests#formFieldWithContent`, `#formFieldWithIncompatibleMediaType`, `#requestUriWithoutScheme` | Asserts the corresponding Rust error variant and input where applicable, not the Java exception class or exact message. |
| `MockHttpServletRequestBuilderTests#body` | Asserts raw bytes and their length via `Request::body`, not a Java input stream or separate content-length getter. |
| `LruContextCacheTests.PutWithLoadFunctionUnitTests` (all counted entries) | Verifies capacity/reuse/recency via context identity and evictions, not private cache entry order, separate size/statistics getters, Mockito or Java merged context configuration. `ensureEvictedContextsAreClosed` uses real destruction callbacks and verifies each one fires once. |

The other counted content/request/header assertions use the equivalent public Rust data and matchers. In particular, repeated query parameters preserve order and raw query text, and HTTP dates are compared at second precision.

## Exact adjustments in the counted Spring Core Test ports

- `ResourceFileTests#ofPathAndWritableContentCreatesResource`: callback writes to Rust `fmt::Write`, not Java `Appendable`.
- `ResourceFilesTests#getWhenMissingFileReturnsNull`: `None` replaces Java null. `getSingleWhenHasNoFilesThrowsException` and `getSingleWhenHasMultipleFilesThrowsException` assert distinct typed Rust errors rather than Java `IllegalStateException`.
- `ResourceFilesTests#equalsAndHashCode`: compares scope-equivalent resource maps and their Rust hashes, including a reverse-insertion-order check. Does not compare Java hash values. `andResourceFilesAddsResourceFiles` passes `ResourceFiles` to Rust's generic `IntoIterator` merge, not a separate overloaded method.
- No Rust equivalent is claimed for `javac` fixtures, classloader helpers, Java runtime hints or `TestCompiler`.

## API boundaries

- `MockMvc` goes through the production `Dispatcher` in-process. It exposes the HTTP response, not private `ModelAndView`, `BindingResult`, servlet dispatch/session internals, Spring's async-dispatch results, or `FlashMap`. Tests can set raw headers/cookies. JSONPath supports only `$`, `.property`, zero-based `[n]`, and JSON-quoted bracket keys. It rejects malformed or unsupported paths, including filters, wildcards and recursive descent. Text assertions decode UTF-8; byte assertions are available for other encodings.
- `BeanOverrides` registers user-supplied doubles by name before refresh. Replacement is singleton-only and must retain the existing type views. Use a fresh context for stateful per-test overrides; there is no auto-discovery, spying or Java Mockito integration. Cache keys are explicit and must identify the full configuration. In-flight cache loads are serialized, failures retried, and invalidation/eviction closes contexts. Await `clear` at suite teardown. Context hierarchies and Spring's cache pause/failure-threshold settings are not modeled.
- `run_sql` uses one PostgreSQL transaction with server-side SQL parsing and explicit setup/teardown calls. It does not auto-discover resources, run before/after methods automatically, join the application's transaction, or accept fixture-owned transaction control. Use an isolated pool/schema. Tests require local PostgreSQL or `DATABASE_URL`.
- `TestRestTemplate` runs the production network stack on TCP loopback with an OS-assigned port; it does not follow redirects, store cookies, use proxies, or convert HTTP errors into transport failures. Use a fresh test builder and `close().await` to observe teardown.

The [PetClinic controller port notes](../../apps/petclinic/tests/PORTS.md) identify HTTP assertions used in place of controller internals.
