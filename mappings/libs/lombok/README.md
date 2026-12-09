# Lombok

Ultrafast expands source with Delombok from the project's compile classpath before running processor-free javac attribution. It uses the same ordered dependencies and the original source paths so that `lombok.config` discovery and bubbling see the unchanged project. It does not download a different Lombok version, write into the source tree, or run other dependency annotation processors. The project and its Lombok JAR must be trusted. Use a Lombok release compatible with the build JDK.

The front end attributes and lowers the resulting Java bodies, not annotation-shaped substitutes. Unsupported generated Java follows the same fail-closed checks as handwritten code and points back to the nearest original source declaration. Existing source nodes retain their original file and location where their syntax can be matched. Logging annotations expand to real external logging calls and still require that API's mappings. There is no blanket Lombok annotation allowlist.

## Golden

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/lombok/tests/run.py
```

The test pins Project Lombok 1.18.48 from Maven Central; `--lombok-jar /path/to/lombok-1.18.48.jar` uses a verified local copy. Both JVM and native builds take the same annotated inputs. The probe calls generated constructors, getters, setters, `equals`, `hashCode`, `toString`, the builder and its default, withers (including identity on an unchanged value), and the `@NonNull` check. A separate case rejects an unmapped call at its original source line after expansion.
