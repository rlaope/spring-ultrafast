# Check-only reports for unchanged upstream apps

These snapshots come from `ultrafast build --check-only` with the standard
intrinsics and no external registry entries. Both commands exit nonzero:
unsupported external symbols remain. Check-only performs attribution and Java
lowering checks; it does not run Cargo on the generated application, validate
an external adapter implementation, run Boot, or establish HTTP parity.

| Pinned project | Revision | Java release | Source files | Resolved references | Unresolved references | UF0002 constructs | UF0001 external keys |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [PetClinic](petclinic-unsupported.json) | `1a87d2987d2cb7bd4247859db286b068cad1c40c` | 17 | 30 | 2,566 | 0 | 0 | 173 |
| [RealWorld](realworld-unsupported.json) | `c3db51391d5365ad2795dff4a38f9ab3da1775df` | 25 | 55 | 5,163 | 0 | 0 | 203 |

`unsupported_symbols` groups keys by `jdk`, `spring`, `jakarta` and `libs`.
Each key includes its owner node, original source location and issue URL.
Keys are `(kind, symbol, descriptor)`; an annotation use and a type reference
are separate keys. Type keys include implicitly attributed SAM targets, and
constructor keys may be inferred for implicit calls absent from source HIR.

Reproduce with JDK 25 or later. Extract each pinned revision using `git archive`
and point the variables below at those untouched project roots. The CLI runs
the project's Maven or Gradle wrapper to resolve its real compile classpath.

```sh
cargo build --locked -p ultrafast-cli --bin ultrafast
./target/debug/ultrafast build --java "$ULTRAFAST_PETCLINIC" \
  --check-only --report petclinic-unsupported.json
./target/debug/ultrafast build --java "$ULTRAFAST_REALWORLD" --java-release 25 \
  --check-only --report realworld-unsupported.json
```

The model-specific native compile remains a later gate once the relevant JDK,
Spring and Jakarta adapters are supplied. Check-only is not that gate.
