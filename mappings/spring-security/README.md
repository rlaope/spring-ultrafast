# Spring Security Java heap adapters

`core.toml` links the actual `SimpleGrantedAuthority` value and `Customizer`
contracts. Authority comparison preserves the exact Java string (no trimming or
normalization). Customizer lambdas and method references execute through the
same-heap SAM slot; user exceptions retain their identities. `withDefaults()`
returns an identity for Spring's empty callback, not for a filter chain.

With the Spring Security 7.2.0 and Spring Core 7.0.11 jars in the Maven cache,
run `python3 crates/ultrafast-security/tests/java/security_host_golden.py` after
building `ultrafast-cli`. The default registry is used, and the JVM and native
executables run the same probe. Pass `--probe PasswordHostProbe` to exercise
`password.toml` (also requires `spring-security-crypto` 7.2.0 and
`commons-logging` 1.3.6). It links `PasswordEncoder` virtual dispatch and the
no-argument `BCryptPasswordEncoder` with Spring's default version and strength.
The probe compares equal observable outcomes, not randomly salted hash bytes.

`authentication.toml` links a translated token's credentials/principal dispatch
and authentication state. Run `--probe AuthenticationHostProbe` to compare
identity and context clearing. The default context is heap-local; the servlet
bridge enters a fresh context for every synchronous request and restores the
outer context even when Java throws.

`servlet-filter.toml` works with [`mappings/jakarta-servlet`](../jakarta-servlet)
for ordinary `REQUEST` dispatch. Run `servlet_host_golden.py` beside the other
probes for JVM/native comparison of nested filters and servlet callbacks.
`HttpSecurity` is not in the shipped registry. Run `servlet_host_golden.py
--dsl` for the isolated policy oracle: real Spring Security 7.2.0 and translated
Java configure the same ordered route rules and customizer callbacks. It
compares public/protected/ignored routes, the translated filter before
authorization, stateless requests, and Java 401/403 callbacks. The fixture
keeps `HttpSecurity` disabled in ordinary builds until the servlet host can
install it fail-closed. CORS configuration, session-backed chains, MVC argument
resolution and production filter installation are not provided by this oracle.
