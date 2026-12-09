# Spring Security Java heap adapters

`core.toml` links the actual `SimpleGrantedAuthority` value and `Customizer`
contracts. Authority comparison preserves the exact Java string (no trimming or
normalization). Customizer lambdas and method references execute through the
same-heap SAM slot; user exceptions retain their identities. `withDefaults()`
returns an identity for Spring's empty callback, not for a filter chain.

With the Spring Security 7.2.0 and Spring Core 7.0.11 jars in the Maven cache,
run `python3 crates/ultrafast-security/tests/java/security_host_golden.py` after
building `ultrafast-cli`. The default registry is used, and the JVM and native
executables run the same probe. The `HttpSecurity` DSL and translated filter
installation are not provided by these bindings.
