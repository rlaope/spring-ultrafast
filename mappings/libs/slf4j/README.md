# SLF4J

The native adapter uses the Java heap to preserve the identity of loggers and their names. It maps `LoggerFactory.getLogger(Class/String)`, `Logger.getName()`, the five level checks, and the five `level(String)` methods with a supported [Logback console configuration](../logback/README.md). Lombok `@Slf4j` expands into the same calls. An unsupported provider or Logback configuration fails build preflight, rather than discarding messages. Parameterized, marker, throwable and fluent logging overloads are not mapped.

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/slf4j/tests/run.py
```

The script pins and verifies real SLF4J 2.0.17, Logback 1.5.18, and Lombok 1.18.48. It compares stdout byte for byte and exercises factory and string identity, each message level, reconfiguration, and the emitted Unicode and multiline messages. Pass `--jars` for a directory of cached, verified artifacts.
