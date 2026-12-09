# Apache Commons Collections 4

This slice implements `CollectionUtils.addAll(Collection, Iterator)` and both `MapUtils.getObject` overloads. The iterator, collection, map, key, result, and fallback remain original Java heap objects. The iterator is consumed even after the first successful change. Null destinations and iterators throw with the Apache messages; a missing or null map value selects the original fallback. Exceptions from collection or map methods propagate unchanged.

Other overloads and collection decorators are not mapped.

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/commons-collections4/tests/run.py
```

The runner compares real Commons Collections 4.6.0 on the JVM with the translated program and checks an unmapped signature still reports its Java source line. Use `--jars` with a verified cached JAR to run offline.
