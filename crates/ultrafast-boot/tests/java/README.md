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

Both goldens use the shipped registry. `servlet/run.py` builds a Boot WebMVC
app with its actual Maven classpath and compares the JVM and native HTTP traces.
The trace exercises the original bean and model values, route path variables and
aliases, form binding and flash attributes, repository queries and transaction
commit and rollback. It is separate from the MiniMVC and PetClinic difftests.

```sh
python3 crates/ultrafast-boot/tests/java/servlet/run.py
```

The default uses the fixture's H2 profile. To replay the same trace against
PostgreSQL, create two distinct empty databases, supply JDBC URLs without
credentials, and use Spring's environment variables for authentication:

```sh
SERVLET_ORACLE_JDBC_URL=jdbc:postgresql://127.0.0.1/servlet_java \
SERVLET_NATIVE_JDBC_URL=jdbc:postgresql://127.0.0.1/servlet_native \
SPRING_DATASOURCE_USERNAME=ultrafast \
SPRING_DATASOURCE_PASSWORD=ultrafast \
python3 crates/ultrafast-boot/tests/java/servlet/run.py --postgres
```
