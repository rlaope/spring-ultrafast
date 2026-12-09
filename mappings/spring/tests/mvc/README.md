# Translated MVC adapter differentials

Build the CLI with `cargo build -p ultrafast-cli`, then run `python3
mappings/spring/tests/mvc/run.py` with the Spring Framework 7.0.11, Commons
Logging 1.3.6, and Jakarta Servlet API 6.1.0 artifacts in the local Maven
repository. The runner builds each original probe against the real framework
and revisits its generated `AppHost` using a Rust driver.

- `Formatter`: real Spring `DataBinder` and `FormattingConversionService`
  versus the translated formatter registry. Covers the identity returned by a
  formatter, two rendering locales, empty and whitespace inputs, and parse
  failures that retain the submitted text and the original exception message.
- `Locale`: real Spring `InterceptorRegistry`, `LocaleChangeInterceptor` and
  `SessionLocaleResolver` using servlet request/response/session objects versus
  the translated registry and request hook. Covers the default locale, the
  custom `lang` parameter, ordered registrations, isolated and reused sessions,
  removing a session locale, language and region syntax, and rejected input.

- `Request` (`--probe Request`): real Spring MockMvc with Spring Data Commons
  4.1.2 versus translated Java methods on the request-owned Rust dispatcher.
  Compares status and successful body for method dispatch, required/optional text
  bodies and customized page/size arguments. This is not JSON DTO or Boot parity.
  The runner lists the additional Maven artifacts needed by this probe.

These are adapter goldens, not Boot HTTP parity. The separate
`difftest/realworld/mvc_fixture.py` oracle exercises the Boot servlet mount,
including Jackson conversion and typed validation on the request heap.
The locale adapter handles the built-in locale interceptor, concrete session resolver, and
language/region values; arbitrary servlet callbacks and fuller JDK locale
shapes must not be treated as supported.
