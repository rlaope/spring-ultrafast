//! Compile bounded, eager, field-access associations from attributed JPA metadata.

use super::*;
use ultrafast_orm::relationship::{self, Relationship};

pub(super) const ONE_MANY: &str = "jakarta.persistence.OneToMany";
pub(super) const MANY_ONE: &str = "jakarta.persistence.ManyToOne";
pub(super) const MANY_MANY: &str = "jakarta.persistence.ManyToMany";
const JOIN: &str = "jakarta.persistence.JoinColumn";
const TABLE_JOIN: &str = "jakarta.persistence.JoinTable";
const ORDER: &str = "jakarta.persistence.OrderBy";
const LIST: &str = "Ljava/util/List;";

#[derive(Clone)]
pub(super) struct Collection {
    pub(super) field: MemberId<'static>,
    pub(super) path: super::embedded::Path,
    pub final_field: bool,
    pub target: Box<Entity>,
    pub select: String,
    pub foreign: Option<&'static str>,
    pub unlink: Option<String>,
    pub link: Option<String>,
}

fn unsupported(tag: AnnotationSite, detail: &str) -> String {
    at(source(tag), &format!("{}: {detail}", tag.name))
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

fn join_table(tag: AnnotationSite) -> Result<Relationship<'static>, String> {
    let (mut name, mut owner, mut target) = (None, None, None);
    for (key, value) in tag.arguments {
        match (*key, value) {
            ("name", AnnotationValue::Constant("STRING", s)) if sql_ident(s) => name = Some(*s),
            (
                "joinColumns" | "inverseJoinColumns",
                AnnotationValue::Array([AnnotationValue::Annotation(JOIN, args)])
                | AnnotationValue::Annotation(JOIN, args),
            ) => {
                let (column, _) = join_column(tag, args, None)?;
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

fn check_relation(tag: AnnotationSite) -> Result<(), String> {
    let mut eager = tag.name == MANY_ONE;
    let mut cascade_all = false;
    for (key, value) in tag.arguments {
        match (*key, value) {
            ("fetch", AnnotationValue::Enum(e)) if e.rsplit(['.', '#']).next() == Some("EAGER") => {
                eager = true
            }
            (
                "cascade",
                AnnotationValue::Array([AnnotationValue::Enum(cascade)])
                | AnnotationValue::Enum(cascade),
            ) if tag.name == ONE_MANY
                && matches!(
                    *cascade,
                    "jakarta.persistence.CascadeType.ALL" | "jakarta.persistence.CascadeType#ALL"
                ) =>
            {
                cascade_all = true
            }
            ("cascade", AnnotationValue::Array([])) if tag.name != ONE_MANY => {}
            ("mappedBy", AnnotationValue::Constant("STRING", ""))
            | ("orphanRemoval", AnnotationValue::Constant("BOOLEAN", "false"))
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
    if !eager || (tag.name == ONE_MANY && !cascade_all) {
        return Err(unsupported(
            tag,
            "requires EAGER and cascade ALL on OneToMany",
        ));
    }
    Ok(())
}

fn target(
    context: &mut EntityPlanner<'_>,
    tag: AnnotationSite,
    descriptor: &str,
) -> Result<Box<Entity>, String> {
    let binary = descriptor
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .map(|s| s.replace('/', "."));
    let class = context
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
        })?;
    if context.active.contains(class.name) {
        return Err(unsupported(
            tag,
            "cyclic eager association graphs are unsupported",
        ));
    }
    Ok(Box::new(context.plan(class, None)?))
}

pub(super) fn parse(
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
    check_relation(tag)?;
    if let Some(column) = site(field.annotations, COLUMN) {
        return Err(unsupported(
            column,
            "column and association on the same field",
        ));
    }
    let join = site(field.annotations, JOIN);
    let table = site(field.annotations, TABLE_JOIN);
    let order = site(field.annotations, ORDER);
    let result = if tag.name == MANY_ONE {
        if table.is_some() || order.is_some() || field.modifiers & 0x0010 != 0 {
            return Err(unsupported(
                tag,
                "ManyToOne requires a writable field and plain JoinColumn",
            ));
        }
        let join = join.ok_or_else(|| unsupported(tag, "requires an explicit JoinColumn"))?;
        let target = target(context, tag, field.id.descriptor)?;
        let (name, nullable) = join_column(join, join.arguments, Some(target.id_column()))?;
        Association::Column(Column {
            field: field.id,
            path: Default::default(),
            name: name.into(),
            nullable,
            reference: Some(target),
        })
    } else {
        let prefix = match field.id.descriptor {
            "Ljava/util/Set;" => "Ljava/util/Set<",
            LIST if tag.name == ONE_MANY => "Ljava/util/List<",
            _ => {
                return Err(unsupported(
                    tag,
                    "bounded association requires Set<Entity> or a OneToMany List<Entity>",
                ));
            }
        };
        let signature = field
            .generic_signature
            .and_then(|s| s.strip_prefix(prefix))
            .and_then(|s| s.strip_suffix(">;"))
            .ok_or_else(|| unsupported(tag, "collection needs a concrete association target"))?;
        let target = target(context, tag, signature)?;
        let relationship = match (tag.name, join, table) {
            (ONE_MANY, Some(join), None) => {
                Relationship::ForeignKey(join_column(join, join.arguments, None)?.0)
            }
            (MANY_MANY, None, Some(table)) => join_table(table)?,
            _ => {
                return Err(unsupported(
                    tag,
                    "expected explicit JoinColumn or JoinTable for association kind",
                ));
            }
        };
        let sort = order.map(|order| order_by(order, &target)).transpose()?;
        let columns = target
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>();
        let dialect = context.dialect;
        let marker = ultrafast_data_jpa::dialect::Binds::new(dialect).marker(0);
        let select = relationship::select(
            target.table,
            &columns,
            target.id_column(),
            relationship,
            &marker,
            sort,
            dialect,
        )
        .map_err(|e| unsupported(tag, &e.to_string()))?;
        let (foreign, unlink, link) = match relationship {
            Relationship::ForeignKey(column) => {
                if columns.contains(&column) || target.has_read_only_association() {
                    return Err(unsupported(
                        tag,
                        "a cascade target cannot map its parent's key or contain a read-only join table",
                    ));
                }
                let mut markers = ultrafast_data_jpa::dialect::Binds::new(dialect);
                let (table, column_sql, id) = (
                    dialect.identifier(target.table),
                    dialect.identifier(column),
                    dialect.identifier(target.id_column()),
                );
                let owner_marker = markers.marker(0);
                let target_marker = markers.marker(1);
                (
                    Some(column),
                    Some(format!(
                        "UPDATE {table} SET {column_sql} = NULL WHERE {column_sql} = {owner_marker} AND {id} = {target_marker}"
                    )),
                    Some(format!(
                        "UPDATE {table} SET {column_sql} = {owner_marker} WHERE {id} = {target_marker}"
                    )),
                )
            }
            Relationship::JoinTable { .. } => (None, None, None),
        };
        Association::Collection(Collection {
            field: field.id,
            path: Default::default(),
            final_field: field.modifiers & 0x0010 != 0,
            target,
            select,
            foreign,
            unlink,
            link,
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
            ultrafast_jdk::hash::linked_set_type(heap);
            let set = heap.object("java.util.LinkedHashSet", &[]);
            ultrafast_jdk::hash::initialize_set(heap, set, &[])?;
            set
        };
        heap.app_write_field(collection.field, Some(bean), target)?;
        target
    };
    for value in values {
        heap.invoke_virtual(target, "add(java.lang.Object)", &[value])?;
    }
    Ok(())
}
