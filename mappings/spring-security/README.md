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
`http-security.toml` links the bounded `HttpSecurity` DSL. Run
`servlet_host_golden.py --dsl` for policy callbacks and `tests/java/boot/run.py`
under `crates/ultrafast-security` for the production servlet mount over HTTP.
Run `run.py --boot-version 4.1.2` to exercise the legacy MVC CORS phase; the
fixture's translated Java verifies test-only HS256 bearer signatures on both
runtimes. It does not substitute for RealWorld's JWT parser.
The same translated factories run against the Boot-owned heap. Missing chains,
unsupported builder methods, or unbuilt policies do not open unsecured routes.
The supported production shape is one servlet chain for response-body handlers.
Explicit `STATELESS` uses no request cache; the default uses the servlet session
for saved requests without persisting a bearer authentication. `HttpSecurity#cors`
uses the translated `WebMvcConfigurer` mappings (legacy Security CorsFilter or
MVC's preflight handler according to the resolved framework classpath).
