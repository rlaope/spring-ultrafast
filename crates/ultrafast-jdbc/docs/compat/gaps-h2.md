# H2 on embedded SQLite — supported initialization subset and gaps

`DatabaseUrl` selects H2 for `jdbc:h2:mem:` URLs. `H2DataSource` keeps one SQLite in-memory connection alive for each pool. Pool clones share it; two independently created pools do not find each other by H2 name. The URL parser understands the close flags used by embedded Spring Boot and accepts the `MODE=PostgreSQL;DATABASE_TO_LOWER=TRUE` pair used by the pinned RealWorld configuration; this does not enable general PostgreSQL/H2 compatibility. The caller must compile all resources in initialization order with `H2Script::compile` before passing the plan to `initialize`. Unknown syntax returns `UF0300` with a resource path, line and issue link. SQLite applies a validated plan atomically.

## Behavior exercised

- PetClinic's original H2 schema and inserts load, including H2's suffix `IF EXISTS`, identity `DEFAULT`, schema-only `ALTER TABLE … ADD CONSTRAINT` folded into `CREATE TABLE`, indexes, ASCII case-insensitive unique checks and foreign keys. Reinitialization with the original drop/create script gives the same contents.
- RealWorld's original schema loads independently. A row inserted without its ID starts at 1000. Rerunning `CREATE TABLE IF NOT EXISTS` does not reset an active sequence. The tests exercise timestamp defaults, bound inserts, and foreign-key delete cascades.
- The PetClinic database join matches observations from a real Java H2 run. A small HTTP check also matches the *data fields* of the live default-profile Java `/vets` response to that fixture. Neither check is native PetClinic HTTP parity.

The fixtures are exact copies of `src/main/resources/db/h2/{schema,data}.sql` at [`spring-petclinic` `1a87d2987d2cb7bd4247859db286b068cad1c40c`](https://github.com/spring-projects/spring-petclinic/tree/1a87d2987d2cb7bd4247859db286b068cad1c40c), and `src/main/resources/schema.sql` at [`raeperd/realworld-springboot-java` `c3db51391d5365ad2795dff4a38f9ab3da1775df`](https://github.com/raeperd/realworld-springboot-java/tree/c3db51391d5365ad2795dff4a38f9ab3da1775df). Upstream licenses are in `tests/h2-fixtures/`.

```bash
cargo test -p ultrafast-jdbc --test h2_compat
f=crates/ultrafast-jdbc/tests/h2-fixtures
java -cp "$H2_JAR" "$f/H2Oracle.java" "$f/petclinic-schema.sql" "$f/petclinic-data.sql" |
  diff -u "$f/vets.tsv" -
# Start the unmodified Java PetClinic reference with its default profile and pass its URL.
bash "$f/compare-vet-rows.sh" http://127.0.0.1:8080
```

## Not supported or not yet wired

- File/server H2, schemas and quoted script identifiers, general H2 compatibility modes, native H2 functions, arbitrary defaults/expressions, SQL console/system catalogs, SQL-side user/authentication settings, sequence DDL/cycling/restarts, late ALTER after data writes, and general migration scripts are outside the script subset. Unknown lexemes or statement forms cause an error, not a pass-through.
- SQLite type affinity is not H2's type system. In particular SQLite `NOCASE` is ASCII-only and does not carry the full H2 Unicode comparison or `LIKE` semantics. Its text length check counts Unicode code points, not Java UTF-16 code units. Timestamp default precision, explicit identity values/NULL, identity consumption on rollback, out-of-range values, and concurrency also differ. Don't treat this executor as a general H2 replacement for native queries or schema validation.
- Boot's SQL initializer/driver choice and generated ORM/JPA paths do not yet call this module. The legacy `DataSource` / `JdbcTemplate` paths remain PostgreSQL-only. A translator must invoke the compiler for active initialization scripts and fail builds with `UF0300`, and reject unsupported generated/native SQL semantics at their Java source sites, before enabling this profile in generated applications. The reference `/vets` endpoint has been exercised only on Java; the Rust assertions compare the seed-derived rows, not response bytes, headers, serialization metadata, or routing.
