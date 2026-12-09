# MapStruct

With the trusted MapStruct API and processor JARs on the supplied compile classpath, the front end runs only `org.mapstruct.ap.MappingProcessor` in a temporary source-generation pass. It attributes the actual implementation together with the unchanged inputs and disables processors in ordinary attribution. It does not use pre-existing generated sources, guess property mappings, or load the JVM at runtime.

This slice takes `@Mapper(componentModel = "default")` and the conventional `*Impl` implementation. `Mappers.getMapper(MapperType.class)` constructs a fresh original-heap instance. A dynamic factory argument, missing processor, non-default component model or missing generated implementation fails closed. Processor paths/options from Maven's `<annotationProcessorPaths>` and Gradle's `annotationProcessor` configuration are not yet forwarded by the build plugins. The existing `--classpath` input supports explicitly supplying the real processor for standalone builds.

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/mapstruct/tests/run.py
```

The equal byte output comes from MapStruct 1.6.3's actual Java processor on both sides. Use `--jars` with locally cached, verified JARs for offline execution.
