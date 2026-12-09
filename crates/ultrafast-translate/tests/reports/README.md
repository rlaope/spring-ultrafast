# Unsupported external symbols at the translation baseline

The tab-separated reports inventory missing mapping keys from attributed source;
they are not a successful build or a claim about unsupported Java syntax. The
key is `(kind, java_symbol, jvm_descriptor)`, with one original source site
per distinct key. Unused imports are not runtime linkage requirements. These
snapshots use the translator's standard intrinsics with no external overrides.

| Pinned project | Revision | Sources | Attributed references | Missing keys |
| --- | --- | ---: | ---: | ---: |
| [PetClinic](petclinic-unsupported.tsv) | `1a87d2987d2cb7bd4247859db286b068cad1c40c` | 30 | 2,566 | 192 |
| [RealWorld](realworld-unsupported.tsv) | `c3db51391d5365ad2795dff4a38f9ab3da1775df` | 55 | 5,163 | 217 |

Reproduce on JDK 25 or later using `git archive` for both pinned revisions
without editing any Java files. Point `ULTRAFAST_PETCLINIC` and
`ULTRAFAST_REALWORLD` to the resulting roots and run:

```sh
cargo test --locked -p ultrafast-translate --features upstream-tests --test upstreams -- --nocapture
```

The test runs the projects' real Maven/Gradle wrappers for their compile
classpaths. An optional `ULTRAFAST_MAPPINGS` root checks mapping inventory
against external registry entries; matching a key does not exercise its adapter.

A separate, strict compile gate selects the ten untouched model classes
(`BaseEntity`, `NamedEntity`, `Person`, `Owner`, `Pet`, `PetType`, `Visit`,
`Specialty`, `Vet`, `Vets`). It does not remove their annotations, declarations,
or method bodies:

```sh
cargo run --locked -p ultrafast-translate --example petclinic-model -- \
  "$ULTRAFAST_PETCLINIC" "$PWD/target/ultrafast-gen"
```

This currently returns a nonzero error before emitting Rust: 73 external
mapping keys lack an adapter, including Jakarta persistence/validation/JAXB
annotations, Spring format/assertion/style APIs, and Java collections/streams
and dates. No PetClinic native model compile is claimed.
