//! Metadata-planned Spring Data proxies over the Boot-owned JDBC DataSource.
use sqlx::{
    ColumnIndex, PgPool, Postgres, Row, Sqlite, SqlitePool, Transaction, postgres::PgRow,
    sqlite::SqliteRow,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tokio::runtime::Handle;
use ultrafast_data_jpa::{
    derived::{self, DerivedQuery},
    jpql,
    part_tree::{Kind, Operator, PartTree},
};
use ultrafast_orm::{Pageable, dialect::Dialect, jdbc::SqlValue};
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, Heap, JavaResult, MemberId,
    Origin, Retention, Thrown, Value,
};

pub use ultrafast_orm::jdbc::{DataSource, DatabaseDriver};

const REPOSITORY: &str = "org.springframework.data.repository.Repository";
const CRUD: &str = "org.springframework.data.repository.CrudRepository";
pub const JPA: &str = "org.springframework.data.jpa.repository.JpaRepository";
const ENTITY: &str = "jakarta.persistence.Entity";
const TABLE: &str = "jakarta.persistence.Table";
const ID: &str = "jakarta.persistence.Id";
const QUERY: &str = "org.springframework.data.jpa.repository.Query";
const STORE: &str = "ultrafast.jpa#store";
const TEXT: &str = "Ljava/lang/String;";
const BOXED_ID: &str = "Ljava/lang/Long;";
const FIND: MemberId<'static> = MemberId {
    class: CRUD,
    name: "findById",
    descriptor: "(Ljava/lang/Object;)Ljava/util/Optional;",
};
const SAVE: MemberId<'static> = MemberId {
    class: CRUD,
    name: "save",
    descriptor: "(Ljava/lang/Object;)Ljava/lang/Object;",
};

fn site(sites: &[AnnotationSite], name: &str) -> Option<AnnotationSite> {
    sites
        .iter()
        .find(|s| s.name == name && s.retention == Retention::Runtime)
        .copied()
}
fn at(origin: Origin, message: &str) -> String {
    let (file, line) = match origin {
        Origin::Source { file, line } => (file, line),
        _ => ("src/main/java", 1),
    };
    jpql::diagnostic("UF0202", message, file, line)
}
fn source(site: AnnotationSite) -> Origin {
    Origin::Source {
        file: site.file,
        line: site.line,
    }
}
fn simple(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}
fn bean_name(name: &str) -> String {
    let mut chars = simple(name).chars();
    match chars.next() {
        Some(c)
            if !chars
                .clone()
                .next()
                .is_some_and(|n| c.is_uppercase() && n.is_uppercase()) =>
        {
            c.to_lowercase().chain(chars).collect()
        }
        _ => simple(name).into(),
    }
}
fn sql_ident(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn repository_type(heap: &mut Heap) {
    heap.set_parents(REPOSITORY, &["java.lang.Object"]);
    heap.set_parents(CRUD, &[REPOSITORY]);
    heap.set_parents(JPA, &[CRUD]);
}

pub fn consumed_annotation(_: &mut Heap, _: AnnotationSite) -> JavaResult<()> {
    Ok(())
}
pub fn find_by_id(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    heap.invoke_abstract(FIND, receiver, args)
}
pub fn save(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    heap.invoke_abstract(SAVE, receiver, args)
}

#[derive(Clone)]
struct Entity {
    class: &'static str,
    jpql: &'static str,
    table: &'static str,
    id: MemberId<'static>,
    fields: Vec<MemberId<'static>>,
    find_sql: String,
    save_sql: String,
}

impl Entity {
    fn plan(
        class: &ClassMetadata,
        consumed: &mut BTreeSet<(&'static str, &'static str)>,
        dialect: Dialect,
    ) -> Result<Self, String> {
        let origin = class.origin;
        let Some(entity) = site(class.annotations, ENTITY) else {
            return Err(at(
                origin,
                "repository type argument needs a translated @Entity",
            ));
        };
        let Some(table) = site(class.annotations, TABLE) else {
            return Err(at(
                origin,
                "translated entity requires an explicit @Table name",
            ));
        };
        if class.enclosing.is_some()
            || class.modifiers & (0x0010 | 0x0200 | 0x0400) != 0
            || class.superclass.is_some_and(|s| s != "java.lang.Object")
            || !class.interfaces.is_empty()
            || !class
                .methods
                .iter()
                .any(|m| m.id.name == "<init>" && m.id.descriptor == "()V" && m.modifiers & 2 == 0)
        {
            return Err(at(
                origin,
                "translated entity needs a simple top-level class and no-argument constructor",
            ));
        }
        let jpql = match entity.arguments {
            [("name", AnnotationValue::Constant("STRING", ""))] | [] => simple(class.name),
            [("name", AnnotationValue::Constant("STRING", name))] => *name,
            _ => return Err(at(source(entity), "unsupported @Entity options")),
        };
        let mut name = None;
        for (key, value) in table.arguments {
            match (*key, value) {
                ("name", AnnotationValue::Constant("STRING", s)) if sql_ident(s) => name = Some(*s),
                (
                    "catalog" | "schema" | "comment" | "options",
                    AnnotationValue::Constant("STRING", ""),
                )
                | ("uniqueConstraints" | "indexes" | "check", AnnotationValue::Array([])) => (),
                _ => {
                    return Err(at(
                        source(table),
                        "translated @Table supports a simple explicit unqualified name only",
                    ));
                }
            }
        }
        let table_name =
            name.ok_or_else(|| at(source(table), "translated entity requires @Table(name=...)"))?;
        let mut id = None;
        let mut fields = Vec::new();
        for field in class
            .fields
            .iter()
            .filter(|f| f.modifiers & (0x0008 | 0x0080) == 0)
        {
            if !sql_ident(field.id.name) || field.modifiers & 0x0010 != 0 {
                return Err(at(
                    field.origin,
                    "translated JPA fields require simple column names and writable storage",
                ));
            }
            if let Some(annotation) = site(field.annotations, ID) {
                if field.id.descriptor != BOXED_ID || id.replace(field.id).is_some() {
                    return Err(at(
                        source(annotation),
                        "translated entity requires one assigned Long id",
                    ));
                }
                consumed.insert((annotation.target, annotation.name));
            } else if field.id.descriptor != TEXT {
                return Err(at(
                    field.origin,
                    "translated entity persistent fields must be String (except its Long id)",
                ));
            }
            fields.push(field.id);
        }
        let id = id.ok_or_else(|| at(origin, "translated entity requires one assigned @Id"))?;
        if fields.len() < 2 {
            return Err(at(
                origin,
                "translated entity requires a persistent field other than its id",
            ));
        }
        let columns = fields
            .iter()
            .map(|f| dialect.identifier(f.name))
            .collect::<Vec<_>>();
        let set = fields
            .iter()
            .filter(|f| f.name != id.name)
            .map(|f| {
                let column = dialect.identifier(f.name);
                format!("{column} = excluded.{column}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let identifiers = columns.join(", ");
        let from = dialect.identifier(table_name);
        let key = dialect.identifier(id.name);
        let mut binds = ultrafast_data_jpa::dialect::Binds::new(dialect);
        let placeholders = (0..fields.len())
            .map(|i| binds.marker(i))
            .collect::<Vec<_>>()
            .join(", ");
        let marker = ultrafast_data_jpa::dialect::Binds::new(dialect).marker(0);
        for annotation in [table, entity] {
            consumed.insert((annotation.target, annotation.name));
        }
        Ok(Self {
            class: class.name,
            jpql,
            table: table_name,
            id,
            fields,
            find_sql: format!("SELECT {identifiers} FROM {from} WHERE {key} = {marker}"),
            save_sql: format!(
                "INSERT INTO {from} ({identifiers}) VALUES ({placeholders}) ON CONFLICT ({key}) DO UPDATE SET {set}"
            ),
        })
    }

    fn row(&self, row: &DbRow) -> Result<Vec<SqlValue>, String> {
        self.fields
            .iter()
            .map(|f| row.named(f.name, f.name == self.id.name))
            .collect()
    }

    fn hydrate(&self, heap: &mut Heap, values: &[SqlValue]) -> JavaResult {
        let index = self
            .fields
            .iter()
            .position(|f| *f == self.id)
            .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
        let Some(id) = values.get(index).and_then(SqlValue::as_i64) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let reference = store(heap)?.identities.get(&(self.class, id)).copied();
        let reference = match reference {
            Some(value) => value,
            None => heap.app_construct(self.class, "()V", &[])?,
        };
        for (&field, value) in self.fields.iter().zip(values) {
            let value = match value {
                SqlValue::Null => Value::Null,
                SqlValue::Text(s) => heap.string(s.encode_utf16().collect()),
                value if value.as_i64().is_some() && field == self.id => {
                    let id = value
                        .as_i64()
                        .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
                    heap.box_primitive(Value::Long(id))?
                }
                _ => return Err(heap.throw("java.lang.VerifyError")),
            };
            heap.app_write_field(field, Some(reference), value)?;
        }
        let state = store(heap)?;
        if state.transaction.is_some() {
            state.identities.insert((self.class, id), reference);
        }
        Ok(reference)
    }
}

enum Method {
    Search(DerivedQuery),
    Scalar(jpql::Statement),
}
struct Repository {
    name: String,
    interface: &'static str,
    entity: Entity,
    methods: Vec<(MemberId<'static>, Method)>,
}

#[derive(Default)]
pub struct Plan {
    repositories: Vec<Arc<Repository>>,
    consumed: BTreeSet<(&'static str, &'static str)>,
}

impl Plan {
    pub fn build(
        metadata: &AppMetadata,
        primary: &ClassMetadata,
        driver: DatabaseDriver,
    ) -> Result<Self, String> {
        let dialect = Dialect(driver);
        let mut plan = Self::default();
        let package = primary.name.rsplit_once('.').map(|(p, _)| p);
        for class in metadata
            .classes
            .iter()
            .filter(|c| matches!(c.origin, Origin::Source { .. }) && c.interfaces.contains(&JPA))
        {
            if class.modifiers & 0x0200 == 0
                || class.interfaces != [JPA]
                || class.enclosing.is_some()
                || package.is_some_and(|p| {
                    !class
                        .name
                        .strip_prefix(p)
                        .is_some_and(|n| n.starts_with('.'))
                })
            {
                return Err(at(
                    class.origin,
                    "translated JPA repository requires a top-level scanned interface extending JpaRepository directly",
                ));
            }
            let entity_binary = class.generic_signature.and_then(|s| s.split_once("Lorg/springframework/data/jpa/repository/JpaRepository<L").map(|(_, t)|t))
                .and_then(|s| s.strip_suffix(";Ljava/lang/Long;>;"))
                .ok_or_else(|| at(class.origin, "translated JpaRepository requires concrete Entity and Long generic arguments"))?
                .replace('/', ".");
            let entity_class = metadata
                .classes
                .iter()
                .find(|c| {
                    matches!(c.origin, Origin::Source { .. }) && c.binary_name == entity_binary
                })
                .ok_or_else(|| at(class.origin, "repository entity has no translated metadata"))?;
            let entity = Entity::plan(entity_class, &mut plan.consumed, dialect)?;
            let columns = entity
                .fields
                .iter()
                .map(|f| (f.name, f.name))
                .collect::<Vec<_>>();
            let field_types = entity
                .fields
                .iter()
                .map(|f| derived::Field {
                    property: f.name,
                    kind: if f.name == entity.id.name {
                        derived::FieldKind::Scalar
                    } else {
                        derived::FieldKind::Text
                    },
                })
                .collect::<Vec<_>>();
            let catalog = jpql::Entity {
                name: entity.jpql,
                table: entity.table,
                id: entity.id.name,
                columns: &columns,
                joins: &[],
            };
            let mut methods = Vec::new();
            for method in class.methods.iter().filter(|m| m.modifiers & 0x0400 != 0) {
                let method_plan = if let Some(annotation) = site(method.annotations, QUERY) {
                    let mut query = None;
                    for (key, value) in annotation.arguments {
                        match (*key, value) {
                            ("value", AnnotationValue::Constant("STRING", s)) => query = Some(*s),
                            (
                                "name" | "countName" | "countQuery" | "countProjection",
                                AnnotationValue::Constant("STRING", ""),
                            )
                            | ("nativeQuery", AnnotationValue::Constant("BOOLEAN", "false")) => (),
                            ("queryRewriter", AnnotationValue::Class(name))
                                if *name
                                    == "org.springframework.data.jpa.repository.QueryRewriter.IdentityQueryRewriter"
                                    || *name
                                        == "org.springframework.data.jpa.repository.QueryRewriter$IdentityQueryRewriter" =>
                                {}
                            _ => {
                                return Err(at(
                                    source(annotation),
                                    "unsupported translated @Query option",
                                ));
                            }
                        }
                    }
                    let query = query.ok_or_else(|| {
                        at(source(annotation), "translated @Query requires JPQL text")
                    })?;
                    let (file, line) = (annotation.file, annotation.line);
                    let result =
                        jpql::compile_for_dialect(query, std::slice::from_ref(&catalog), dialect)
                            .map_err(|e| e.at(file, line))?;
                    if method.id.descriptor != "(J)Ljava/lang/String;"
                        || result.select.parameters.as_slice() != [jpql::Parameter::Positional(1)]
                    {
                        return Err(at(
                            source(annotation),
                            "translated JPQL supports scalar String results with one positional long id",
                        ));
                    }
                    plan.consumed.insert((annotation.target, annotation.name));
                    Method::Scalar(result.select)
                } else {
                    let expected = format!(
                        "Lorg/springframework/data/domain/Page<L{};>;",
                        entity_class.binary_name.replace('.', "/")
                    );
                    if method.id.descriptor
                        != "(Ljava/lang/String;Lorg/springframework/data/domain/Pageable;)Lorg/springframework/data/domain/Page;"
                        || !method
                            .generic_signature
                            .is_some_and(|sig| sig.ends_with(&expected))
                    {
                        return Err(at(
                            method.origin,
                            "translated derived query requires a String predicate, Pageable and Page<Entity>",
                        ));
                    }
                    let props = columns.iter().map(|(name, _)| *name).collect::<Vec<_>>();
                    let tree = PartTree::parse(method.id.name, &props)
                        .map_err(|e| at(method.origin, &e.to_string()))?;
                    if tree.kind != Kind::Select
                        || !matches!(tree.groups.as_slice(), [parts] if matches!(parts.as_slice(), [part] if part.operator == Operator::StartingWith))
                    {
                        return Err(at(
                            method.origin,
                            "translated derived page requires one StartingWith property predicate",
                        ));
                    }
                    Method::Search(
                        DerivedQuery::compile_for_dialect(
                            method.id.name,
                            &catalog,
                            &field_types,
                            dialect,
                        )
                        .map_err(|e| at(method.origin, &e.to_string()))?,
                    )
                };
                methods.push((method.id, method_plan));
            }
            let name = bean_name(class.name);
            if plan.repositories.iter().any(|r| r.name == name) {
                return Err(at(
                    class.origin,
                    "duplicate translated repository bean name",
                ));
            }
            plan.repositories.push(Arc::new(Repository {
                name,
                interface: class.name,
                entity,
                methods,
            }));
        }
        Ok(plan)
    }

    pub fn is_empty(&self) -> bool {
        self.repositories.is_empty()
    }
    pub fn handles(&self, site: &AnnotationSite) -> bool {
        self.consumed.contains(&(site.target, site.name))
    }
    pub fn names(&self) -> impl Iterator<Item = (&str, String)> {
        self.repositories.iter().map(|r| {
            (
                r.name.as_str(),
                format!("L{};", r.interface.replace('.', "/")),
            )
        })
    }

    pub fn install(
        self,
        heap: &mut Heap,
        source: &DataSource,
        runtime: Handle,
    ) -> JavaResult<BTreeMap<String, Value>> {
        let pool = match source.driver() {
            DatabaseDriver::H2 => source.h2().map(|source| Backend::H2(source.pool().clone())),
            DatabaseDriver::PostgreSql => source
                .postgres_pool()
                .map(|pool| Backend::Postgres(pool.clone())),
            _ => None,
        }
        .ok_or_else(|| heap.throw("java.lang.IllegalStateException"))?;
        let reference = heap.object("ultrafast.jpa.Store", &[]);
        heap.set_native(
            reference,
            Store {
                pool,
                runtime,
                transaction: None,
                read_only: false,
                rollback_only: false,
                identities: BTreeMap::new(),
            },
        )?;
        heap.set_static(STORE, reference);
        repository_type(heap);
        heap.set_parents(
            "org.springframework.dao.DataAccessResourceFailureException",
            &["java.lang.RuntimeException"],
        );
        heap.set_parents(
            "org.springframework.dao.IncorrectResultSizeDataAccessException",
            &["java.lang.RuntimeException"],
        );
        heap.register_abstract_handler(CRUD, invoke);
        self.repositories
            .into_iter()
            .map(|repo| {
                // Preserve both the interface and the distinction between the declaration and proxy class.
                let name = repo.name.clone();
                let proxy = format!("{}$UltrafastRepositoryProxy", repo.interface);
                heap.set_parents(&proxy, &[repo.interface]);
                heap.register_abstract_handler(repo.interface, invoke);
                let receiver = heap.object(&proxy, &[]);
                heap.set_native(receiver, repo)?;
                Ok((name, receiver))
            })
            .collect()
    }
}

enum Backend {
    H2(SqlitePool),
    Postgres(PgPool),
}

enum ActiveTransaction {
    H2(Transaction<'static, Sqlite>),
    Postgres(Transaction<'static, Postgres>),
}

impl ActiveTransaction {
    async fn finish(self, commit: bool) -> Result<(), sqlx::Error> {
        match self {
            Self::H2(tx) if commit => tx.commit().await,
            Self::H2(tx) => tx.rollback().await,
            Self::Postgres(tx) if commit => tx.commit().await,
            Self::Postgres(tx) => tx.rollback().await,
        }
    }
}

struct Store {
    pool: Backend,
    runtime: Handle,
    transaction: Option<ActiveTransaction>,
    read_only: bool,
    rollback_only: bool,
    identities: BTreeMap<(&'static str, i64), Value>,
}
fn store(heap: &mut Heap) -> JavaResult<&mut Store> {
    let key = heap.get_static(STORE)?;
    heap.native_mut(key)
}
fn database_error(heap: &mut Heap, err: impl std::fmt::Display) -> Thrown {
    heap.throw_with_message(
        "org.springframework.dao.DataAccessResourceFailureException",
        &err.to_string(),
    )
}

/// A nested REQUIRED scope reuses the outer transaction. The caller owns its rollback policy.
pub fn begin(heap: &mut Heap, read_only: bool) -> JavaResult<bool> {
    let state = store(heap)?;
    if state.transaction.is_some() {
        return Ok(false);
    }
    let tx = state.runtime.block_on(async {
        match &state.pool {
            Backend::H2(pool) => pool.begin().await.map(ActiveTransaction::H2),
            Backend::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                if read_only {
                    sqlx::query("SET TRANSACTION READ ONLY")
                        .execute(&mut *tx)
                        .await?;
                }
                Ok(ActiveTransaction::Postgres(tx))
            }
        }
    });
    match tx {
        Ok(tx) => {
            state.transaction = Some(tx);
            state.read_only = read_only;
            state.rollback_only = false;
            Ok(true)
        }
        Err(err) => Err(database_error(heap, err)),
    }
}
pub fn rollback_only(heap: &mut Heap) -> JavaResult<()> {
    store(heap)?.rollback_only = true;
    Ok(())
}

pub fn is_rollback_only(heap: &mut Heap) -> JavaResult<bool> {
    Ok(store(heap)?.rollback_only)
}

pub fn finish(heap: &mut Heap, commit: bool) -> JavaResult<()> {
    let state = store(heap)?;
    let Some(tx) = state.transaction.take() else {
        return Err(heap.throw("java.lang.IllegalStateException"));
    };
    state.identities.clear();
    state.read_only = false;
    state.rollback_only = false;
    state
        .runtime
        .block_on(tx.finish(commit))
        .map_err(|err| database_error(heap, err))
}

enum DbRow {
    H2(SqliteRow),
    Postgres(PgRow),
}

impl DbRow {
    fn named(&self, name: &str, number: bool) -> Result<SqlValue, String> {
        match self {
            Self::H2(row) if number => row
                .try_get(name)
                .map(SqlValue::I64)
                .map_err(|e| e.to_string()),
            Self::H2(row) => row
                .try_get::<Option<String>, _>(name)
                .map(|v| v.map_or(SqlValue::Null, SqlValue::Text))
                .map_err(|e| e.to_string()),
            Self::Postgres(row) => {
                let index = name.index(row).map_err(|e| e.to_string())?;
                SqlValue::from_column(row, index).map_err(|e| e.to_string())
            }
        }
    }

    fn text(&self) -> Result<Option<String>, sqlx::Error> {
        match self {
            Self::H2(row) => row.try_get(0),
            Self::Postgres(row) => row.try_get(0),
        }
    }

    fn count(&self) -> Result<i64, sqlx::Error> {
        match self {
            Self::H2(row) => row.try_get(0),
            Self::Postgres(row) => row.try_get(0),
        }
    }
}

fn rows(heap: &mut Heap, sql: &str, values: Vec<SqlValue>, write: bool) -> JavaResult<Vec<DbRow>> {
    let state = store(heap)?;
    state
        .runtime
        .block_on(async {
            match (&state.pool, &mut state.transaction) {
                (Backend::H2(pool), tx) => {
                    let mut query = sqlx::query(sql);
                    for value in values {
                        query = match value {
                            SqlValue::Null => query.bind(Option::<String>::None),
                            SqlValue::I64(i) => query.bind(i),
                            SqlValue::Text(s) => query.bind(s),
                            _ => {
                                return Err(sqlx::Error::Protocol(
                                    "unsupported translated H2 bind type".into(),
                                ));
                            }
                        };
                    }
                    let mut pooled;
                    let connection = match tx {
                        Some(ActiveTransaction::H2(tx)) => &mut **tx,
                        None => {
                            pooled = pool.acquire().await?;
                            &mut *pooled
                        }
                        Some(_) => {
                            return Err(sqlx::Error::Protocol(
                                "transaction backend mismatch".into(),
                            ));
                        }
                    };
                    // H2 LIKE is case-sensitive, unlike SQLite's default ASCII folding.
                    sqlx::query("PRAGMA case_sensitive_like=ON")
                        .execute(&mut *connection)
                        .await?;
                    if write {
                        query.execute(connection).await.map(|_| Vec::new())
                    } else {
                        query
                            .fetch_all(connection)
                            .await
                            .map(|rows| rows.into_iter().map(DbRow::H2).collect())
                    }
                }
                (Backend::Postgres(pool), tx) => {
                    let mut query = sqlx::query(sql);
                    for value in values {
                        query = query.bind(value);
                    }
                    let mut pooled;
                    let connection = match tx {
                        Some(ActiveTransaction::Postgres(tx)) => &mut **tx,
                        None => {
                            pooled = pool.acquire().await?;
                            &mut *pooled
                        }
                        Some(_) => {
                            return Err(sqlx::Error::Protocol(
                                "transaction backend mismatch".into(),
                            ));
                        }
                    };
                    if write {
                        query.execute(connection).await.map(|_| Vec::new())
                    } else {
                        query
                            .fetch_all(connection)
                            .await
                            .map(|rows| rows.into_iter().map(DbRow::Postgres).collect())
                    }
                }
            }
        })
        .map_err(|err| database_error(heap, err))
}

fn host_sql(heap: &mut Heap, value: Value) -> JavaResult<SqlValue> {
    match heap.boxed_value(value).unwrap_or(value) {
        Value::Long(i) => Ok(SqlValue::I64(i)),
        Value::Null => Ok(SqlValue::Null),
        value => {
            let Some(text) = heap.string_units(value) else {
                return Err(heap.throw("java.lang.VerifyError"));
            };
            String::from_utf16(text)
                .map(SqlValue::Text)
                .map_err(|e| database_error(heap, e))
        }
    }
}

fn invoke(
    heap: &mut Heap,
    method: MemberId<'static>,
    receiver: Value,
    args: &[Value],
) -> JavaResult {
    let repo = Arc::clone(heap.native_mut::<Arc<Repository>>(receiver)?);
    let entity = &repo.entity;
    if method == FIND {
        let [id] = *args else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let SqlValue::I64(id) = host_sql(heap, id)? else {
            return Err(crate::argument(heap, "The given id must not be null"));
        };
        let found = store(heap)?.identities.get(&(entity.class, id)).copied();
        let mut result = found.unwrap_or(Value::Null);
        if found.is_none()
            && let Some(row) = rows(heap, &entity.find_sql, vec![SqlValue::I64(id)], false)?.first()
        {
            let fields = entity.row(row).map_err(|err| database_error(heap, err))?;
            result = entity.hydrate(heap, &fields)?;
        }
        return ultrafast_jdk::optional::of_nullable(heap, &[result]);
    }
    if method == SAVE {
        let [bean] = *args else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        if !heap.is_instance(bean, entity.class) {
            return Err(crate::argument(heap, "Entity must not be null"));
        }
        let mut values = Vec::new();
        for &field in &entity.fields {
            let value = heap.app_read_field(field, Some(bean))?;
            let value = host_sql(heap, value)?;
            if field == entity.id && value == SqlValue::Null {
                return Err(crate::argument(heap, "An assigned id is required"));
            }
            values.push(value);
        }
        if !store(heap)?.read_only {
            rows(heap, &entity.save_sql, values.clone(), true)?;
        }
        return entity.hydrate(heap, &values);
    }
    let Some((_, plan)) = repo.methods.iter().find(|(id, _)| *id == method) else {
        return Err(heap.throw("java.lang.AbstractMethodError"));
    };
    match plan {
        Method::Scalar(plan) => {
            let [Value::Long(id)] = *args else {
                return Err(heap.throw("java.lang.VerifyError"));
            };
            let bindings = plan
                .bind(&BTreeMap::from([(
                    jpql::Parameter::Positional(1),
                    SqlValue::I64(id),
                )]))
                .map_err(|e| database_error(heap, e))?;
            let result = rows(heap, &plan.sql, bindings, false)?;
            match result.as_slice() {
                [] => Ok(Value::Null),
                [row] => {
                    let value: Option<String> = row.text().map_err(|e| database_error(heap, e))?;
                    Ok(value.map_or(Value::Null, |s| heap.string(s.encode_utf16().collect())))
                }
                _ => {
                    Err(heap
                        .throw("org.springframework.dao.IncorrectResultSizeDataAccessException"))
                }
            }
        }
        Method::Search(plan) => {
            let [prefix, pageable] = *args else {
                return Err(heap.throw("java.lang.VerifyError"));
            };
            let Value::Int(index) = crate::page_number(heap, pageable, &[])? else {
                return Err(heap.throw("java.lang.VerifyError"));
            };
            let Value::Int(size) = crate::page_size(heap, pageable, &[])? else {
                return Err(heap.throw("java.lang.VerifyError"));
            };
            let page = Pageable::new(i64::from(index), i64::from(size))
                .map_err(|e| database_error(heap, e))?;
            let prefix = host_sql(heap, prefix)?;
            let query = plan
                .bind(&[derived::Argument::Scalar(prefix)], Some(page))
                .map_err(|e| database_error(heap, e))?;
            let data = rows(heap, &query.sql, query.args.clone(), false)?;
            let mut content = Vec::new();
            for row in &data {
                let fields = entity.row(row).map_err(|err| database_error(heap, err))?;
                content.push(entity.hydrate(heap, &fields)?);
            }
            let count = i64::try_from(content.len()).map_err(|err| database_error(heap, err))?;
            let total = if count < page.size() && (page.offset() == 0 || count != 0) {
                page.offset() + count
            } else {
                let sql = query
                    .count_sql
                    .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
                let result = rows(heap, &sql, query.args, false)?;
                result
                    .first()
                    .ok_or_else(|| heap.throw("java.lang.VerifyError"))?
                    .count()
                    .map_err(|e| database_error(heap, e))?
            };
            crate::page_from_values(heap, &content, pageable, total)
        }
    }
}
