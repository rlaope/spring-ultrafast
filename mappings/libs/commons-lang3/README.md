# Apache Commons Lang 3

The registry maps the `StringUtils` blank/empty predicates, their null-safe fallback variants, `defaultString(String)`, and the `trimTo*`/`stripTo*` pairs, plus `ObjectUtils.defaultIfNull(T,T)`. These operate on Java UTF-16 code units, preserve the chosen object's identity, and dispatch custom `CharSequence` length and character access back into translated code. Trimming uses the `String.trim` cutoff; stripping and blank detection use Java's whitespace rules, not Rust's Unicode whitespace predicate.

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/commons-lang3/tests/run.py
```

The golden compares the same Java calls on Commons Lang 3.20.0 and the native heap. Pass `--jars <directory>` to use a verified local artifact instead of downloading it.
