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

Both goldens exercise the shipped registry. `servlet/run.py` builds an unchanged
Boot WebMVC app with its actual Maven classpath, then compares the JVM and native
HTTP responses across ten requests. Requests through both aliases reach the bean
instance Java read from the context and observe mutations from main and earlier
requests. Other requests exercise named path and query arguments, defaults,
repeated values, escaping, and integer conversion.

```sh
python3 crates/ultrafast-boot/tests/java/servlet/run.py
```

The supported servlet handlers in this fixture are text/plain `@GetMapping`
methods on a translated `@RestController`. This is not MiniMVC parity or a
claim of form binding, Thymeleaf route rendering, or JPA support.
