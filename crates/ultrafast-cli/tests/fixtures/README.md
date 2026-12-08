# CLI fixtures

`petclinic-1a87d298.tar.gz` contains the unmodified main Java sources and Spring Boot application configuration from [Spring PetClinic](https://github.com/spring-projects/spring-petclinic) at `1a87d2987d2cb7bd4247859db286b068cad1c40c`, plus its Apache-2.0 `LICENSE.txt`. SHA-256: `2eb89560ecfda84061b2351ece78c6d016521da81232f14748c83f352208a283`.

The integration test extracts this archive locally with `tar`; it does not fetch PetClinic or need Java, Maven, or a database. `petclinic.golden` records the CLI summary, ORM annotations, and route annotations, not a hand-written substitute for the generated Rust. The test also builds the full generated library.

To recreate the source archive from the pinned upstream checkout:

```sh
git -C "$PETCLINIC_REF" archive --format=tar.gz \
  --output="$PWD/crates/ultrafast-cli/tests/fixtures/petclinic-1a87d298.tar.gz" \
  1a87d2987d2cb7bd4247859db286b068cad1c40c LICENSE.txt src/main/java \
  src/main/resources/application.properties \
  src/main/resources/application-mysql.properties \
  src/main/resources/application-postgres.properties
```

`mappings.java` is a smaller Java input for conversions that the pinned sample does not exercise (including Lombok, REST, and `@Value`). `runtime.rs.in` is Rust test code that is copied into the generated package and compiled/executed against the real framework APIs.
