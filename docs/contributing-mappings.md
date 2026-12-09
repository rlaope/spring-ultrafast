# Contributing library mappings

A mapping links an attributed Java symbol to a Rust implementation on the same Java heap. It is not an allowlist entry: do not register a key without an executable test that calls it. Unimplemented signatures and use shapes must still fail the build with a source location and issue URL. See the [registry reference](design/mapping-registry.md) for the adapter ABI and registry restrictions.

## 1. Pin and reproduce a call

1. Choose a small API slice from calls in an unchanged application or from a documented use case. Inspect upstream behavior and licensing. Record the version and precise overloads.
2. Put a Java probe in `mappings/libs/<library>/tests/`. Pin the actual Maven artifact and its SHA-256 in a runner based on [`testing.py`](../mappings/libs/testing.py). Run the same Java source on both sides. Include exception paths, aliasing, and callbacks where applicable. The JAR is a test oracle, not a native runtime dependency.
3. Set `JAVA_HOME` to the build JDK. Build the baseline CLI with `cargo build --locked -p ultrafast-cli --bin ultrafast` and run the probe. Expect the JVM to succeed and native lowering to reject the missing mappings. `ultrafast build --java <project> --classpath <file> --check-only --report <json>` gives the exact unsupported key and source site. The classpath file contains a single platform-separated list of JAR paths. `javap -s -classpath <jar> <class>` gives erased JVM descriptors, including return types; `javap -c` on compiled probes confirms which overload javac selected.

## 2. Link what the probe calls

1. Add `mappings/libs/<library>/api.toml` with `version = 1`. Add `[[mapping]]` entries for the Java type and each exercised member. Preserve the attributed `symbol`; set `descriptor` for methods, constructors, and fields, and `static = true` for static methods or fields. Set `crate` to the Cargo package and `rust` to the qualified function path. Use `typed_arguments` or `constant_arguments` if the implementation needs a narrower shape than the Java signature.
2. Reuse an appropriate shipped runtime package. Utility adapters can live in `crates/ultrafast-javac/java-adapters/src/` (`ultrafast-lib-adapters`); expose the module in that package's `src/lib.rs`. Type setup registers direct Java parents. Static operations accept `&mut Heap` and `&[Value]`, returning `JavaResult`. For example, a Commons Collections map lookup checks for Java null, then invokes the receiver's `get(java.lang.Object)` on the same heap. It does not copy the map, call the JVM, or swallow Java exceptions.
3. Check existing runtime APIs before changing the heap or dependencies. If an authorized root workspace dependency changes, update `Cargo.lock` in the same commit and verify `cargo metadata --locked`.

## 3. Compare executions, then verify rejection

Rebuild the CLI after changing TOML; shipped mappings are embedded. A check-only pass does not validate the Rust ABI. Build and run the translated output. The runner below downloads a pinned JAR to scratch, or accepts `--jars <directory>` and verifies the cached JAR checksum.

```sh
export JAVA_HOME=/path/to/openjdk
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/commons-collections4/tests/run.py
cargo fmt --all --check
cargo fmt --manifest-path crates/ultrafast-javac/java-adapters/Cargo.toml --check
```

For this standalone adapter package, also run CI Clippy and the minimum supported Rust version using the shared target:

```sh
CARGO_TARGET_DIR="$PWD/target" cargo +1.100.1 clippy \
  --manifest-path crates/ultrafast-javac/java-adapters/Cargo.toml --all-targets -- -D warnings
CARGO_TARGET_DIR="$PWD/target" cargo +1.88 check \
  --manifest-path crates/ultrafast-javac/java-adapters/Cargo.toml --all-targets
```

The worked addition is [Apache Commons Collections](../mappings/libs/commons-collections4/). Its runner compares raw stdout byte for byte and substitutes a valid but unmapped upstream call to check for a nonzero exit, `UF0001` at the original source line, and the issue URL. Document the precise supported surface and omissions in the library README. Record the observed test output and report skipped or outstanding app and CI checks separately.
