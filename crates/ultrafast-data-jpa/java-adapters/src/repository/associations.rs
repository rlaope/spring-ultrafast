//! Compile field-access relation edges without recursively embedding target plans.

use super::*;
use ultrafast_orm::relationship::{self, Relationship};

pub(super) const ONE_MANY: &str = "jakarta.persistence.OneToMany";
pub(super) const MANY_ONE: &str = "jakarta.persistence.ManyToOne";
pub(super) const MANY_MANY: &str = "jakarta.persistence.ManyToMany";
const JOIN: &str = "jakarta.persistence.JoinColumn";
const TABLE_JOIN: &str = "jakarta.persistence.JoinTable";
const ORDER: &str = "jakarta.persistence.OrderBy";
const LIST: &str = "Ljava/util/List;";

#[derive(Clone, Copy, Default)]
pub(super) struct Cascades {
    pub all: bool,
    pub persist: bool,
    pub remove: bool,
}

#[derive(Clone, Copy)]
enum Mapping {
    Owned(Relationship<'static>),
    MappedBy(&'static str),
}

#[derive(Clone)]
pub(super) struct Collection {
    pub field: MemberId<'static>,
    pub path: embedded::Path,
    pub final_field: bool,
    pub target: &'static str,
    pub eager: bool,
    pub cascade: Cascades,
    tag: AnnotationSite,
    order: Option<AnnotationSite>,
    mapping: Mapping,
}

impl Collection {
    pub fn read_only(&self) -> bool {
        matches!(self.mapping, Mapping::Owned(Relationship::JoinTable { .. }))
            && !self.cascade.persist
            && !self.cascade.remove
    }

    pub fn owned(&self) -> Option<Relationship<'static>> {
        match self.mapping {
            Mapping::Owned(key) => Some(key),
            Mapping::MappedBy(_) => None,
        }
    }

    pub fn relationship<'a>(
        &self,
        owner: &Entity,
        target: &'a Entity,
    ) -> Result<Relationship<'a>, String> {
        let Mapping::MappedBy(inverse) = self.mapping else {
            return self
                .owned()
                .ok_or_else(|| unsupported(self.tag, "missing owning relationship"));
        };
        if self.tag.name == ONE_MANY {
            if let Some(field) = target.fields.iter().find(|field| {
                field.path.is_root()
                    && field.field.name == inverse
                    && field.reference == Some(owner.class)
            }) {
                return Ok(Relationship::ForeignKey(&field.name));
            }
        } else if let Some(Relationship::JoinTable {
            table,
            owner: right,
            target: left,
        }) = target
            .collections
            .iter()
            .find(|relation| {
                relation.tag.name == MANY_MANY
                    && relation.field.name == inverse
                    && relation.path.is_root()
                    && relation.target == owner.class
            })
            .and_then(Collection::owned)
        {
            return Ok(Relationship::JoinTable {
                table,
                owner: left,
                target: right,
            });
        }
        Err(unsupported(
            self.tag,
            "mappedBy must name the target's owning relationship",
        ))
    }

    pub fn select(
        &self,
        owner: &Entity,
        target: &Entity,
        dialect: Dialect,
    ) -> Result<String, String> {
        let relationship = self.relationship(owner, target)?;
        let sort = self
            .order
            .map(|order| order_by(order, target))
            .transpose()?;
        let columns = target
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>();
        if let Some(Relationship::ForeignKey(fk)) = self.owned()
            && (columns.contains(&fk) || target.has_read_only_association())
        {
            return Err(unsupported(
                self.tag,
                "a cascade target cannot map its parent's key or contain a read-only join table",
            ));
        }
        let marker = ultrafast_data_jpa::dialect::Binds::new(dialect).marker(0);
        relationship::select(
            target.table,
            &columns,
            target.id_column(),
            relationship,
            &marker,
            sort,
            dialect,
        )
        .map_err(|e| unsupported(self.tag, &e.to_string()))
    }
}

fn unsupported(tag: AnnotationSite, detail: &str) -> String {
    ultrafast_data_jpa::jpql::diagnostic_for(
        "UF0202",
        tag.name,
        &format!("{}: {detail}", tag.name),
        tag.file,
        tag.line,
    )
}

// Nested annotation enum symbols use JVMS field ids; accept the same attributed
// enum in the detached classfile-value spelling as well.
fn default_foreign_key(value: &AnnotationValue) -> bool {
    let AnnotationValue::Annotation("jakarta.persistence.ForeignKey", args) = value else {
        return false;
    };
    args.iter().all(|(key, value)| match (*key, value) {
        ("name" | "foreignKeyDefinition" | "options", AnnotationValue::Constant("STRING", "")) => {
            true
        }
        ("value", AnnotationValue::Enum(mode)) => matches!(
            *mode,
            "jakarta.persistence.ConstraintMode.PROVIDER_DEFAULT"
                | "jakarta.persistence.ConstraintMode#PROVIDER_DEFAULT"
        ),
        _ => false,
    })
}

fn join_column(
    tag: AnnotationSite,
    arguments: &[(&str, AnnotationValue)],
    target_id: Option<&str>,
) -> Result<(&'static str, bool), String> {
    let mut name = None;
    let mut nullable = true;
    for (key, value) in arguments {
        match (*key, value) {
            ("name", AnnotationValue::Constant("STRING", s)) if sql_ident(s) => name = Some(*s),
            (
                "columnDefinition" | "table" | "referencedColumnName" | "options" | "comment",
                AnnotationValue::Constant("STRING", ""),
            )
            | ("insertable" | "updatable", AnnotationValue::Constant("BOOLEAN", "true"))
            | ("unique", AnnotationValue::Constant("BOOLEAN", "false"))
            | ("check", AnnotationValue::Array([])) => {}
            ("referencedColumnName", AnnotationValue::Constant("STRING", id))
                if target_id == Some(*id) => {}
            ("nullable", AnnotationValue::Constant("BOOLEAN", "true")) => {}
            ("nullable", AnnotationValue::Constant("BOOLEAN", "false")) if target_id.is_some() => {
                nullable = false
            }
            ("foreignKey", value) if default_foreign_key(value) => {}
            _ => {
                return Err(unsupported(
                    tag,
                    &format!("unsupported join-column option {key} ({value:?})"),
                ));
            }
        }
    }
    name.map(|name| (name, nullable))
        .ok_or_else(|| unsupported(tag, "requires an explicit simple join-column name"))
}

fn join_table(
    tag: AnnotationSite,
    owner_id: &str,
    target_id: &str,
) -> Result<Relationship<'static>, String> {
    let (mut name, mut owner, mut target) = (None, None, None);
    for (key, value) in tag.arguments {
        match (*key, value) {
            ("name", AnnotationValue::Constant("STRING", s)) if sql_ident(s) => name = Some(*s),
            (
                "joinColumns" | "inverseJoinColumns",
                AnnotationValue::Array([AnnotationValue::Annotation(JOIN, args)])
                | AnnotationValue::Annotation(JOIN, args),
            ) => {
                let id = if *key == "joinColumns" {
                    owner_id
                } else {
                    target_id
                };
                let (column, _) = join_column(tag, args, Some(id))?;
                if *key == "joinColumns" {
                    owner = Some(column)
                } else {
                    target = Some(column)
                }
            }
            (
                "schema" | "catalog" | "options" | "comment",
                AnnotationValue::Constant("STRING", ""),
            )
            | ("check" | "indexes" | "uniqueConstraints", AnnotationValue::Array([])) => {}
            ("foreignKey" | "inverseForeignKey", value) if default_foreign_key(value) => {}
            _ => {
                return Err(unsupported(
                    tag,
                    &format!("unsupported join-table option {key}"),
                ));
            }
        }
    }
    match (name, owner, target) {
        (Some(table), Some(owner), Some(target)) if owner != target => {
            Ok(Relationship::JoinTable {
                table,
                owner,
                target,
            })
        }
        _ => Err(unsupported(
            tag,
            "requires a named table with two distinct single-column keys",
        )),
    }
}

fn options(tag: AnnotationSite) -> Result<(bool, Cascades, &'static str), String> {
    fn enum_id<'a>(value: &'a str, class: &str) -> Option<&'a str> {
        let name = value.strip_prefix(class)?;
        name.strip_prefix('.').or_else(|| name.strip_prefix('#'))
    }

    let mut eager = tag.name == MANY_ONE;
    let mut cascades = Cascades::default();
    let mut mapped_by = "";
    for (key, value) in tag.arguments {
        match (*key, value) {
            ("fetch", AnnotationValue::Enum(e)) => {
                eager = match enum_id(e, "jakarta.persistence.FetchType") {
                    Some("EAGER") => true,
                    Some("LAZY") if tag.name != MANY_ONE => false,
                    _ => return Err(unsupported(tag, "unsupported association fetch mode")),
                };
            }
            ("cascade", value) => {
                let values = match value {
                    AnnotationValue::Array(values) => *values,
                    AnnotationValue::Enum(_) => std::slice::from_ref(value),
                    _ => return Err(unsupported(tag, "expected attributed cascade enums")),
                };
                for value in values {
                    match value {
                        AnnotationValue::Enum(e) => {
                            match enum_id(e, "jakarta.persistence.CascadeType") {
                                Some("ALL") if tag.name == ONE_MANY => cascades.all = true,
                                Some("PERSIST") if tag.name != MANY_ONE => cascades.persist = true,
                                Some("REMOVE") if tag.name == ONE_MANY => cascades.remove = true,
                                _ => {
                                    return Err(unsupported(
                                        tag,
                                        "unsupported association cascade",
                                    ));
                                }
                            }
                        }
                        _ => return Err(unsupported(tag, "expected attributed cascade enums")),
                    }
                }
            }
            ("mappedBy", AnnotationValue::Constant("STRING", property)) => mapped_by = property,
            ("orphanRemoval", AnnotationValue::Constant("BOOLEAN", "false"))
            | ("optional", AnnotationValue::Constant("BOOLEAN", "true"))
            | ("targetEntity", AnnotationValue::Class("void")) => {}
            _ => {
                return Err(unsupported(
                    tag,
                    &format!("unsupported association option {key}"),
                ));
            }
        }
    }
    Ok((eager, cascades, mapped_by))
}

fn target<'a>(
    context: &EntityPlanner<'a>,
    tag: AnnotationSite,
    descriptor: &str,
) -> Result<&'a ClassMetadata, String> {
    let binary = descriptor
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .map(|s| s.replace('/', "."));
    context
        .metadata
        .classes
        .iter()
        .find(|c| {
            Some(c.binary_name) == binary.as_deref() && matches!(c.origin, Origin::Source { .. })
        })
        .ok_or_else(|| {
            unsupported(
                tag,
                "association target requires a concrete translated type",
            )
        })
}

fn key_column(class: &ClassMetadata, context: &mut EntityPlanner<'_>) -> Result<String, String> {
    let mut id = None;
    for declaring in mapped_hierarchy(class, context.metadata, context.consumed)? {
        for field in declaring.fields {
            if site(field.annotations, ID).is_some() && id.replace(field).is_some() {
                return Err(at(class.origin, "translated entity requires one @Id"));
            }
        }
    }
    column_name(id.ok_or_else(|| at(class.origin, "translated entity requires one @Id"))?)
}

pub(super) fn parse(
    owner: &ClassMetadata,
    field: &FieldMetadata,
    context: &mut EntityPlanner<'_>,
) -> Result<Option<Association>, String> {
    let tags = [ONE_MANY, MANY_ONE, MANY_MANY]
        .into_iter()
        .filter_map(|name| site(field.annotations, name))
        .collect::<Vec<_>>();
    let [tag] = tags.as_slice() else {
        if tags.is_empty() {
            if let Some(tag) = [JOIN, TABLE_JOIN, ORDER]
                .into_iter()
                .find_map(|name| site(field.annotations, name))
            {
                return Err(unsupported(
                    tag,
                    "association field annotation has no corresponding relationship",
                ));
            }
            return Ok(None);
        }
        return Err(unsupported(
            tags[0],
            "more than one relationship on a field",
        ));
    };
    let tag = *tag;
    let (eager, cascade, mapped_by) = options(tag)?;
    if let Some(column) = site(field.annotations, COLUMN) {
        return Err(unsupported(
            column,
            "column and association on the same field",
        ));
    }
    let join = site(field.annotations, JOIN);
    let table = site(field.annotations, TABLE_JOIN);
    let order = site(field.annotations, ORDER);
    let final_field = field.modifiers & 0x0010 != 0;
    let result = if tag.name == MANY_ONE {
        if table.is_some() || order.is_some() || final_field || !mapped_by.is_empty() {
            return Err(unsupported(
                tag,
                "ManyToOne requires a writable field and plain JoinColumn",
            ));
        }
        let join = join.ok_or_else(|| unsupported(tag, "requires an explicit JoinColumn"))?;
        let target = target(context, tag, field.id.descriptor)?;
        let (name, nullable) =
            join_column(join, join.arguments, Some(&key_column(target, context)?))?;
        Association::Column(Column {
            field: field.id,
            path: Default::default(),
            name: name.into(),
            nullable,
            reference: Some(target.name),
        })
    } else {
        let prefix = match field.id.descriptor {
            "Ljava/util/Set;" => "Ljava/util/Set<",
            LIST if tag.name == ONE_MANY && eager && cascade.all => "Ljava/util/List<",
            _ => {
                return Err(unsupported(
                    tag,
                    "bounded association requires Set<Entity> or an eager OneToMany List<Entity>",
                ));
            }
        };
        if final_field && !eager {
            return Err(unsupported(
                tag,
                "lazy associations require writable fields",
            ));
        }
        let signature = field
            .generic_signature
            .and_then(|s| s.strip_prefix(prefix))
            .and_then(|s| s.strip_suffix(">;"))
            .ok_or_else(|| unsupported(tag, "collection needs a concrete association target"))?;
        let target = target(context, tag, signature)?;
        let mapping = match (tag.name, join, table, mapped_by) {
            (ONE_MANY, Some(join), None, "")
                if eager && cascade.all && !cascade.persist && !cascade.remove =>
            {
                Mapping::Owned(Relationship::ForeignKey(
                    join_column(join, join.arguments, None)?.0,
                ))
            }
            (MANY_MANY, None, Some(table), "") if eager => Mapping::Owned(join_table(
                table,
                &key_column(owner, context)?,
                &key_column(target, context)?,
            )?),
            (ONE_MANY, None, Some(table), "")
                if !eager && cascade.remove && !cascade.persist && !cascade.all =>
            {
                Mapping::Owned(join_table(
                    table,
                    &key_column(owner, context)?,
                    &key_column(target, context)?,
                )?)
            }
            (MANY_MANY | ONE_MANY, None, None, property)
                if !property.is_empty()
                    && !eager
                    && !cascade.all
                    && (tag.name == ONE_MANY || (!cascade.persist && !cascade.remove)) =>
            {
                Mapping::MappedBy(property)
            }
            _ => {
                return Err(unsupported(
                    tag,
                    "unsupported association ownership, fetch or cascade combination",
                ));
            }
        };
        Association::Collection(Collection {
            field: field.id,
            path: Default::default(),
            final_field,
            target: target.name,
            eager,
            cascade,
            tag,
            order,
            mapping,
        })
    };
    for used in [Some(tag), join, table, order].into_iter().flatten() {
        context.consumed.insert((used.target, used.name));
    }
    Ok(Some(result))
}

fn order_by(tag: AnnotationSite, child: &Entity) -> Result<(&str, bool), String> {
    let expression = match tag.arguments {
        [] | [("value", AnnotationValue::Constant("STRING", ""))] => {
            return Ok((child.id_column(), false));
        }
        [("value", AnnotationValue::Constant("STRING", text))] => *text,
        _ => {
            return Err(unsupported(
                tag,
                "requires a single declared target property",
            ));
        }
    };
    let mut parts = expression.split_ascii_whitespace();
    let property = parts.next().unwrap_or("");
    let descending = match parts.next() {
        None => false,
        Some(s) if s.eq_ignore_ascii_case("ASC") => false,
        Some(s) if s.eq_ignore_ascii_case("DESC") => true,
        _ => {
            return Err(unsupported(
                tag,
                "expected ASC or DESC for association property",
            ));
        }
    };
    if parts.next().is_some() {
        return Err(unsupported(
            tag,
            "supports only one association order property",
        ));
    }
    let column = child
        .fields
        .iter()
        .find(|f| f.field.name == property && f.reference.is_none())
        .ok_or_else(|| unsupported(tag, "association order property is not a mapped scalar"))?;
    Ok((&column.name, descending))
}

pub(super) enum Association {
    Column(Column),
    Collection(Collection),
}

pub(super) fn read_collection(heap: &mut Heap, set: Value) -> JavaResult<Vec<Value>> {
    if set == Value::Null {
        return Ok(Vec::new());
    }
    let iterator = heap.invoke_virtual(set, "iterator()", &[])?;
    let mut values = Vec::new();
    loop {
        match heap.invoke_virtual(iterator, "hasNext()", &[])? {
            Value::Boolean(true) => values.push(heap.invoke_virtual(iterator, "next()", &[])?),
            Value::Boolean(false) => return Ok(values),
            _ => return Err(heap.throw("java.lang.VerifyError")),
        }
    }
}

pub(super) fn materialize(heap: &mut Heap, target: Value, values: Vec<Value>) -> JavaResult<()> {
    for value in values {
        heap.invoke_virtual(target, "add(java.lang.Object)", &[value])?;
    }
    Ok(())
}

pub(super) fn set(heap: &mut Heap) -> JavaResult {
    ultrafast_jdk::hash::linked_set_type(heap);
    let set = heap.object("java.util.LinkedHashSet", &[]);
    ultrafast_jdk::hash::initialize_set(heap, set, &[])?;
    Ok(set)
}

pub(super) fn populate(
    heap: &mut Heap,
    bean: Value,
    collection: &Collection,
    values: Vec<Value>,
) -> JavaResult<()> {
    let target = if collection.final_field {
        let target = heap.app_read_field(collection.field, Some(bean))?;
        if target == Value::Null || !read_collection(heap, target)?.is_empty() {
            return Err(database_error(
                heap,
                "final JPA association requires an initially empty collection",
            ));
        }
        target
    } else {
        let target = if collection.field.descriptor == LIST {
            crate::page::new_list(heap)?
        } else {
            set(heap)?
        };
        heap.app_write_field(collection.field, Some(bean), target)?;
        target
    };
    materialize(heap, target, values)
}
