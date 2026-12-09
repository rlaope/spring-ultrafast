//! Flatten field-access components for SQL; keep the original Java objects on the heap.
use super::{
    AnnotationValue, Association, COLUMN, ClassMetadata, Collection, Column, DATE, EntityPlanner,
    FieldMetadata, GENERATED, Heap, ID, JavaResult, MemberId, Origin, TEXT, Value, associations,
    at, column_name, site, source,
};

const EMBEDDED: &str = "jakarta.persistence.Embedded";
const EMBEDDABLE: &str = "jakarta.persistence.Embeddable";
const TRANSIENT: &str = "jakarta.persistence.Transient";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Path(Vec<(MemberId<'static>, &'static str)>);

impl Path {
    pub(super) fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn property(&self, leaf: &str) -> String {
        let mut name = String::new();
        for (field, _) in &self.0 {
            name.push_str(field.name);
            name.push('.');
        }
        name.push_str(leaf);
        name
    }

    pub(super) fn prefixes(&self) -> Vec<(String, &'static str, Path)> {
        let mut name = String::new();
        self.0
            .iter()
            .enumerate()
            .map(|(i, (member, _))| {
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(member.name);
                (
                    name.clone(),
                    member.descriptor,
                    Path(self.0[i + 1..].to_vec()),
                )
            })
            .collect()
    }

    pub(super) fn owner(&self, heap: &mut Heap, mut bean: Value, create: bool) -> JavaResult {
        for (part, class) in &self.0 {
            let mut child = heap.app_read_field(*part, Some(bean))?;
            if child == Value::Null {
                if !create {
                    return Ok(Value::Null);
                }
                child = heap.app_construct(class, "()V", &[])?;
                heap.app_write_field(*part, Some(bean), child)?;
            }
            bean = child;
        }
        Ok(bean)
    }

    pub(super) fn read(
        &self,
        heap: &mut Heap,
        mut bean: Value,
        field: MemberId<'static>,
    ) -> JavaResult {
        for (part, _) in &self.0 {
            if bean == Value::Null {
                return Ok(Value::Null);
            }
            bean = heap.app_read_field(*part, Some(bean))?;
        }
        if bean == Value::Null {
            Ok(Value::Null)
        } else {
            heap.app_read_field(field, Some(bean))
        }
    }
}

pub(super) fn skip(field: &FieldMetadata, context: &mut EntityPlanner<'_>) -> Result<bool, String> {
    if let Some(transient) = site(field.annotations, TRANSIENT) {
        if !transient.arguments.is_empty()
            || field.annotations.iter().any(|other| {
                other.name != TRANSIENT && other.name.starts_with("jakarta.persistence.")
            })
        {
            return Err(at(
                source(transient),
                "unsupported combination with @Transient",
            ));
        }
        context.consumed.insert((transient.target, transient.name));
        return Ok(true);
    }
    Ok(field.modifiers & (0x0008 | 0x0080) != 0)
}

pub(super) fn plan(
    owner: &ClassMetadata,
    field: &FieldMetadata,
    columns: &mut Vec<Column>,
    collections: &mut Vec<Collection>,
    context: &mut EntityPlanner<'_>,
) -> Result<bool, String> {
    flatten(
        owner,
        field,
        &Path::default(),
        columns,
        collections,
        context,
    )
}

fn flatten(
    owner: &ClassMetadata,
    field: &FieldMetadata,
    parent: &Path,
    columns: &mut Vec<Column>,
    collections: &mut Vec<Collection>,
    context: &mut EntityPlanner<'_>,
) -> Result<bool, String> {
    let Some(tag) = site(field.annotations, EMBEDDED) else {
        return Ok(false);
    };
    if !tag.arguments.is_empty()
        || field.modifiers & 0x0010 != 0
        || field
            .annotations
            .iter()
            .any(|other| other.name != EMBEDDED && other.name.starts_with("jakarta.persistence."))
    {
        return Err(at(
            source(tag),
            "translated @Embedded requires a writable, unoverridden component",
        ));
    }
    let binary = field
        .id
        .descriptor
        .strip_prefix('L')
        .and_then(|descriptor| descriptor.strip_suffix(';'))
        .map(|name| name.replace('/', "."));
    let class = context
        .metadata
        .classes
        .iter()
        .find(|class| {
            Some(class.binary_name) == binary.as_deref()
                && matches!(class.origin, Origin::Source { .. })
        })
        .ok_or_else(|| {
            at(
                source(tag),
                "@Embedded target must be a translated @Embeddable",
            )
        })?;
    let component = site(class.annotations, EMBEDDABLE)
        .ok_or_else(|| at(source(tag), "@Embedded target must declare @Embeddable"))?;
    if component
        .arguments
        .iter()
        .any(|arg| !matches!(arg, ("value", AnnotationValue::Class("void"))))
        || class.enclosing.is_some()
        || class.modifiers & (0x0200 | 0x0400) != 0
        || class
            .superclass
            .is_some_and(|name| name != "java.lang.Object")
        || !class.methods.iter().any(|method| {
            method.id.name == "<init>" && method.id.descriptor == "()V" && method.modifiers & 2 == 0
        })
        || parent.0.iter().any(|(_, name)| *name == class.name)
    {
        return Err(at(
            source(component),
            "translated embeddable needs acyclic field access and a non-private no-argument constructor",
        ));
    }
    let mut path = parent.clone();
    path.0.push((field.id, class.name));
    let initial_columns = columns.len();
    for leaf in class.fields {
        if skip(leaf, context)? || flatten(owner, leaf, &path, columns, collections, context)? {
            continue;
        }
        if site(leaf.annotations, ID).is_some() || site(leaf.annotations, GENERATED).is_some() {
            return Err(at(
                leaf.origin,
                "translated embeddable cannot declare an id",
            ));
        }
        match associations::parse(owner, leaf, context)? {
            Some(Association::Column(mut column)) => {
                column.path = path.clone();
                columns.push(column);
            }
            Some(Association::Collection(mut collection)) => {
                collection.path = path.clone();
                collections.push(collection);
            }
            None => {
                if leaf.modifiers & 0x0010 != 0 || !matches!(leaf.id.descriptor, TEXT | DATE) {
                    return Err(at(
                        leaf.origin,
                        "translated embedded column requires a writable String or LocalDate field",
                    ));
                }
                if let Some(column) = site(leaf.annotations, COLUMN) {
                    context.consumed.insert((column.target, column.name));
                }
                columns.push(Column {
                    field: leaf.id,
                    path: path.clone(),
                    name: column_name(leaf)?,
                    reference: None,
                    nullable: true,
                });
            }
        }
    }
    if initial_columns == columns.len() {
        return Err(at(
            source(component),
            "translated embeddable requires a mapped column",
        ));
    }
    for used in [tag, component] {
        context.consumed.insert((used.target, used.name));
    }
    Ok(true)
}

#[derive(Default)]
pub(super) struct Components {
    values: Vec<(Path, Option<Value>)>,
    writes: Vec<(Path, MemberId<'static>, Value)>,
}

impl Components {
    pub(super) fn container(
        &mut self,
        heap: &mut Heap,
        root: Value,
        path: &Path,
        present: bool,
    ) -> JavaResult<Option<Value>> {
        let mut parent = Some(root);
        for length in 1..=path.0.len() {
            let parts = &path.0[..length];
            let index = self.values.iter().position(|(key, _)| key.0 == parts);
            let index = index.unwrap_or_else(|| {
                self.values.push((Path(parts.to_vec()), None));
                self.values.len() - 1
            });
            if present && self.values[index].1.is_none() {
                self.values[index].1 = Some(heap.app_construct(parts[length - 1].1, "()V", &[])?);
            }
            parent = self.values[index].1;
        }
        Ok(parent)
    }

    pub(super) fn write(
        &mut self,
        heap: &mut Heap,
        root: Value,
        path: &Path,
        field: MemberId<'static>,
        value: Value,
    ) -> JavaResult<()> {
        if path.0.is_empty() {
            return heap.app_write_field(field, Some(root), value);
        }
        self.container(heap, root, path, value != Value::Null)?;
        self.writes.push((path.clone(), field, value));
        Ok(())
    }

    pub(super) fn attach(self, heap: &mut Heap, root: Value) -> JavaResult<()> {
        let owner = |parts: &[(MemberId<'static>, &'static str)]| {
            if parts.is_empty() {
                Some(root)
            } else {
                self.values
                    .iter()
                    .find(|(path, _)| path.0 == parts)
                    .and_then(|(_, value)| *value)
            }
        };
        for (path, value) in &self.values {
            if let Some(((field, _), parents)) = path.0.split_last()
                && let Some(receiver) = owner(parents)
            {
                heap.app_write_field(*field, Some(receiver), value.unwrap_or(Value::Null))?;
            }
        }
        for (path, field, value) in self.writes {
            if let Some(receiver) = owner(&path.0) {
                heap.app_write_field(field, Some(receiver), value)?;
            }
        }
        Ok(())
    }
}
