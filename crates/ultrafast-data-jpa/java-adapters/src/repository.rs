//! Metadata-planned Spring Data proxies over the Boot-owned JDBC DataSource.
mod associations;
pub mod auditing;
mod embedded;
mod graph;
mod queries;
use associations::{Association, Collection};
use auditing::INSTANT;
use sqlx::{
    ColumnIndex, PgPool, Postgres, Row, Sqlite, SqlitePool, Transaction, error::ErrorKind,
    postgres::PgRow, sqlite::SqliteRow,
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
    AnnotationSite, AnnotationValue, AppMetadata, ClassMetadata, FieldMetadata, Heap, JavaResult,
    MemberId, Origin, Retention, Thrown, Value,
};

pub use ultrafast_orm::jdbc::{DataSource, DatabaseDriver};

const REPOSITORY: &str = "org.springframework.data.repository.Repository";
const CRUD: &str = "org.springframework.data.repository.CrudRepository";
pub const JPA: &str = "org.springframework.data.jpa.repository.JpaRepository";
const ENTITY: &str = "jakarta.persistence.Entity";
const TABLE: &str = "jakarta.persistence.Table";
const ID: &str = "jakarta.persistence.Id";
const MAPPED: &str = "jakarta.persistence.MappedSuperclass";
const GENERATED: &str = "jakarta.persistence.GeneratedValue";
const COLUMN: &str = "jakarta.persistence.Column";
const QUERY: &str = "org.springframework.data.jpa.repository.Query";
const STORE: &str = "ultrafast.jpa#store";
const TEXT: &str = "Ljava/lang/String;";
const DATE: &str = "Ljava/time/LocalDate;";
const BOXED_INT: &str = "Ljava/lang/Integer;";
const BOXED_ID: &str = "Ljava/lang/Long;";
const DATA_ACCESS: &str = "org.springframework.dao.DataAccessException";
const NON_TRANSIENT: &str = "org.springframework.dao.NonTransientDataAccessException";
const INTEGRITY: &str = "org.springframework.dao.DataIntegrityViolationException";
const RESOURCE_FAILURE: &str = "org.springframework.dao.DataAccessResourceFailureException";
const WRONG_SIZE: &str = "org.springframework.dao.IncorrectResultSizeDataAccessException";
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

pub fn data_access_type(heap: &mut Heap) {
    const NESTED: &str = "org.springframework.core.NestedRuntimeException";
    const NON_TRANSIENT_RESOURCE: &str =
        "org.springframework.dao.NonTransientDataAccessResourceException";
    const RETRIEVAL_FAILURE: &str = "org.springframework.dao.DataRetrievalFailureException";
    heap.set_parents(NESTED, &["java.lang.RuntimeException"]);
    heap.set_parents(DATA_ACCESS, &[NESTED]);
    heap.set_parents(NON_TRANSIENT, &[DATA_ACCESS]);
    heap.set_parents(INTEGRITY, &[NON_TRANSIENT]);
    heap.set_parents(NON_TRANSIENT_RESOURCE, &[NON_TRANSIENT]);
    heap.set_parents(RESOURCE_FAILURE, &[NON_TRANSIENT_RESOURCE]);
    heap.set_parents(RETRIEVAL_FAILURE, &[NON_TRANSIENT]);
    heap.set_parents(WRONG_SIZE, &[RETRIEVAL_FAILURE]);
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

// Returns immediately after writing: the repository does not queue SQL outside a call.
pub fn save_and_flush(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    save(heap, receiver, args)
}

#[derive(Clone)]
struct Column {
    field: MemberId<'static>,
    path: embedded::Path,
    name: String,
    reference: Option<&'static str>,
    nullable: bool,
}

fn column_name(field: &FieldMetadata) -> Result<String, String> {
    let mut name = None;
    let annotation = site(field.annotations, COLUMN);
    if let Some(column) = annotation {
        for (key, value) in column.arguments {
            match (*key, value) {
                ("name", AnnotationValue::Constant("STRING", "")) => {}
                ("name", AnnotationValue::Constant("STRING", s)) if sql_ident(s) => {
                    name = Some((*s).to_owned())
                }
                (
                    "insertable" | "updatable",
                    AnnotationValue::Constant("BOOLEAN", "true"),
                )
                // The Boot-owned schema supplies DDL constraints (ddl-auto=none).
                | ("nullable" | "unique", AnnotationValue::Constant("BOOLEAN", "true" | "false"))
                | (
                    "columnDefinition" | "table" | "options" | "comment",
                    AnnotationValue::Constant("STRING", ""),
                )
                | ("check", AnnotationValue::Array([]))
                | ("precision" | "scale", AnnotationValue::Constant("INT", "0"))
                | ("secondPrecision", AnnotationValue::Constant("INT", "-1")) => {}
                ("length", AnnotationValue::Constant("INT", len))
                    if len.parse::<u32>().is_ok_and(|n| n > 0) => {}
                _ => {
                    return Err(at(
                        source(column),
                        &format!("unsupported translated @Column option {key}"),
                    ));
                }
            }
        }
    }
    let name = name.unwrap_or_else(|| {
        let mut name = String::new();
        let mut prior_is_lower = false;
        for byte in field.id.name.bytes() {
            if prior_is_lower && byte.is_ascii_uppercase() {
                name.push('_');
            }
            name.push(char::from(byte.to_ascii_lowercase()));
            prior_is_lower = byte.is_ascii_lowercase() || byte.is_ascii_digit();
        }
        name
    });
    if !sql_ident(&name) || !field.id.name.is_ascii() {
        return Err(at(
            field.origin,
            "translated JPA requires an ASCII property and simple column name",
        ));
    }
    Ok(name)
}

fn mapped_hierarchy<'a>(
    class: &'a ClassMetadata,
    metadata: &'a AppMetadata,
    consumed: &mut BTreeSet<(&'static str, &'static str)>,
) -> Result<Vec<&'a ClassMetadata>, String> {
    let mut classes = vec![class];
    let mut next = class.superclass;
    while let Some(parent) = next.filter(|p| *p != "java.lang.Object") {
        let superclass = metadata
            .classes
            .iter()
            .find(|candidate| {
                candidate.name == parent && matches!(candidate.origin, Origin::Source { .. })
            })
            .ok_or_else(|| {
                at(
                    class.origin,
                    "translated JPA only inherits from translated mapped superclasses",
                )
            })?;
        let tag = site(superclass.annotations, MAPPED).ok_or_else(|| {
            at(
                superclass.origin,
                "translated JPA inheritance requires @MappedSuperclass",
            )
        })?;
        if !tag.arguments.is_empty() || classes.iter().any(|c| c.name == superclass.name) {
            return Err(at(source(tag), "unsupported mapped-superclass metadata"));
        }
        consumed.insert((tag.target, tag.name));
        classes.push(superclass);
        next = superclass.superclass;
    }
    classes.reverse();
    Ok(classes)
}

#[derive(Clone)]
struct Entity {
    class: &'static str,
    jpql: &'static str,
    table: &'static str,
    id: MemberId<'static>,
    fields: Vec<Column>,
    collections: Vec<Collection>,
    audit: auditing::Dates,
    find_all_sql: String,
    find_sql: String,
    save_sql: String,
    insert_sql: Option<String>,
}

struct EntityPlanner<'a> {
    metadata: &'a AppMetadata,
    consumed: &'a mut BTreeSet<(&'static str, &'static str)>,
    entities: &'a mut Entities,
    dialect: Dialect,
    audit_enabled: bool,
}

type Entities = BTreeMap<&'static str, Arc<Entity>>;

impl EntityPlanner<'_> {
    fn discover(&mut self, root: &ClassMetadata, id: &str) -> Result<Arc<Entity>, String> {
        let mut pending = vec![root];
        let mut planned = Vec::new();
        while let Some(class) = pending.pop() {
            if self.entities.contains_key(class.name) {
                continue;
            }
            let entity = Entity::plan(class, self)?;
            for name in entity
                .fields
                .iter()
                .filter_map(|f| f.reference)
                .chain(entity.collections.iter().map(|c| c.target))
            {
                let target = self
                    .metadata
                    .classes
                    .iter()
                    .find(|class| class.name == name)
                    .ok_or_else(|| at(class.origin, "missing translated association target"))?;
                pending.push(target);
            }
            planned.push(class.name);
            self.entities.insert(class.name, Arc::new(entity));
        }
        for class in planned {
            let owner = &self.entities[class];
            for collection in &owner.collections {
                collection.select(owner, &self.entities[collection.target], self.dialect)?;
            }
        }
        let entity = &self.entities[root.name];
        if entity.id.descriptor != id {
            return Err(at(
                root.origin,
                "translated entity id must match its repository",
            ));
        }
        Ok(Arc::clone(entity))
    }
}

impl Entity {
    fn plan(class: &ClassMetadata, context: &mut EntityPlanner<'_>) -> Result<Self, String> {
        let dialect = context.dialect;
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
            || class
                .interfaces
                .iter()
                .any(|ty| *ty != "java.io.Serializable")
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
        let mut identity = false;
        let mut fields = Vec::<Column>::new();
        let mut collections = Vec::new();
        for declaring in mapped_hierarchy(class, context.metadata, context.consumed)? {
            for field in declaring.fields {
                if embedded::skip(field, context)? {
                    continue;
                }
                if embedded::plan(class, field, &mut fields, &mut collections, context)? {
                    continue;
                }
                if let Some(relation) = associations::parse(class, field, context)? {
                    if site(field.annotations, ID).is_some()
                        || site(field.annotations, GENERATED).is_some()
                    {
                        return Err(at(field.origin, "an association cannot be the id field"));
                    }
                    match relation {
                        Association::Column(column) => fields.push(column),
                        Association::Collection(collection) => collections.push(collection),
                    }
                    continue;
                }
                if field.modifiers & 0x0010 != 0 {
                    return Err(at(
                        field.origin,
                        "translated JPA fields require writable storage",
                    ));
                }
                let generation = site(field.annotations, GENERATED);
                if let Some(annotation) = site(field.annotations, ID) {
                    if !matches!(field.id.descriptor, BOXED_INT | BOXED_ID)
                        || id.replace(field.id).is_some()
                    {
                        return Err(at(
                            source(annotation),
                            "translated entity requires one Integer or Long id matching its repository",
                        ));
                    }
                    context
                        .consumed
                        .insert((annotation.target, annotation.name));
                    if let Some(generation) = generation {
                        let mut strategy = false;
                        for (key, value) in generation.arguments {
                            match (*key, value) {
                                ("strategy", AnnotationValue::Enum(e))
                                    if e.rsplit(['.', '#']).next() == Some("IDENTITY") =>
                                {
                                    strategy = true
                                }
                                ("generator", AnnotationValue::Constant("STRING", "")) => {}
                                _ => {
                                    return Err(at(
                                        source(generation),
                                        "translated generated id only supports IDENTITY without a named generator",
                                    ));
                                }
                            }
                        }
                        if !strategy {
                            return Err(at(
                                source(generation),
                                "translated generated id requires explicit IDENTITY",
                            ));
                        }
                        identity = true;
                        context
                            .consumed
                            .insert((generation.target, generation.name));
                    }
                } else if !(matches!(field.id.descriptor, TEXT | DATE)
                    || field.id.descriptor == INSTANT && auditing::is_date(field))
                    || generation.is_some()
                {
                    return Err(at(
                        field.origin,
                        "translated persistent field must be String, LocalDate, an audited Instant or an Integer/Long @Id",
                    ));
                }
                let name = column_name(field)?;
                if let Some(tag) = site(field.annotations, COLUMN) {
                    context.consumed.insert((tag.target, tag.name));
                }
                fields.push(Column {
                    field: field.id,
                    path: Default::default(),
                    name,
                    reference: None,
                    nullable: true,
                });
            }
        }
        for (index, field) in fields.iter().enumerate() {
            if fields[..index].iter().any(|prior| {
                prior.name == field.name
                    || (prior.path == field.path && prior.field.name == field.field.name)
            }) || collections
                .iter()
                .any(|rel| rel.path == field.path && rel.field.name == field.field.name)
            {
                return Err(at(origin, "duplicate translated JPA property or column"));
            }
        }
        let id = id.ok_or_else(|| at(origin, "translated entity requires one @Id"))?;
        let id_column = fields
            .iter()
            .find(|f| f.field == id)
            .ok_or_else(|| at(origin, "translated JPA id column is absent"))?;
        let columns = fields
            .iter()
            .map(|f| dialect.identifier(&f.name))
            .collect::<Vec<_>>();
        let non_id = fields
            .iter()
            .filter(|f| f.field != id)
            .map(|f| dialect.identifier(&f.name))
            .collect::<Vec<_>>();
        if non_id.is_empty() {
            return Err(at(
                origin,
                "translated entity requires a persistent field other than its id",
            ));
        }
        let from = dialect.identifier(table_name);
        let key = dialect.identifier(&id_column.name);
        let marker = ultrafast_data_jpa::dialect::Binds::new(dialect).marker(0);
        let markers = |len| {
            let mut binds = ultrafast_data_jpa::dialect::Binds::new(dialect);
            (0..len).map(|i| binds.marker(i)).collect::<Vec<_>>()
        };
        let identifiers = columns.join(", ");
        let find_all_sql = format!("SELECT {identifiers} FROM {from}");
        let find_sql = format!("{find_all_sql} WHERE {key} = {marker}");
        let (save_sql, insert_sql) = if identity {
            let insert_columns = non_id.join(", ");
            let mut positions = markers(fields.len());
            let key_marker = positions
                .pop()
                .ok_or_else(|| at(origin, "missing generated id bind marker"))?;
            let set = non_id
                .iter()
                .zip(&positions)
                .map(|(col, marker)| format!("{col} = {marker}"))
                .collect::<Vec<_>>()
                .join(", ");
            let bind = positions.join(", ");
            (
                format!(
                    "UPDATE {from} SET {set} WHERE {key} = {key_marker} RETURNING {identifiers}"
                ),
                Some(format!(
                    "INSERT INTO {from} ({insert_columns}) VALUES ({bind}) RETURNING {key}"
                )),
            )
        } else {
            let set = non_id
                .iter()
                .map(|column| format!("{column} = excluded.{column}"))
                .collect::<Vec<_>>()
                .join(", ");
            let bind = markers(fields.len()).join(", ");
            (
                format!(
                    "INSERT INTO {from} ({identifiers}) VALUES ({bind}) ON CONFLICT ({key}) DO UPDATE SET {set}"
                ),
                None,
            )
        };
        for annotation in [table, entity] {
            context
                .consumed
                .insert((annotation.target, annotation.name));
        }
        let audit =
            auditing::Dates::plan(class, context.audit_enabled, identity, context.consumed)?;
        Ok(Self {
            class: class.name,
            jpql,
            table: table_name,
            id,
            fields,
            collections,
            audit,
            find_all_sql,
            find_sql,
            save_sql,
            insert_sql,
        })
    }

    fn id_column(&self) -> &str {
        self.fields
            .iter()
            .find(|f| f.field == self.id)
            .map_or("", |f| &f.name)
    }

    fn has_read_only_association(&self) -> bool {
        self.collections.iter().any(Collection::read_only)
    }

    fn bound_id(&self, heap: &mut Heap, id: i64) -> JavaResult<SqlValue> {
        if self.id.descriptor == BOXED_INT {
            i32::try_from(id)
                .map(SqlValue::I32)
                .map_err(|e| database_error(heap, e))
        } else {
            Ok(SqlValue::I64(id))
        }
    }

    fn row(&self, row: &DbRow) -> Result<Vec<SqlValue>, String> {
        self.fields
            .iter()
            .map(|f| {
                let value = row.named(&f.name, f.field == self.id || f.reference.is_some())?;
                if f.field.descriptor == INSTANT {
                    auditing::timestamp(value)
                } else {
                    Ok(value)
                }
            })
            .collect()
    }

    fn key_value(&self, heap: &mut Heap, id: i64) -> JavaResult {
        let number = if self.id.descriptor == BOXED_INT {
            Value::Int(i32::try_from(id).map_err(|e| database_error(heap, e))?)
        } else {
            Value::Long(id)
        };
        heap.box_primitive(number)
    }
    fn load(&self, heap: &mut Heap, key: SqlValue) -> JavaResult {
        let Some(id) = key.as_i64() else {
            return Ok(Value::Null);
        };
        if let Some(value) = store(heap)?.identities.get(&(self.class, id)) {
            return Ok(*value);
        }
        let records = rows(heap, &self.find_sql, vec![key], false)?;
        match records.first() {
            Some(row) => self.hydrate_row(heap, row),
            None => Ok(Value::Null),
        }
    }

    fn hydrate_row(&self, heap: &mut Heap, row: &DbRow) -> JavaResult {
        let fields = self.row(row).map_err(|err| database_error(heap, err))?;
        self.hydrate(heap, &fields, false)
    }

    fn hydrate(&self, heap: &mut Heap, values: &[SqlValue], refresh: bool) -> JavaResult {
        let index = self
            .fields
            .iter()
            .position(|f| f.field == self.id)
            .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
        let id = values
            .get(index)
            .and_then(SqlValue::as_i64)
            .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
        let reference = match store(heap)?.identities.get(&(self.class, id)).copied() {
            Some(value) if !refresh => return Ok(value),
            Some(value) => value,
            None => heap.app_construct(self.class, "()V", &[])?,
        };
        // Register the original instance before following to-one edges. Collection hashing
        // waits until those edges and their scalar/embedded fields have been filled.
        remember_entity(heap, self, id, reference)?;
        let mut components = embedded::Components::default();
        for (column, value) in self.fields.iter().zip(values) {
            let field = column.field;
            let value = if field == self.id {
                self.key_value(heap, id)?
            } else if let Some(target) = column.reference {
                entity_for(heap, target)?.load(heap, value.clone())?
            } else {
                match value {
                    SqlValue::Null => Value::Null,
                    SqlValue::TimestampTz(time) if field.descriptor == INSTANT => {
                        auditing::read(heap, *time)?
                    }
                    SqlValue::Date(date) if field.descriptor == DATE => java_date(heap, *date)?,
                    SqlValue::Text(s) if field.descriptor == DATE => {
                        let date = s.parse().map_err(|e| database_error(heap, e))?;
                        java_date(heap, date)?
                    }
                    SqlValue::Text(s) => heap.string(s.encode_utf16().collect()),
                    _ => return Err(heap.throw("java.lang.VerifyError")),
                }
            };
            components.write(heap, reference, &column.path, field, value)?;
        }
        components.attach(heap, reference)?;
        if !self.collections.is_empty() {
            store(heap)?
                .hydrating
                .push_back((self.class, id, reference));
        }
        Ok(reference)
    }
}

fn java_date(heap: &mut Heap, date: chrono::NaiveDate) -> JavaResult {
    use chrono::Datelike;
    ultrafast_jdk::time::local_date_type(heap);
    ultrafast_jdk::time::local_date_of(
        heap,
        &[
            Value::Int(date.year()),
            Value::Int(date.month() as i32),
            Value::Int(date.day() as i32),
        ],
    )
}

enum Method {
    ById,
    Save,
    All,
    AllPaged,
    Derived(queries::Query),
    EntityList(jpql::Statement),
    Search(DerivedQuery),
    Scalar(jpql::Statement),
}
struct Repository {
    name: String,
    interface: &'static str,
    entity: Arc<Entity>,
    methods: Vec<(MemberId<'static>, Method)>,
}

#[derive(Default)]
pub struct Plan {
    entities: Entities,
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
        let audit_enabled = auditing::enable(metadata, primary, &mut plan.consumed)?;
        let package = primary.name.rsplit_once('.').map(|(p, _)| p);
        for class in metadata.classes.iter().filter(|c| {
            matches!(c.origin, Origin::Source { .. })
                && c.interfaces.iter().any(|i| matches!(*i, JPA | REPOSITORY))
        }) {
            if class.modifiers & 0x0200 == 0
                || class.interfaces.len() != 1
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
                    "translated JPA repository requires a top-level scanned interface extending JpaRepository or Repository directly",
                ));
            }
            let interface_path = class.interfaces[0].replace('.', "/");
            let generic = format!("L{interface_path}<L");
            let (entity_binary, id_type) = class.generic_signature
                .and_then(|s| s.split_once(&generic).map(|(_, tail)| tail))
                .and_then(|s| s.strip_suffix(">;"))
                .and_then(|s| s.split_once(';'))
                .filter(|(_, id)| matches!(*id, BOXED_INT | BOXED_ID))
                .ok_or_else(|| at(class.origin, "translated repository requires Entity and concrete Integer or Long generic arguments"))?;
            let entity_binary = entity_binary.replace('/', ".");
            let entity_class = metadata
                .classes
                .iter()
                .find(|c| {
                    matches!(c.origin, Origin::Source { .. }) && c.binary_name == entity_binary
                })
                .ok_or_else(|| at(class.origin, "repository entity has no translated metadata"))?;
            let entity = EntityPlanner {
                metadata,
                consumed: &mut plan.consumed,
                entities: &mut plan.entities,
                dialect,
                audit_enabled,
            }
            .discover(entity_class, id_type)?;
            if class.interfaces[0] == JPA && entity.has_read_only_association() {
                return Err(at(
                    class.origin,
                    "translated JoinTable associations require a read-only Repository",
                ));
            }
            let properties = entity
                .fields
                .iter()
                .map(|f| f.path.property(f.field.name))
                .collect::<Vec<_>>();
            let columns = entity
                .fields
                .iter()
                .zip(&properties)
                .map(|(f, property)| (property.as_str(), f.name.as_str()))
                .collect::<Vec<_>>();
            let field_types = entity
                .fields
                .iter()
                .zip(&properties)
                .filter(|(f, _)| {
                    f.reference.is_none() && !matches!(f.field.descriptor, DATE | INSTANT)
                })
                .map(|(f, property)| derived::Field {
                    property,
                    kind: if f.field == entity.id {
                        derived::FieldKind::Scalar
                    } else {
                        derived::FieldKind::Text
                    },
                })
                .collect::<Vec<_>>();
            let catalog = jpql::Entity {
                name: entity.jpql,
                table: entity.table,
                id: columns
                    .iter()
                    .find(|(property, _)| *property == entity.id.name)
                    .map(|(_, column)| *column)
                    .ok_or_else(|| at(class.origin, "missing id column"))?,
                columns: &columns,
                joins: &[],
            };
            let binary = entity_class.binary_name.replace('.', "/");
            let entity_descriptor = format!("L{binary};");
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
                        || result.projects_root_entity()
                        || result.select.parameters.as_slice() != [jpql::Parameter::Positional(1)]
                    {
                        let expected = format!("()Ljava/util/List<L{};>;", entity_class.binary_name.replace('.', "/"));
                        if method.generic_signature != Some(expected.as_str())
                            || !result.select.parameters.is_empty()
                            || !result.projects_root_entity()
                        {
                            return Err(at(source(annotation), "translated JPQL supports scalar String with a long id or an unbound full entity List"));
                        }
                        plan.consumed.insert((annotation.target, annotation.name));
                        Method::EntityList(result.select)
                    } else {
                        plan.consumed.insert((annotation.target, annotation.name));
                        Method::Scalar(result.select)
                    }
                } else if method.id.name == "findById" && [id_type, if id_type == BOXED_ID { "J" } else { "I" }]
                    .iter().any(|id| method.id.descriptor == format!("({id})Ljava/util/Optional;")
                        && method.generic_signature == Some(format!("({id})Ljava/util/Optional<{entity_descriptor}>;").as_str()))
                {
                    Method::ById
                } else if method.id.name == "save" && method.id.descriptor == format!("({entity_descriptor}){entity_descriptor}")
                    && method.generic_signature.is_none()
                {
                    if entity.has_read_only_association() {
                        return Err(at(method.origin, "translated save cannot merge a read-only join table"));
                    }
                    Method::Save
                } else if method.id.name == "findAll" && ["java/util/Collection", "java/util/List"].iter().any(|collection|
                    method.id.descriptor == format!("()L{collection};")
                        && method.generic_signature == Some(format!("()L{collection}<{entity_descriptor}>;").as_str()))
                {
                    Method::All
                } else if method.id.name == "findAll" && method.id.descriptor == "(Lorg/springframework/data/domain/Pageable;)Lorg/springframework/data/domain/Page;"
                    && method.generic_signature == Some(format!("(Lorg/springframework/data/domain/Pageable;)Lorg/springframework/data/domain/Page<{entity_descriptor}>;").as_str())
                {
                    Method::AllPaged
                } else if method.id.descriptor == "(Ljava/lang/String;Lorg/springframework/data/domain/Pageable;)Lorg/springframework/data/domain/Page;"
                    && method.generic_signature.is_some_and(|signature| signature.ends_with(&format!("Lorg/springframework/data/domain/Page<{entity_descriptor}>;")))
                    && columns.iter().any(|(property, _)| PartTree::parse(method.id.name, &[*property]).is_ok_and(|tree|
                        tree.kind == Kind::Select && matches!(tree.groups.as_slice(), [parts]
                            if matches!(parts.as_slice(), [part] if part.operator == Operator::StartingWith))))
                {
                    Method::Search(
                        DerivedQuery::compile_for_dialect(
                            method.id.name,
                            &catalog,
                            &field_types,
                            dialect,
                        )
                        .map_err(|e| at(method.origin, &e.to_string()))?,
                    )
                } else {
                    Method::Derived(queries::Query::build(method, &entity, &entity_descriptor, &plan.entities, dialect)?)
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
    pub fn installs(&self, interface: &str) -> bool {
        self.repositories
            .iter()
            .any(|repo| repo.interface == interface)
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
        advised: impl Fn(&str) -> bool,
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
        heap.set_native_traced(
            reference,
            Store {
                pool,
                runtime,
                transaction: None,
                read_only: false,
                rollback_only: false,
                entities: self.entities,
                dialect: Dialect(source.driver()),
                context_id: 0,
                identities: BTreeMap::new(),
                hydrating: Default::default(),
                audited: BTreeSet::new(),
            },
            |store, visit| {
                store.identities.values().copied().for_each(&mut *visit);
                store.hydrating.iter().map(|entry| entry.2).for_each(visit);
            },
        )?;
        heap.set_static(STORE, reference);
        repository_type(heap);
        data_access_type(heap);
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
                let advised = advised(repo.interface);
                // The repository describes mappings and method plans, not managed rows.
                heap.set_native_leaf(receiver, repo)?;
                let exposed = if advised {
                    heap.proxy(receiver)?
                } else {
                    receiver
                };
                Ok((name, exposed))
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
    entities: Entities,
    dialect: Dialect,
    context_id: u64,
    identities: BTreeMap<(&'static str, i64), Value>,
    hydrating: std::collections::VecDeque<(&'static str, i64, Value)>,
    audited: BTreeSet<(&'static str, i64)>,
}
fn store(heap: &mut Heap) -> JavaResult<&mut Store> {
    let key = heap.get_static(STORE)?;
    heap.native_mut(key)
}
fn entity_for(heap: &mut Heap, class: &str) -> JavaResult<Arc<Entity>> {
    store(heap)?
        .entities
        .get(class)
        .cloned()
        .ok_or_else(|| heap.throw("java.lang.VerifyError"))
}
fn database_error(heap: &mut Heap, err: impl std::fmt::Display) -> Thrown {
    heap.throw_with_message(RESOURCE_FAILURE, &err.to_string())
}

fn statement_error(heap: &mut Heap, err: &sqlx::Error) -> Thrown {
    let Some(error) = err.as_database_error() else {
        return database_error(heap, err);
    };
    if matches!(
        error.kind(),
        ErrorKind::UniqueViolation
            | ErrorKind::ForeignKeyViolation
            | ErrorKind::NotNullViolation
            | ErrorKind::CheckViolation
    ) || error
        .try_downcast_ref::<sqlx::postgres::PgDatabaseError>()
        .is_some_and(|error| error.code().starts_with("22") || error.code().starts_with("23"))
    {
        // Keep the driver's constraint detail, which callers can inspect via Throwable.getMessage().
        heap.throw_with_message(INTEGRITY, error.message())
    } else {
        database_error(heap, err)
    }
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
            state.context_id = state.context_id.wrapping_add(1);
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
    if store(heap)?.transaction.is_none() {
        return Err(heap.throw("java.lang.IllegalStateException"));
    }
    let flush = if commit && !store(heap)?.read_only && !store(heap)?.rollback_only {
        flush_audited(heap).and_then(|()| graph::flush(heap))
    } else {
        Ok(())
    };
    let state = store(heap)?;
    let Some(tx) = state.transaction.take() else {
        return Err(heap.throw("java.lang.IllegalStateException"));
    };
    state.identities.clear();
    state.hydrating.clear();
    state.audited.clear();
    let do_commit = commit && !state.rollback_only && flush.is_ok();
    state.read_only = false;
    state.rollback_only = false;
    let completion = state.runtime.block_on(tx.finish(do_commit));
    flush.and_then(|()| completion.map_err(|err| database_error(heap, err)))
}

fn remember_entity(heap: &mut Heap, entity: &Entity, id: i64, bean: Value) -> JavaResult<()> {
    let state = store(heap)?;
    state.identities.insert((entity.class, id), bean);
    if state.transaction.is_some() && !state.read_only && entity.audit.active() {
        state.audited.insert((entity.class, id));
    }
    Ok(())
}

fn flush_audited(heap: &mut Heap) -> JavaResult<()> {
    let tracked = std::mem::take(&mut store(heap)?.audited);
    for (class, id) in tracked {
        let entity = entity_for(heap, class)?;
        let Some(bean) = store(heap)?.identities.get(&(class, id)).copied() else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let key = entity.bound_id(heap, id)?;
        if has_audited_changes(heap, &entity, bean, &key)? {
            entity.audit.touch(heap, bean, false)?;
            let values = entity
                .fields
                .iter()
                .filter(|column| column.field != entity.id)
                .map(|column| column_sql(heap, column, bean))
                .collect::<JavaResult<Vec<_>>>()?;
            update_identity(heap, &entity, &key, values)?;
        }
    }
    Ok(())
}

enum DbRow {
    H2(SqliteRow),
    Postgres(PgRow),
}

impl DbRow {
    fn named(&self, name: &str, number: bool) -> Result<SqlValue, String> {
        match self {
            Self::H2(row) if number => row
                .try_get::<Option<i64>, _>(name)
                .map(|value| value.map_or(SqlValue::Null, SqlValue::I64))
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

    fn identity(&self) -> Result<i64, String> {
        match self {
            Self::H2(row) => row.try_get(0).map_err(|e| e.to_string()),
            Self::Postgres(row) => SqlValue::from_column(row, 0)
                .map_err(|e| e.to_string())?
                .as_i64()
                .ok_or_else(|| "generated identity must be an integer column".to_owned()),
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
                            SqlValue::I32(i) => query.bind(i),
                            SqlValue::I64(i) => query.bind(i),
                            SqlValue::Text(s) => query.bind(s),
                            SqlValue::Date(d) => query.bind(d.to_string()),
                            SqlValue::TimestampTz(time) => query
                                .bind(time.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)),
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
        .map_err(|err| statement_error(heap, &err))
}

fn host_sql(heap: &mut Heap, value: Value) -> JavaResult<SqlValue> {
    match heap.boxed_value(value).unwrap_or(value) {
        Value::Int(i) => Ok(SqlValue::I32(i)),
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

fn save_graph(heap: &mut Heap, entity: &Entity, bean: Value) -> JavaResult {
    if !heap.is_instance(bean, entity.class) || entity.has_read_only_association() {
        return Err(crate::argument(
            heap,
            "unsupported entity in association save",
        ));
    }
    let id_value = heap.app_read_field(entity.id, Some(bean))?;
    let mut key = host_sql(heap, id_value)?;
    let new = key.is_null();
    let changed = if entity.audit.active() && !new {
        has_audited_changes(heap, entity, bean, &key)?
    } else {
        true
    };
    if changed {
        entity.audit.touch(heap, bean, new)?;
    }
    let mut values = Vec::new();
    for column in &entity.fields {
        if column.field != entity.id || entity.insert_sql.is_none() {
            values.push(column_sql(heap, column, bean)?);
        }
    }
    if let Some(insert) = &entity.insert_sql {
        if new {
            let records = rows(heap, insert, values, false)?;
            let [row] = records.as_slice() else {
                return Err(database_error(
                    heap,
                    "insert did not return one generated id",
                ));
            };
            let id = row.identity().map_err(|e| database_error(heap, e))?;
            let boxed = entity.key_value(heap, id)?;
            heap.app_write_field(entity.id, Some(bean), boxed)?;
            key = entity.bound_id(heap, id)?;
        } else if changed {
            update_identity(heap, entity, &key, values)?;
        }
    } else {
        if new {
            return Err(crate::argument(heap, "An assigned id is required"));
        }
        rows(heap, &entity.save_sql, values, true)?;
    }
    let id = key
        .as_i64()
        .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
    remember_entity(heap, entity, id, bean)?;
    graph::save_collections(heap, entity, bean, key, true)?;
    Ok(bean)
}

fn column_sql(heap: &mut Heap, column: &Column, bean: Value) -> JavaResult<SqlValue> {
    let field = column.field;
    let value = column.path.read(heap, bean, field)?;
    if value == Value::Null {
        if !column.nullable {
            return Err(database_error(
                heap,
                format!("null value for non-null join column {}", column.name),
            ));
        }
        return Ok(SqlValue::Null);
    }
    if let Some(target) = column.reference {
        let target = entity_for(heap, target)?;
        let id = heap.app_read_field(target.id, Some(value))?;
        if id == Value::Null {
            return Err(database_error(
                heap,
                "transient ManyToOne target without cascade",
            ));
        }
        return host_sql(heap, id);
    }
    match field.descriptor {
        DATE => {
            let text = ultrafast_jdk::time::date_text(heap, value, &[])?;
            let Some(units) = heap.string_units(text) else {
                return Err(heap.throw("java.lang.VerifyError"));
            };
            let text = String::from_utf16(units).map_err(|err| database_error(heap, err))?;
            Ok(SqlValue::Date(
                text.parse().map_err(|err| database_error(heap, err))?,
            ))
        }
        INSTANT => auditing::bind(heap, value),
        _ => host_sql(heap, value),
    }
}

fn has_audited_changes(
    heap: &mut Heap,
    entity: &Entity,
    bean: Value,
    key: &SqlValue,
) -> JavaResult<bool> {
    let persisted = rows(heap, &entity.find_sql, vec![key.clone()], false)?;
    let [row] = persisted.as_slice() else {
        return Err(database_error(
            heap,
            "assigned IDENTITY entity no longer exists",
        ));
    };
    let prior = entity
        .row(row)
        .map_err(|error| database_error(heap, error))?;
    for (column, old) in entity.fields.iter().zip(&prior) {
        if !auditing::column_eq(old, &column_sql(heap, column, bean)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn update_identity(
    heap: &mut Heap,
    entity: &Entity,
    key: &SqlValue,
    mut values: Vec<SqlValue>,
) -> JavaResult<()> {
    values.push(key.clone());
    if rows(heap, &entity.save_sql, values, false)?.len() != 1 {
        return Err(database_error(
            heap,
            "assigned IDENTITY entity no longer exists",
        ));
    }
    Ok(())
}

fn save_associations(heap: &mut Heap, entity: &Entity, bean: Value) -> JavaResult {
    if store(heap)?.read_only {
        return Err(database_error(
            heap,
            "cannot save an association graph in a read-only transaction",
        ));
    }
    let owns = begin(heap, false)?;
    let saved = save_graph(heap, entity, bean);
    if owns {
        let completion = finish(heap, saved.is_ok());
        saved.and_then(|value| completion.map(|()| value))
    } else if saved.is_err() {
        rollback_only(heap)?;
        saved
    } else {
        saved
    }
}

fn page_request(heap: &mut Heap, pageable: Value) -> JavaResult<Pageable> {
    let Value::Int(index) = crate::page_number(heap, pageable, &[])? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Value::Int(size) = crate::page_size(heap, pageable, &[])? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    Pageable::new(i64::from(index), i64::from(size)).map_err(|e| database_error(heap, e))
}

fn invoke(
    heap: &mut Heap,
    method: MemberId<'static>,
    receiver: Value,
    args: &[Value],
) -> JavaResult {
    let standalone = store(heap)?.transaction.is_none();
    let result = invoke_repository(heap, method, receiver, args)
        .and_then(|value| graph::drain(heap).map(|()| value));
    let state = store(heap)?;
    if result.is_err() {
        state.hydrating.clear();
    }
    if standalone {
        state.identities.clear();
    }
    result
}

fn invoke_repository(
    heap: &mut Heap,
    method: MemberId<'static>,
    receiver: Value,
    args: &[Value],
) -> JavaResult {
    let repo = Arc::clone(heap.native_mut::<Arc<Repository>>(receiver)?);
    let entity = &repo.entity;
    let method_plan = repo
        .methods
        .iter()
        .find(|(id, _)| *id == method)
        .map(|(_, plan)| plan);
    if method == FIND || matches!(method_plan, Some(Method::ById)) {
        let [id] = *args else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        let key = host_sql(heap, id)?;
        if key.is_null() {
            return Err(crate::argument(heap, "The given id must not be null"));
        }
        let result = entity.load(heap, key)?;
        return ultrafast_jdk::optional::of_nullable(heap, &[result]);
    }
    if method == SAVE || matches!(method_plan, Some(Method::Save)) {
        let [bean] = *args else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        if !heap.is_instance(bean, entity.class) {
            return Err(crate::argument(heap, "Entity must not be null"));
        }
        if !entity.collections.is_empty()
            || entity.fields.iter().any(|f| {
                f.reference.is_some()
                    || !f.path.is_root()
                    || matches!(f.field.descriptor, DATE | INSTANT)
            })
        {
            return save_associations(heap, entity, bean);
        }
        let mut values = Vec::new();
        let mut id_value = SqlValue::Null;
        for column in &entity.fields {
            let field = column.field;
            let value = heap.app_read_field(field, Some(bean))?;
            let value = host_sql(heap, value)?;
            if field == entity.id {
                id_value = value.clone();
                if entity.insert_sql.is_some() {
                    continue;
                }
            }
            values.push(value);
        }
        if let Some(sql) = &entity.insert_sql {
            if store(heap)?.read_only {
                return Err(database_error(
                    heap,
                    "cannot save an IDENTITY entity in a read-only transaction",
                ));
            }
            if id_value.is_null() {
                let records = rows(heap, sql, values, false)?;
                let [row] = records.as_slice() else {
                    return Err(database_error(
                        heap,
                        "insert did not return one generated id",
                    ));
                };
                let id = row.identity().map_err(|e| database_error(heap, e))?;
                let key = entity.key_value(heap, id)?;
                heap.app_write_field(entity.id, Some(bean), key)?;
                let state = store(heap)?;
                if state.transaction.is_some() {
                    state.identities.insert((entity.class, id), bean);
                }
                return Ok(bean);
            }
            values.push(id_value);
            let records = rows(heap, &entity.save_sql, values, false)?;
            let [row] = records.as_slice() else {
                return Err(database_error(
                    heap,
                    "assigned IDENTITY entity no longer exists",
                ));
            };
            let fields = entity.row(row).map_err(|e| database_error(heap, e))?;
            return entity.hydrate(heap, &fields, true);
        }
        if id_value.is_null() {
            return Err(crate::argument(heap, "An assigned id is required"));
        }
        if !store(heap)?.read_only {
            rows(heap, &entity.save_sql, values.clone(), true)?;
        }
        return entity.hydrate(heap, &values, true);
    }
    let Some(plan) = method_plan else {
        return Err(heap.throw("java.lang.AbstractMethodError"));
    };
    match plan {
        Method::ById | Method::Save => Err(heap.throw("java.lang.VerifyError")),
        Method::Derived(query) => query.invoke(heap, entity, args),
        Method::All | Method::EntityList(_) => {
            let sql = match plan {
                Method::EntityList(statement) => &statement.sql,
                _ => &entity.find_all_sql,
            };
            let data = rows(heap, sql, Vec::new(), false)?;
            let result = crate::page::new_list(heap)?;
            for row in &data {
                let value = entity.hydrate_row(heap, row)?;
                heap.invoke_virtual(result, "add(java.lang.Object)", &[value])?;
            }
            Ok(result)
        }
        Method::AllPaged => {
            let [pageable] = *args else {
                return Err(heap.throw("java.lang.VerifyError"));
            };
            let dialect = store(heap)?.dialect;
            let count = format!("SELECT count(*) FROM {}", dialect.identifier(entity.table));
            queries::page(
                heap,
                entity,
                (&entity.find_all_sql, &count),
                Vec::new(),
                pageable,
                "",
            )
        }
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
            if !crate::page::sort(heap, pageable)?.is_empty() {
                return Err(database_error(
                    heap,
                    "requested sort is unsupported by this derived LIKE query",
                ));
            }
            let page = page_request(heap, pageable)?;
            let prefix = host_sql(heap, prefix)?;
            let query = plan
                .bind(&[derived::Argument::Scalar(prefix)], Some(page))
                .map_err(|e| database_error(heap, e))?;
            let data = rows(heap, &query.sql, query.args.clone(), false)?;
            let mut content = Vec::new();
            for row in &data {
                content.push(entity.hydrate_row(heap, row)?);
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
