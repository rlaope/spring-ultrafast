# Jackson 3 on the translated heap

This adapter binds `ObjectMapper.readValue(String, Class)` and writes the bounded DTO shapes used by RealWorld. The mapped `ObjectMapper()` and `writeValueAsString(Object)` also let the differential use the same Java driver on the JVM and the generated heap.

- Property-based `@JsonCreator` runs the translated constructor with `@JsonProperty` names. Records use the canonical constructor and component accessors in declaration order; ordinary serializable getters use Jackson 3's alphabetical bean order.
- `@JsonTypeInfo(use = NAME, include = WRAPPER_OBJECT)` and `@JsonTypeName` use a concrete named wrapper. An unexpected or duplicate type-key fails rather than selecting a different class. The supported annotation sites and options are checked before the application binary is built.
- Request and response values stay on the original heap. Collections use the JDK adapters, nested properties are read through live accessors, and zoned dates use Jackson 3's default ISO offset output and UTC read adjustment. This is not a general Jackson module, polymorphic subtype, visibility, custom serializer, or builder implementation.

Run the oracle (JDK 25 or later; RealWorld's Gradle wrapper resolves its pinned runtime dependencies):

```sh
JAVA_HOME=/path/to/jdk python3 crates/ultrafast-jackson/tests/java/run.py \
  --realworld /path/to/realworld-springboot-java
```

The driver archives `c3db513`, copies the exact DTO and required domain sources, and compiles them for both sides. This is a standalone conversion test, so it runs Jackson's own generated-metadata preflight, not a Boot preflight for the DTOs' incidental JPA dependencies. Its scoped test registry retains validation declarations without mounting Bean Validation, which the JVM conversion does not invoke; the attributed DTO metadata is unchanged. The production CLI uses the original registry and does not remove hooks. The driver compares stdout as bytes; it does not parse, reorder, normalize or replace JSON. `--jvm-only` prints the JVM oracle without translating it.
