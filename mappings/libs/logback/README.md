# Logback

The mapped Logback runtime supports one root `ConsoleAppender` using an explicit `logback.xml` or `logback-test.xml`, an encoder pattern using `%level`, `%logger`, `%msg`, `%n` and literals, and programmatic `Logger.getLevel`, `setLevel` and `getEffectiveLevel`. Logger names are hierarchical; levels inherit until overridden. Child `setLevel(null)` restores inheritance, while the root rejects it.

Outside this subset, Logback fails preflight instead of silently falling back. This includes Spring Boot-managed logging, the default Logback configuration, custom service providers, variables, log files, filters and appenders other than the console. Unmapped Java signatures fail at their source even before preflight.

Run `python3 mappings/libs/slf4j/tests/run.py` against a freshly built CLI; the shared JVM/native golden calls the [Logback probe](tests/LogbackProbe.java) and uses [its real Logback XML](tests/logback.xml).
