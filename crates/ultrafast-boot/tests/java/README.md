# Generated-host Boot golden

With Spring Boot 4.2.0, Spring Framework 7.0.11 and Commons Logging 1.3.5 in the Maven cache, run:

```sh
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 crates/ultrafast-boot/tests/java/boot_host_golden.py
```

The same Java source runs on the JVM and the CLI-generated native executable. It
starts the Boot application twice, checks two eager configurations actually ran,
checks the returned contexts are distinct, and checks that an unsupported banner
setting aborts the native build with its resource origin and issue URL.

The fixture opts into `boot-fixture.toml`. It is deliberately not part of the
shipped registry: the current preflight ABI cannot validate a `run` call's
primary-class operand from static metadata. Servlet startup, translated factory
and component registration, and other unsupported Boot configurations must
remain unlinked, not produce a different application. This probe is not evidence
that an unchanged servlet application can be built.
