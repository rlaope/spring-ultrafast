# Guava

This subset links null and empty string conversions, repetition, `Strings.commonPrefix` and `commonSuffix` for attributed `String` arguments, `MoreObjects.firstNonNull`, the mapped `Preconditions` overloads, and `Ints.checkedCast` and `saturatedCast`. Algorithms use UTF-16 code units, preserve reference identity where Guava does, and propagate Java exceptions. Other Guava signatures (including immutable collections and cache APIs) remain unsupported.

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/guava/tests/run.py
```

The golden compares the same calls with real Guava 33.5.0-jre, including surrogate boundaries, null handling, lazy error-message formatting and narrowing overflow. `--jars` selects verified local artifacts.
