# Caffeine

The runtime links the default unbounded manual cache (`Caffeine.newBuilder().build()`). Keys use the translated Java `hashCode` and `equals` methods, and values keep their identity on the application heap. `get(key, function)` calls the original Java function only on a miss. Results are not inserted on null or exception; exceptions keep their original identity. Supported operations also include `getIfPresent`, `put`, `invalidate`, `invalidateAll`, `estimatedSize`, and `cleanUp` for the default cache.

Builder options such as bounds, weak/soft references or expiry, asynchronous and loading caches, stats, map views, and eviction policies are not registered. They must fail build rather than silently become unbounded caches.

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/caffeine/tests/run.py
```

The test compares the same calls against Caffeine 3.2.3 on the JVM. Pass `--jars <directory>` for a verified offline JAR.
