# ultrafast-security (experimental)

Native Spring Security runtime for the one-build-plugin-line spring-ultrafast goal. This crate supplies native adapters; it does **not** yet make unchanged Java security configuration translatable, and it is not a production drop-in. See [compatibility gaps](../../docs/compat/gaps-spring-security.md).

- `HttpSecurity` and `FilterChainProxy`: ordered chain and request matching, first applicable access rule, role/authority checks, form and Basic authentication, custom filters, CORS, session-backed masked CSRF, and request-scoped authentication.
- `JwtDecoder`: locally configured HS256 and RS256, timestamp validation and standard scope-to-authority mapping. Set expected issuer/audience and expiry policy for your trust boundary. Never choose the verification key from unverified token claims or header fields.
- `pre_authorize` and `authentication_principal`: static SpEL authorization guards, named method arguments and access to the request-scoped principal. Unsupported expression syntax is a compile error in the Rust adapter. Use `SecurityFilterChain::handle_result` to translate `SecurityError` from a native handler.
- `boot::register` supplies a servlet `FilterChainProxy` bean unless the app supplies one. The host must put the proxy around the actual servlet dispatcher **before routing any requests**. Bean registration alone is not access enforcement. Use `boot::register_at` plus Boot preflight for source-located diagnostics.

## Verify

```sh
cargo test -p ultrafast-security -p ultrafast-security-macros

# From repo root, with JAVA_HOME set and MAVEN_WRAPPER pointing to an existing mvnw:
"$MAVEN_WRAPPER" -B -f crates/ultrafast-security/tests/java-twin/pom.xml package
cargo build -p ultrafast-security --example security-twin
python3 crates/ultrafast-security/tests/java-twin/compare.py \
  target/debug/examples/security-twin \
  crates/ultrafast-security/tests/java-twin/target/security-java-twin-0.0.1.jar
```

The samples run on loopback. The Java twin uses real Spring Boot 4.2.0 and Spring Security; it is not the application produced by the one-line plugin swap. The comparator checks status, normalized redirect path/query, bearer challenge scheme/error code, and response bodies with volatile timestamps/CSRF token values removed. It exercises login, session reuse, authorization denial, CSRF failure and rotation, and valid/invalid JWT authorization. The separate RSA test verifies an OpenSSL-signed RS256 fixture.
