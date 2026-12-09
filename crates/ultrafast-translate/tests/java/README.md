# Java execution corpus

`cargo test -p ultrafast-translate --test golden -- --nocapture` compiles all
sources with real javac, lowers the same attributed source trees to Rust, and
links the Rust once. Each Java main runs in its own JVM process and its own
native process. Both must succeed and their stdout byte streams must match.
This avoids counting output obtained from expected text files or rerunning one
combined test program under different input labels.

The generated programs are standalone Java mains, each covering a numeric or
boolean boundary defined in `generate_boundaries.py`. The inputs are passed to
nonconstant helper methods so the compiler exercises runtime lowering. The
handwritten programs cover heap aliases and field hiding, inherited dispatch,
initialization order, resource suppression, boxing/cache behavior, UTF-16,
arrays, exception timing, structured flow, source-defined functional interfaces,
and single-thread Java monitor reentrancy. `BindingPatterns.java` covers
`instanceof` bindings through negation, abrupt completion and short-circuiting.
`Switches.java` covers UTF-16 String selection (including colliding hashes),
fallthrough, null, arrow rules and `yield`. `Records.java` covers implicit,
canonical and compact constructors, constructor delegation, accessors and
virtual record `equals`, `hashCode` and `toString`. `Enums.java` covers
`values` array freshness, `valueOf`, `ordinal`, `name`, enum switch,
constant-specific bodies and enum static initialization. `Generics.java`
covers erased class/method state, bridge casts, checked generic field and
method results, specialized generic lambdas and method references, and fixed,
spread and empty vararg calls. The adapter fixture also exercises the mapped
`java.util.function.Function` SAM with a lambda and a method reference.
`NestedObjects.java` covers captured locals, outer `this`, enclosing
instance allocation/null checking, and local and anonymous class dispatch.
`Iteration.java` covers generic Iterable dispatch on source classes, interface
static/default methods, boxed iteration values, labeled continue/break and null.
The adapter fixture `AdapterProbe.java` tests a mapped `Collections.singletonList`
with runtime-created iterator slots and Object virtual dispatch. With
`--features upstream-tests`, `PatternSwitches.java` checks Java 25 guarded
binding-pattern cases, ordered guards and explicit `case null`.
`Utf16Constants.java` checks lone high/low surrogate literals, folded string
constants, interning, supplementary-character code units and stream replacement.
Regenerate the checked-in
boundary cases with `python3 crates/ultrafast-translate/tests/java/generate_boundaries.py`.

Coverage of all constructs in the object model design is a separate gate from
matching the programs present here. Missing constructs must fail lowering;
these programs alone do not establish Spring or PetClinic compatibility.
