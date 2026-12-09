# Java front end

`ultrafast-javac` attributes Java sources using OpenJDK's hand-written parser and compiler model. It is a build-time dependency on a JDK, not a JVM dependency for the generated binary. Use JDK 17 or newer for Java 17 projects and JDK 25 or newer for Java 25 projects. `JAVA_HOME` selects the JDK; otherwise `java` is looked up on `PATH`. The selected Java release controls the grammar and JDK API surface (`--release`); preview language features are not enabled.

```rust,no_run
use std::path::Path;
use ultrafast_javac::{Frontend, classpath::Classpath};

let app = Path::new("app");
let cp = Classpath::maven(app)?; // or Classpath::gradle(app, ":")
let hir = Frontend::new(17).analyze_project(app, cp.entries())?;
assert_eq!(hir.stats().unresolved, 0);
# Ok::<(), ultrafast_javac::Error>(())
```

The Maven and Gradle helpers execute trusted project wrappers. Build plugins can supply their own ordered classpath rather than launch a nested build. Neither source analysis nor the independent JAR/class reader loads dependency classes for execution. Source attribution uses javac's direct classfile reader; `Classpath::read_class` additionally exposes binary names, descriptors, generic signatures, annotation metadata, record components and sealed subclass information to Rust callers. Annotation processors are disabled in this attribution step; if a build requires generated types, its build integration must supply the generated sources/classes. Missing symbols and invalid source fail with a file/line diagnostic and an issue link; the front end never returns a partially attributed program.

Nodes retain the source tree, with named child roles, UTF-8 byte spans, attributed and erased types, selected symbols, overload descriptors, and compiler-folded constants. `Stats` counts reference sites in the source tree (not unique symbol names). Javac can represent one Java operation as both a select and a call node; those are distinct HIR sites. An attributed tree is not a guarantee of Rust lowering coverage: the translator must reject constructs and external symbols it cannot lower.

## Verification

`cargo test -p ultrafast-javac` uses `javac`, `javap`, and `jar` from the same build JDK. For the pinned upstreams, use clean copies of PetClinic `1a87d298` and RealWorld `c3db513` so their wrappers can write build caches without modifying reference checkouts:

```sh
JAVA_HOME=/path/to/jdk-25-or-newer \
ULTRAFAST_PETCLINIC=/path/to/petclinic \
ULTRAFAST_REALWORLD=/path/to/realworld \
cargo test -p ultrafast-javac --features upstream-tests --test upstreams -- --nocapture
```

That suite resolves `src/main/java` of each unchanged application with its real compile classpath. It compares complete text projections of the HIR for `BaseEntity.java`, `Pet.java`, and `Owner.java` to `tests/golden/`. It also checks Java 25 grammar features such as module imports and guarded record patterns.
