# Spring Framework mapping registry

`ultrafast build` loads the shipped registry and trusted adapter package by default. The standalone `ultrafast-spring-adapters` package is built by translated applications that link these entries; it is not a member of the native Rust workspace.

Spring Framework 7.0.11 JVM/native goldens (run from the repository root):

```sh
cargo build --locked -p ultrafast-cli
spring_core="$HOME/.m2/repository/org/springframework/spring-core/7.0.11/spring-core-7.0.11.jar"
python3 mappings/spring/tests/text_golden.py "$spring_core"
python3 mappings/spring/tests/core_golden.py "$spring_core"
python3 mappings/spring/tests/core_golden.py "$spring_core" --probe SpringHintsProbe
python3 mappings/spring/tests/core_golden.py "$spring_core" --probe SpringCoreStyleProbe
python3 mappings/spring/tests/http_golden.py "$spring_core" \
  "$HOME/.m2/repository/org/springframework/spring-web/7.0.11/spring-web-7.0.11.jar"
```

`core.toml` maps `StringUtils.hasText(String)`. `assert.toml` maps `Assert.state(boolean,String)` and `Assert.notNull(Object,String)`, including the correct Java exception class and the original (possibly null) message. Other overloads are unlinked.

`core-style.toml` maps the default `ToStringCreator` and the boolean, int and object field overloads. Map styling walks live entries without rehashing the keys. The golden normalizes only the identity hash tokens; it checks chaining, arrays, null, mixed collections, callback exceptions and the builder state after an exception.

`aot.toml` links explicit runtime-hint registration: Java `Consumer` callbacks, reflection method signatures and modes, the serialization flag, and resource patterns with their ancestor directories. The golden queries the resulting hints and checks callback exception identity. A primary Boot configuration can import translated `RuntimeHintsRegistrar` classes. The native build executes each registrar once on a separate build-time heap after static preflight, emits `aot/runtime-hints.json`, and never calls the application main in that phase. Class-only imported registrars must provide an accessible translated `registerHints` method and a no-argument constructor. Run `python3 crates/ultrafast-boot/tests/java/aot_host_golden.py` to compare the manifest with the real Spring AOT processor. Other import sites and Java reflection APIs remain unlinked.

`http.toml` links the `ResponseEntity.of(Optional)` path (200 with the original body reference or 404 with no body), its body and status accessors, and the HTTP method, status and header constants used by the apps. MVC can read the status and live body with `http::response_parts` on the same heap. Other `ResponseEntity` constructors and builders remain unlinked. The goldens compare standard output with the real Spring jars; they do not claim translated MVC or application startup support.
