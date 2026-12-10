use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use tree_sitter::Node;

use super::{
    Report,
    java::{
        self, Annotation, Decl, Program, annotation, annotations, children, has_modifier, name,
        unique,
    },
    repository, spring,
};

const FACADE_GIT: &str = "https://github.com/rlaope/spring-ultrafast.git";
// This Git baseline has the required ORM and web APIs and predates the facade package rename.
const FACADE_REV: &str = "aaa07c3a15b59e788e508d4adfc7dcecbdcbe727";

pub(super) fn manifest(facade: Option<&str>) -> String {
    let dependency = facade.map_or_else(
        || format!(r#"package = "ultrafast", git = {FACADE_GIT:?}, rev = {FACADE_REV:?}"#),
        |path| {
            format!(
                r#"package = "spring-ultrafast", path = {}"#,
                toml_string(path)
            )
        },
    );
    format!(
        r#"[package]
name = "migrated-app"
version = "0.1.0"
edition = "2024"
rust-version = "1.88"
publish = false

[workspace]
resolver = "3"

[dependencies]
ultrafast = {{ {dependency}, default-features = false, features = ["context", "webmvc", "orm", "tx"] }}
chrono = {{ version = "0.4", default-features = false, features = ["std"] }}
thiserror = "2"
"#
    )
}

fn toml_string(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0000}'..='\u{001f}' | '\u{007f}' => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

const PRELUDE: &str = r#"//! Generated from Java by `ultrafast migrate`. Review `MIGRATION_TODO.md`.
#![forbid(unsafe_code)]

/// An unported Spring behavior, or a failure in migrated database infrastructure.
#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    /// The original Java operation still needs an implementation.
    #[error("Java behavior not migrated at {location}; see MIGRATION_TODO.md")]
    Unported {
        /// Relative Java path and 1-based line number.
        location: &'static str,
    },
    /// Spring Data operation failed in the Rust data access layer.
    #[error(transparent)]
    DataAccess(#[from] ultrafast::orm::jdbc::DataAccessError),
    /// Spring `@Transactional` could not complete.
    #[error(transparent)]
    Transaction(#[from] ultrafast::tx::TransactionError),
}

mod __migration_errors {
    use super::MigrationError;
    use ultrafast::webmvc::{rest_controller_advice, web::{HttpStatus, ProblemDetail}};

    #[rest_controller_advice]
    struct MigrationAdvice;

    #[rest_controller_advice]
    impl MigrationAdvice {
        #[exception_handler(MigrationError)]
        fn report_migration_error(&self, error: &MigrationError) -> ProblemDetail {
            match error {
                MigrationError::Unported { .. } => {
                    ProblemDetail::for_status_and_detail(HttpStatus::NOT_IMPLEMENTED, &error.to_string())
                }
                _ => ProblemDetail::for_status(HttpStatus::INTERNAL_SERVER_ERROR),
            }
        }
    }
}

"#;

pub(super) fn unported(location: &str) -> String {
    format!("Err(MigrationError::Unported {{ location: {location:?} }})")
}

#[derive(Clone, Copy)]
struct JavaField<'a> {
    owner: &'a Decl<'a>,
    node: Node<'a>,
    variable: Node<'a>,
}

impl<'a> JavaField<'a> {
    fn java(self) -> &'a str {
        self.owner.source.field(self.variable, "name")
    }
    fn type_name(self) -> Option<String> {
        self.owner.source.type_field(self.node)
    }
    fn annotation(self, name: &str) -> Option<Annotation<'a>> {
        annotation(self.owner.source, self.node, name)
    }
    fn init(self) -> Option<Node<'a>> {
        self.variable.child_by_field_name("value")
    }
}

struct Field<'a> {
    java: JavaField<'a>,
    rust: String,
    ty: String,
    value: Option<String>,
    column: Option<String>,
    id: bool,
    generated: bool,
}

pub(super) struct Entity {
    pub table: String,
    pub fields: BTreeMap<String, String>,
    pub id: String,
    pub partial: bool,
    pub versioned: bool,
}

impl Entity {
    pub fn writes_blocked(&self) -> bool {
        self.partial || self.versioned
    }
}

struct Shape<'a> {
    fields: Vec<Field<'a>>,
    entity: Option<Entity>,
    incomplete: bool,
}

fn record_components<'a>(decl: &Decl<'a>) -> impl Iterator<Item = Node<'a>> {
    decl.node
        .child_by_field_name("parameters")
        .into_iter()
        .flat_map(children)
}

fn direct_fields<'a>(decl: &'a Decl<'a>) -> Vec<JavaField<'a>> {
    if decl.node.kind() == "record_declaration" {
        return record_components(decl)
            .filter(|n| n.kind() == "formal_parameter")
            .map(|node| JavaField {
                owner: decl,
                node,
                variable: node,
            })
            .collect();
    }
    decl.members("field_declaration")
        .flat_map(|node| {
            children(node)
                .filter(|n| n.kind() == "variable_declarator")
                .map(move |variable| JavaField {
                    owner: decl,
                    node,
                    variable,
                })
        })
        .collect()
}

fn mapped_superclasses<'a>(
    program: &'a Program<'a>,
    decl: &'a Decl<'a>,
    report: &mut Report,
    seen: &mut BTreeSet<String>,
) -> (Vec<&'a Decl<'a>>, bool) {
    let Some(parent) = decl.node.child_by_field_name("superclass") else {
        return (Vec::new(), false);
    };
    if seen.insert(decl.rust.clone())
        && let Some(base) = children(parent)
            .next()
            .and_then(|n| java::type_spelling(decl.source, n))
        && let Some(parent) = program.resolve(decl, &base)
    {
        let parent = &program.decls[parent];
        if parent
            .annotation("MappedSuperclass")
            .is_some_and(|ann| ann.marker() && jpa_annotation(program, parent, ann))
        {
            let (mut ancestors, incomplete) = mapped_superclasses(program, parent, report, seen);
            ancestors.push(parent);
            return (ancestors, incomplete);
        }
    }
    report.add(decl.source, parent, "Superclass is not a local @MappedSuperclass; inheritance and inherited behavior are not migrated.");
    (Vec::new(), true)
}

pub(super) fn scalar(ty: &str) -> bool {
    matches!(
        ty,
        "String"
            | "bool"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "f32"
            | "f64"
            | "Vec<u8>"
            | "chrono::NaiveDate"
            | "chrono::NaiveDateTime"
            | "chrono::NaiveTime"
            | "chrono::DateTime<chrono::Utc>"
    )
}

fn cloneable(ty: &str) -> bool {
    scalar(ty)
        || matches!(ty, "char" | "()")
        || ["Vec<", "Option<"].iter().any(|prefix| {
            ty.strip_prefix(prefix)
                .and_then(|s| s.strip_suffix('>'))
                .is_some_and(cloneable)
        })
}

fn jpa_annotation(program: &Program<'_>, decl: &Decl<'_>, ann: Annotation<'_>) -> bool {
    program.annotation_in(decl, ann, &["jakarta.persistence", "javax.persistence"])
}

fn is_version_annotation(ann: Annotation<'_>) -> bool {
    // This is a one-way guard, not a positive mapping. Even an ambiguous or
    // provider-specific version name must not enable unversioned writes.
    matches!(
        ann.name(),
        "Version" | "OptimisticLock" | "OptimisticLocking"
    )
}

fn version_metadata(hierarchy: &[&Decl<'_>], report: &mut Report) -> bool {
    let mut versioned = false;
    for decl in hierarchy {
        let source = decl.source;
        let members = children(decl.body)
            .filter(|node| matches!(node.kind(), "field_declaration" | "method_declaration"));
        for ann in std::iter::once(decl.node)
            .chain(members)
            .chain(record_components(decl))
            .flat_map(|node| annotations(source, node))
            .filter(|ann| is_version_annotation(*ann))
        {
            versioned = true;
            ann.report(report, "Optimistic version metadata is not migrated; generated repository writes are disabled until locking semantics are implemented.");
        }
    }
    versioned
}

fn fields<'a>(program: &'a Program<'a>, decl: &'a Decl<'a>, report: &mut Report) -> Shape<'a> {
    let mut is_entity = decl.annotation("Entity").is_some_and(|ann| {
        if jpa_annotation(program, decl, ann) {
            true
        } else {
            ann.report(
                report,
                "Entity annotation does not resolve to JPA; ORM mapping withheld.",
            );
            false
        }
    });
    let mapped_superclass = decl
        .annotation("MappedSuperclass")
        .is_some_and(|ann| jpa_annotation(program, decl, ann));
    if is_entity {
        for ann in annotations(decl.source, decl.node).filter(|ann| {
            (ann.name() == "Entity" && !ann.marker() && decl.annotation("Table").is_none())
                || matches!(
                    ann.name(),
                    "IdClass"
                        | "Inheritance"
                        | "SecondaryTable"
                        | "SecondaryTables"
                        | "AttributeOverride"
                        | "AttributeOverrides"
                        | "AssociationOverride"
                        | "AssociationOverrides"
                )
        }) {
            ann.report(
                report,
                "This JPA metadata changes relational mapping; ORM mapping withheld.",
            );
            is_entity = false;
        }
    }
    let table = match decl.annotation("Table") {
        Some(ann) if !jpa_annotation(program, decl, ann) => {
            if is_entity {
                ann.report(
                    report,
                    "Table annotation does not resolve to JPA; ORM mapping withheld.",
                );
                is_entity = false;
            }
            None
        }
        Some(ann) => match spring::literal_args(ann, "name") {
            Some(name) => name.filter(|s| !s.is_empty()),
            None => {
                ann.report(report, "Unported JPA table options; ORM mapping withheld.");
                is_entity = false;
                None
            }
        },
        None => None,
    }
    .unwrap_or_else(|| name(decl.java, false).trim_start_matches("r#").to_owned());
    if is_entity && !java::sql_ident(&table) {
        report.add(
            decl.source,
            decl.node,
            "ORM mapping withheld: table name is not a lowercase SQL identifier.",
        );
        is_entity = false;
    }
    let bean = stereotype(program, decl).is_some();
    let (mut hierarchy, mut incomplete) =
        mapped_superclasses(program, decl, report, &mut BTreeSet::new());
    if incomplete {
        is_entity = false;
    }
    hierarchy.push(decl);
    let versioned = version_metadata(&hierarchy, report);
    if decl.node.kind() == "record_declaration" {
        for component in record_components(decl).filter(|n| n.kind() != "formal_parameter") {
            report.add(decl.source, component, "Unsupported record component, including varargs; the generated constructor cannot build a complete record.");
            incomplete = true;
            is_entity = false;
        }
    }
    let all = hierarchy.into_iter().flat_map(direct_fields);
    let mut names = BTreeSet::new();
    let mut columns = BTreeSet::new();
    let mut result = Vec::new();
    let mut projection = false;
    for field in all {
        let source = field.owner.source;
        if has_modifier(field.node, "static") {
            report.add(
                source,
                field.node,
                "Static field or constant needs manual migration.",
            );
            continue;
        }
        if is_entity && has_modifier(field.node, "transient")
            || field
                .annotation("Transient")
                .is_some_and(|ann| jpa_annotation(program, field.owner, ann))
        {
            report.add(
                source,
                field.node,
                "Transient field not included in the persisted Rust shape.",
            );
            continue;
        }
        let relation = annotations(source, field.node).any(|ann| {
            matches!(
                ann.name(),
                "ManyToOne"
                    | "OneToMany"
                    | "ManyToMany"
                    | "OneToOne"
                    | "Embedded"
                    | "EmbeddedId"
                    | "ElementCollection"
            )
        });
        if relation && is_entity {
            projection = true;
            report.add(source, field.node, "Relationship/embedded mapping is not included in the scalar ORM projection; migrate joins, fetching, and cascades explicitly.");
            continue;
        }
        let rust = unique(&name(field.java(), false), &mut names);
        let local_dependency = bean
            .then(|| dependency_type(program, field.owner, &field.type_name()?))
            .flatten();
        let mut ty = if let Some(dependency) = local_dependency {
            format!("std::sync::Arc<{dependency}>")
        } else if let Some(ty) = program
            .field_type(field.owner, field.node, true)
            .filter(|_| field.variable.child_by_field_name("dimensions").is_none())
        {
            ty
        } else {
            incomplete = true;
            projection = true;
            report.add(
                source,
                field.node,
                "Unsupported field type; field omitted from the Rust shape.",
            );
            continue;
        };
        let mut column = None;
        let mut id = false;
        let mut generated = false;
        let mut value = None;
        for ann in annotations(source, field.node) {
            if (is_entity || mapped_superclass)
                && matches!(ann.name(), "Id" | "GeneratedValue" | "Column" | "Transient")
                && !jpa_annotation(program, field.owner, ann)
            {
                ann.report(
                    report,
                    "Ambiguous JPA field annotation; ORM mapping withheld.",
                );
                is_entity = false;
                continue;
            }
            match ann.name() {
                "Id" if ann.marker() && (is_entity || mapped_superclass) => id = true,
                "GeneratedValue" if is_entity || mapped_superclass => {
                    let identity = ann.args().is_some_and(|args| {
                        args.len() == 1
                            && args.get("strategy").is_some_and(|node| {
                                program
                                    .enum_value(
                                        field.owner,
                                        *node,
                                        "GenerationType",
                                        &["jakarta.persistence", "javax.persistence"],
                                    )
                                    .as_deref()
                                    == Some("IDENTITY")
                            })
                    });
                    if identity {
                        generated = true;
                    } else {
                        ann.report(report, "Only database IDENTITY generation maps directly; ORM mapping withheld.");
                        is_entity = false;
                    }
                }
                "Column" if is_entity || mapped_superclass => {
                    if let Some(args) = ann.args() {
                        if let Some(n) = args.get("name") {
                            match java::string(source, *n) {
                                Some(s) if s.is_empty() => {}
                                Some(s) if java::sql_ident(&s) => column = Some(s),
                                _ => {
                                    is_entity = false;
                                    ann.report(report, "Unsupported or nonliteral column name; ORM mapping withheld.");
                                }
                            }
                        }
                        if args.keys().any(|key| !matches!(*key, "name")) {
                            ann.report(report, "Column constraints/options are not generated; review the target schema and write behavior.");
                            projection |= args.keys().any(|key| {
                                matches!(
                                    *key,
                                    "insertable" | "updatable" | "table" | "columnDefinition"
                                )
                            });
                            is_entity &= !args.contains_key("table");
                        }
                    }
                }
                "Value" if bean && known_annotation(program, field.owner, ann) => {
                    value = spring::value(ann, &ty, report);
                    incomplete |= value.is_none();
                }
                "Autowired"
                    if bean
                        && ann.marker()
                        && ty.starts_with("std::sync::Arc<")
                        && known_annotation(program, field.owner, ann) => {}
                "Getter" if ann.marker() && known_annotation(program, field.owner, ann) => {}
                _ if is_version_annotation(ann) => {} // Reported on the original member above.
                _ => ann.report(report, "Unsupported field/record component annotation."),
            }
        }
        if is_entity
            && !scalar(&ty)
            && !ty
                .strip_prefix("Option<")
                .and_then(|s| s.strip_suffix('>'))
                .is_some_and(scalar)
        {
            report.add(
                source,
                field.node,
                "No scalar JDBC mapping for this field; ORM mapping withheld.",
            );
            is_entity = false;
        }
        let physical = column
            .as_deref()
            .unwrap_or_else(|| rust.trim_start_matches("r#"));
        if is_entity && (!java::sql_ident(physical) || !columns.insert(physical.to_owned())) {
            report.add(
                source,
                field.node,
                "Invalid or duplicate mapped column; ORM mapping withheld.",
            );
            is_entity = false;
        }
        if generated && !ty.starts_with("Option<") {
            ty = format!("Option<{ty}>");
        }
        if let Some(init) = field.init() {
            report.add(
                source,
                init,
                "Java field initializer needs manual migration.",
            );
        }
        result.push(Field {
            java: field,
            rust,
            ty,
            value,
            column,
            id,
            generated,
        });
    }
    let entity = if is_entity {
        let mut ids = result.iter().filter(|field| field.id);
        let id = ids.next().filter(|id| {
            ids.next().is_none()
                && !matches!(
                    id.ty.trim_start_matches("Option<").trim_end_matches('>'),
                    "f32" | "f64"
                )
        });
        if result.iter().any(|field| field.generated && !field.id) || id.is_none() {
            report.add(decl.source, decl.node, "ORM mapping withheld: exactly one supported @Id is required, and only that field may use @GeneratedValue.");
            None
        } else {
            id.map(|id| Entity {
                table,
                fields: result
                    .iter()
                    .map(|field| (field.rust.clone(), field.ty.clone()))
                    .collect(),
                id: id
                    .ty
                    .strip_prefix("Option<")
                    .and_then(|s| s.strip_suffix('>'))
                    .unwrap_or(&id.ty)
                    .to_owned(),
                partial: projection,
                versioned,
            })
        }
    } else {
        None
    };
    Shape {
        fields: result,
        entity,
        incomplete,
    }
}

fn stereotype<'a>(program: &Program<'a>, decl: &Decl<'a>) -> Option<Annotation<'a>> {
    annotations(decl.source, decl.node).find(|&ann| {
        spring::stereotype(ann.name()).is_some() && known_annotation(program, decl, ann)
    })
}

fn dependency_type(program: &Program<'_>, from: &Decl<'_>, raw: &str) -> Option<String> {
    let target = program.resolve(from, raw).map(|id| &program.decls[id])?;
    if repository::target(program, target).is_some() {
        Some(format!("{}Impl", target.rust))
    } else if stereotype(program, target).is_some() && target.node.kind() != "interface_declaration"
    {
        Some(target.rust.clone())
    } else {
        None
    }
}

fn doc(out: &mut String, text: &str) {
    let _ = writeln!(out, "#[doc = {text:?}]");
}

fn constructor_fields<'a>(
    program: &Program<'_>,
    decl: &Decl<'a>,
    ctor: Node<'a>,
    fields: &mut [Field<'a>],
    report: &mut Report,
) -> Option<BTreeSet<String>> {
    let source = decl.source;
    let body = ctor.child_by_field_name("body")?;
    let mut params = BTreeMap::new();
    for param in children(ctor.child_by_field_name("parameters")?) {
        if param.kind() != "formal_parameter" || param.child_by_field_name("dimensions").is_some() {
            return None;
        }
        params.insert(source.field(param, "name"), param);
    }
    let mut assigned = BTreeSet::new();
    let mut seen_params = BTreeSet::new();
    for stmt in children(body) {
        let assign = (stmt.kind() == "expression_statement")
            .then(|| java::child(stmt, "assignment_expression"))
            .flatten()?;
        if source.field(assign, "operator") != "=" {
            return None;
        }
        let left = java::compact(source.field(assign, "left"));
        let field_name = left.strip_prefix("this.")?;
        let param_name = source.field(assign, "right");
        let param = *params.get(param_name)?;
        let field = fields
            .iter_mut()
            .find(|field| field.java.java() == field_name)?;
        if source.type_field(param)? != field.java.type_name()?
            || !assigned.insert(field.rust.clone())
            || !seen_params.insert(param_name)
        {
            return None;
        }
        for ann in annotations(source, param) {
            if ann.name() != "Value"
                || !known_annotation(program, decl, ann)
                || field.value.is_some()
            {
                ann.report(report, "Unsupported constructor parameter annotation.");
                return None;
            }
            field.value = Some(spring::value(ann, &field.ty, report)?);
        }
    }
    (seen_params.len() == params.len()).then_some(assigned)
}

fn class_constructor<'a>(
    program: &Program<'_>,
    decl: &Decl<'a>,
    shapes: &mut Shape<'a>,
    report: &mut Report,
) -> bool {
    // This function only controls Spring bean registration, never invokes Java initialization.
    let source = decl.source;
    let constructors: Vec<_> = decl.members("constructor_declaration").collect();
    let mut assigned = BTreeSet::new();
    if constructors.len() > 1 {
        return false;
    }
    if let Some(ctor) = constructors.first() {
        if annotations(source, *ctor).any(|ann| {
            ann.name() != "Autowired" || !ann.marker() || !known_annotation(program, decl, ann)
        }) {
            return false;
        }
        let Some(fields) = constructor_fields(program, decl, *ctor, &mut shapes.fields, report)
        else {
            return false;
        };
        assigned = fields;
    }
    let lombok = constructors.is_empty()
        && ["RequiredArgsConstructor", "Data"].iter().any(|name| {
            decl.annotation(name)
                .is_some_and(|ann| ann.marker() && known_annotation(program, decl, ann))
        });
    !shapes.incomplete
        && shapes.fields.iter().all(|f| {
            if f.java.init().is_some() {
                return false;
            }
            let injection = assigned.contains(&f.rust)
                || (lombok && has_modifier(f.java.node, "final"))
                || f.java.annotation("Autowired").is_some_and(|ann| {
                    ann.marker() && known_annotation(program, f.java.owner, ann)
                });
            f.value.is_some()
                || (injection && f.ty.starts_with("std::sync::Arc<"))
                || (!injection
                    && matches!(
                        f.ty.as_str(),
                        "bool" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64"
                    ))
        })
}

fn annotation_packages(name: &str) -> &'static [&'static str] {
    match name {
        "Controller" | "Service" | "Component" | "Repository" => {
            &["org.springframework.stereotype"]
        }
        "RestController" | "RequestMapping" => &[spring::MVC_ANNOTATIONS],
        "Transactional" => &["org.springframework.transaction.annotation"],
        "Autowired" | "Value" => &["org.springframework.beans.factory.annotation"],
        "Data" | "Getter" | "RequiredArgsConstructor" => &["lombok"],
        "Entity" | "Table" | "MappedSuperclass" => &["jakarta.persistence", "javax.persistence"],
        "Deprecated" | "SuppressWarnings" => &["java.lang"],
        _ => &[],
    }
}

fn known_annotation(program: &Program<'_>, decl: &Decl<'_>, ann: Annotation<'_>) -> bool {
    let packages = annotation_packages(ann.name());
    !packages.is_empty() && program.annotation_in(decl, ann, packages)
}

fn controller_ancestry_safe(program: &Program<'_>, decl: &Decl<'_>, report: &mut Report) -> bool {
    fn inspect(
        program: &Program<'_>,
        decl: &Decl<'_>,
        report: &mut Report,
        visiting: &mut BTreeSet<usize>,
        checked: &mut BTreeMap<usize, bool>,
    ) -> bool {
        let interfaces = decl
            .node
            .child_by_field_name("interfaces")
            .or_else(|| java::child(decl.node, "extends_interfaces"))
            .and_then(|interfaces| java::child(interfaces, "type_list"));
        let superclass = decl
            .node
            .child_by_field_name("superclass")
            .and_then(|n| children(n).next());
        let links = superclass
            .into_iter()
            .map(|n| (n, "class_declaration"))
            .chain(
                interfaces
                    .into_iter()
                    .flat_map(children)
                    .map(|n| (n, "interface_declaration")),
            );
        let mut safe = true;
        for (reference, kind) in links {
            let Some(id) = java::supertype_name(decl.source, reference)
                .and_then(|name| program.resolve(decl, &name))
                .filter(|&id| program.decls[id].node.kind() == kind)
            else {
                report.add(decl.source, reference, "Controller registration withheld: this supertype cannot be resolved to an inspectable local declaration.");
                safe = false;
                continue;
            };
            if let Some(&result) = checked.get(&id) {
                safe &= result;
                continue;
            }
            if !visiting.insert(id) {
                report.add(
                    decl.source,
                    reference,
                    "Controller registration withheld: cyclic Java ancestry cannot be inspected.",
                );
                safe = false;
                continue;
            }
            let parent = &program.decls[id];
            let mut parent_safe = true;
            let methods = || parent.members("method_declaration");
            let annotated_nodes = std::iter::once(parent.node)
                .chain(methods())
                .chain(methods().flat_map(parameters));
            for ann in annotated_nodes.flat_map(|node| annotations(parent.source, node)) {
                if matches!(ann.name(), "Deprecated" | "SuppressWarnings" | "Override")
                    && program.annotation_in(parent, ann, &["java.lang"])
                {
                    continue;
                }
                ann.report(report, "Controller registration withheld: inherited annotation may contribute Spring MVC mappings or conditions.");
                parent_safe = false;
            }
            for member in children(parent.body).filter(|&node| java::is_type_declaration(node)) {
                report.add(parent.source, member, "Controller registration withheld: an inherited nested type may shadow a route annotation or supertype.");
                parent_safe = false;
            }
            parent_safe &= inspect(program, parent, report, visiting, checked);
            visiting.remove(&id);
            checked.insert(id, parent_safe);
            safe &= parent_safe;
        }
        safe
    }

    inspect(
        program,
        decl,
        report,
        &mut BTreeSet::new(),
        &mut BTreeMap::new(),
    )
}

fn render_class<'a>(
    out: &mut String,
    program: &Program<'a>,
    decl: &'a Decl<'a>,
    shape: &mut Shape<'a>,
    report: &mut Report,
) {
    let source = decl.source;
    let rust = &decl.rust;
    let record = decl.node.kind() == "record_declaration";
    let bean_ann = stereotype(program, decl);
    let controller =
        bean_ann.is_some_and(|ann| matches!(ann.name(), "RestController" | "Controller"));
    let rest = bean_ann.is_some_and(|ann| ann.name() == "RestController");
    let bean_attr = bean_ann.and_then(|ann| {
        if class_constructor(program, decl, shape, report) && shape.entity.is_none() { spring::bean(ann, report) }
        else { ann.report(report, "Constructor, fields, or bean type require manual wiring; bean registration withheld."); None }
    });
    let mut class_mapping = None;
    let mut type_routes_valid = controller && bean_attr.is_some();
    let mut seen_mapping = false;
    let mut class_tx = None;
    let mut has_class_tx = false;
    let mut data = false;
    let mut getter = false;
    let mut required_args = false;
    let mut bean_safety = true;
    for ann in annotations(source, decl.node) {
        if controller && !known_annotation(program, decl, ann) {
            ann.report(report, "Controller registration withheld: this type annotation may change its mapping or activation conditions.");
            bean_safety = false;
            continue;
        }
        if !annotation_packages(ann.name()).is_empty() && !known_annotation(program, decl, ann) {
            ann.report(report, "Unsupported type annotation identity.");
            bean_safety = false;
            continue;
        }
        match ann.name() {
            "Transactional" => {
                has_class_tx = true;
                class_tx = spring::transaction(ann, report);
            }
            "Data" if ann.marker() => {
                data = true;
                getter = true;
                required_args = true;
            }
            "Getter" if ann.marker() => getter = true,
            "RequiredArgsConstructor" if ann.marker() => required_args = true,
            "Entity" if ann.marker() => {}
            "Table" if decl.annotation("Entity").is_some() => {}
            "MappedSuperclass" if ann.marker() => {}
            "RequestMapping" if controller && !seen_mapping => {
                seen_mapping = true;
                class_mapping = spring::mapping(program, decl, ann, report);
                type_routes_valid &= class_mapping.is_some();
            }
            _ if spring::stereotype(ann.name()).is_some()
                && bean_ann.is_some_and(|picked| picked.node == ann.node) => {}
            _ => {
                ann.report(report, "Unsupported type annotation.");
                // Preserve the existing bean-condition guard for non-controller stereotypes;
                // a second type mapping also cannot be merged with the first.
                bean_safety &= !matches!(
                    ann.name(),
                    "Profile" | "Conditional" | "ControllerAdvice" | "RestControllerAdvice"
                ) && !ann.name().starts_with("ConditionalOn")
                    && !spring::is_mapping(ann);
            }
        }
    }
    if controller {
        bean_safety &= controller_ancestry_safe(program, decl, report);
    }
    let bean_attr = bean_attr.filter(|_| bean_safety);
    type_routes_valid &= bean_safety;
    for part in ["interfaces", "permits", "type_parameters"] {
        if let Some(n) = decl.node.child_by_field_name(part) {
            report.add(
                source,
                n,
                "Java interfaces, sealed constraints, or type parameters need manual migration.",
            );
        }
    }
    let _ = writeln!(
        out,
        "\n// {}",
        source.location(decl.node).replace(['\r', '\n'], " ")
    );
    doc(
        out,
        &format!(
            "Migrated Java {} `{}`.",
            if record { "record" } else { "class" },
            decl.java
        ),
    );
    if let Some(attr) = &bean_attr {
        let _ = writeln!(out, "#[{attr}]");
    }
    if type_routes_valid && let Some(mapping) = &class_mapping {
        let _ = writeln!(out, "#[{}]", mapping.attribute);
    }
    if let Some(entity) = &shape.entity {
        let _ = writeln!(out, "#[ultrafast::orm::entity(table = {:?})]", entity.table);
    }
    if (data || record) && shape.fields.iter().all(|field| cloneable(&field.ty)) {
        out.push_str("#[derive(Clone, Debug, PartialEq)]\n");
    } else if data || record {
        report.add(
            source,
            decl.node,
            "Generated equality/debug traits need manual review for custom fields.",
        );
    }
    if data {
        report.add(source, decl.node, "Lombok Java hashCode/toString contracts are not generated; Rust equality/debug (when available) are not Java-compatible implementations.");
    }
    let _ = writeln!(out, "pub struct {rust} {{");
    for f in &shape.fields {
        if bean_attr.is_some()
            && let Some(value) = &f.value
        {
            let _ = writeln!(out, "    #[value({value:?})]");
        }
        if shape.entity.is_some() {
            if f.id {
                out.push_str("    #[id]\n");
            }
            if f.generated {
                out.push_str("    #[generated_value]\n");
            }
            if let Some(column) = &f.column {
                let _ = writeln!(out, "    #[column({column:?})]");
            }
        }
        let _ = writeln!(
            out,
            "    /// Java field or record component `{}`.\n    pub {}: {},",
            f.java.java(),
            f.rust,
            f.ty
        );
    }
    out.push_str("}\n");
    let ctors: Vec<_> = children(decl.body)
        .filter(|n| {
            matches!(
                n.kind(),
                "constructor_declaration" | "compact_constructor_declaration"
            )
        })
        .collect();
    let mut used = BTreeSet::from(["__ultrafast_type_mapping".to_owned()]);
    let _ = writeln!(out, "impl {rust} {{");
    if record || required_args {
        let constructor_fields = shape
            .fields
            .iter()
            .filter(|field| {
                record || (has_modifier(field.java.node, "final") && field.java.init().is_none())
            })
            .collect::<Vec<_>>();
        if ctors.is_empty() && bean_attr.is_none() {
            let supported = !shape.incomplete
                && (record
                    || shape.fields.iter().all(|f| {
                        constructor_fields.iter().any(|p| p.rust == f.rust)
                            || (f.java.init().is_none()
                                && matches!(
                                    f.ty.as_str(),
                                    "bool" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64"
                                ))
                    }));
            let fn_name = unique("new", &mut used);
            let params = constructor_fields
                .iter()
                .map(|f| format!("{}: {}", f.rust, f.ty))
                .collect::<Vec<_>>()
                .join(", ");
            if supported {
                doc(out, "Java record or Lombok required-arguments constructor.");
                let init = shape
                    .fields
                    .iter()
                    .map(|f| {
                        if constructor_fields.iter().any(|p| p.rust == f.rust) {
                            f.rust.clone()
                        } else {
                            format!("{}: Default::default()", f.rust)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    out,
                    "    pub fn {fn_name}({params}) -> Self {{ Self {{ {init} }} }}"
                );
            } else {
                report.add(source, decl.node, "Record/Lombok constructor requires fields or initialization that could not be migrated.");
                let _ = writeln!(
                    out,
                    "    pub fn {fn_name}() -> Result<Self, MigrationError> {{ {} }}",
                    unported(&source.location(decl.node))
                );
            }
        }
    }
    for ctor in ctors {
        if bean_attr.is_some() {
            continue;
        }
        report.add(
            source,
            ctor,
            "Constructor behavior requires manual migration.",
        );
        let args = arguments(program, decl, ctor, report);
        let fn_name = unique("new", &mut used);
        let _ = writeln!(
            out,
            "    pub fn {fn_name}({}) -> Result<Self, MigrationError> {{ {} }}",
            args.join(", "),
            unported(&source.location(ctor))
        );
    }
    let method_names: BTreeSet<_> = decl
        .members("method_declaration")
        .map(|node| name(source.field(node, "name"), false))
        .collect();
    for f in &shape.fields {
        let field_getter = f.java.annotation("Getter").map_or(getter, |ann| {
            ann.marker() && known_annotation(program, f.java.owner, ann)
        });
        if record || field_getter {
            let base = field_accessor(f, record);
            if !method_names.contains(&base) {
                let get = unique(&base, &mut used);
                let _ = writeln!(
                    out,
                    "    /// Java record/Lombok accessor.\n    pub fn {get}(&self) -> &{} {{ &self.{} }}",
                    f.ty, f.rust
                );
            }
        }
        if data && !has_modifier(f.java.node, "final") && !record {
            let base = format!("set_{}", f.rust.trim_start_matches("r#"));
            if !method_names.contains(&base) {
                let set = unique(&base, &mut used);
                let _ = writeln!(
                    out,
                    "    /// Lombok @Data setter.\n    pub fn {set}(&mut self, value: {}) {{ self.{} = value; }}",
                    f.ty, f.rust
                );
            }
        }
    }
    let mut handlers = Vec::new();
    for node in children(decl.body) {
        match node.kind() {
            "method_declaration" => {
                let mut handler =
                    method_attrs(program, decl, node, report, class_tx.as_ref(), has_class_tx);
                let fn_name = unique(&name(source.field(node, "name"), false), &mut used);
                let mapping = handler.mapping.take().filter(|mapping| {
                    type_routes_valid
                        && class_mapping.as_ref().is_none_or(|class| {
                            spring::compatible_paths(&class.paths, &mapping.paths)
                        })
                });
                if handler.wanted_route && mapping.is_none() {
                    report.add(source, node, "Route not registered: its controller or mapping could not be preserved without changing exposure.");
                }
                let args = if mapping.is_some() {
                    handler_arguments(program, decl, node, report)
                } else {
                    arguments(program, decl, node, report)
                };
                let return_type = method_return(program, decl, node, report);
                let has_literal_reply = if handler.wanted_route {
                    mapping.is_some() && (rest || handler.response_body) && return_type == "String"
                } else {
                    !handler.response_body
                };
                let execution = if !handler.unsupported
                    && !handler.lossy_tx
                    && parameters(node).next().is_none()
                    && has_literal_reply
                {
                    literal_method(decl, node, &return_type)
                } else {
                    None
                };
                let implementation = execution.unwrap_or_else(|| {
                    report.add(source, node, "Java method behavior needs a Rust implementation (typed runtime stub emitted).");
                    unported(&source.location(node))
                });
                if mapping.is_some() {
                    handlers.push((mapping, handler, fn_name, args, implementation, return_type));
                } else {
                    let static_method = has_modifier(node, "static");
                    emit_method(
                        out,
                        &handler,
                        &fn_name,
                        &args,
                        &implementation,
                        &return_type,
                        !static_method,
                    );
                }
            }
            "field_declaration" | "constructor_declaration" | "compact_constructor_declaration" => {
            }
            _ => report.add(source, node, "Unsupported Java member or initializer."),
        }
    }
    out.push_str("}\n");
    // The MVC struct macro provides these traits even when no handler survived
    // conversion. Pair it with the impl macro, which emits an empty handler list
    // in that case. An unsafe type whose bean was withheld gets neither macro.
    if let Some(route_macro) = bean_ann
        .filter(|_| controller && bean_attr.is_some())
        .and_then(|ann| spring::stereotype(ann.name()))
    {
        let _ = writeln!(out, "#[{route_macro}]\nimpl {rust} {{");
        for (mapping, handler, fn_name, args, implementation, return_type) in handlers {
            if let Some(mapping) = mapping {
                let _ = writeln!(out, "    #[{}]", mapping.attribute);
            }
            if handler.response_body && !rest {
                out.push_str("    #[response_body]\n");
            }
            let reply = if return_type == "String" {
                "String"
            } else {
                "ultrafast::webmvc::ModelAndView"
            };
            emit_method(out, &handler, &fn_name, &args, &implementation, reply, true);
        }
        out.push_str("}\n");
    }
}

fn field_accessor(field: &Field<'_>, record: bool) -> String {
    if record {
        field.rust.clone()
    } else {
        let prefix = if field.java.owner.source.field(field.java.node, "type") == "boolean" {
            "is"
        } else {
            "get"
        };
        format!("{prefix}_{}", field.rust.trim_start_matches("r#"))
    }
}

#[derive(Default)]
struct MethodAttrs {
    mapping: Option<spring::Mapping>,
    wanted_route: bool,
    transaction: Option<String>,
    lossy_tx: bool,
    response_body: bool,
    unsupported: bool,
}

fn method_attrs(
    program: &Program<'_>,
    decl: &Decl<'_>,
    node: Node<'_>,
    report: &mut Report,
    class_tx: Option<&String>,
    has_class_tx: bool,
) -> MethodAttrs {
    let mut attrs = MethodAttrs {
        transaction: class_tx.cloned(),
        lossy_tx: has_class_tx && class_tx.is_none(),
        ..MethodAttrs::default()
    };
    let mut route_safe = true;
    for ann in annotations(decl.source, node) {
        let mvc = || program.annotation_in(decl, ann, &[spring::MVC_ANNOTATIONS]);
        match ann.name() {
            _ if spring::is_mapping(ann) && !attrs.wanted_route && mvc() => {
                attrs.wanted_route = true;
                attrs.mapping = spring::mapping(program, decl, ann, report);
            }
            _ if spring::is_mapping(ann) => {
                attrs.wanted_route = true;
                route_safe = false;
                ann.report(report, "Route not registered: ambiguous or multiple Java method mappings require manual review.");
            }
            "Transactional" if known_annotation(program, decl, ann) => {
                attrs.transaction = spring::transaction(ann, report);
                attrs.lossy_tx = attrs.transaction.is_none();
            }
            "ResponseBody" if ann.marker() && mvc() => attrs.response_body = true,
            "Override" | "Deprecated" | "SuppressWarnings"
                if program.annotation_in(decl, ann, &["java.lang"]) =>
            {
                attrs.unsupported = true;
                ann.report(report, "Unsupported method annotation.");
            }
            _ => {
                route_safe = false;
                attrs.unsupported = true;
                ann.report(report, "Unsupported method annotation.");
            }
        }
    }
    if !route_safe {
        attrs.mapping = None;
    }
    attrs
}

fn literal_method(decl: &Decl<'_>, method: Node<'_>, ty: &str) -> Option<String> {
    let mut body = children(method.child_by_field_name("body")?);
    let expr = match body.next() {
        None if ty == "()" => return Some("Ok(())".into()),
        Some(stmt) if stmt.kind() == "return_statement" => children(stmt).next()?,
        _ => return None,
    };
    if body.next().is_some() {
        return None;
    }
    let rust = match (expr.kind(), ty) {
        ("string_literal", "String") => {
            format!("{:?}.to_owned()", java::string(decl.source, expr)?)
        }
        ("true", "bool") => "true".into(),
        ("false", "bool") => "false".into(),
        ("decimal_integer_literal", "i32" | "i64" | "i16" | "i8") => {
            let n = decl.source.text(expr).replace('_', "");
            let n = if ty == "i64" {
                n.trim_end_matches(['l', 'L'])
            } else {
                &n
            };
            match ty {
                "i32" => n.parse::<i32>().ok()?.to_string(),
                "i64" => n.parse::<i64>().ok()?.to_string(),
                "i16" => n.parse::<i16>().ok()?.to_string(),
                _ => n.parse::<i8>().ok()?.to_string(),
            }
        }
        _ => return None,
    };
    Some(format!("Ok({rust})"))
}

fn parameters(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    node.child_by_field_name("parameters")
        .into_iter()
        .flat_map(children)
}

pub(super) fn method_return(
    program: &Program<'_>,
    decl: &Decl<'_>,
    node: Node<'_>,
    report: &mut Report,
) -> String {
    if let Some(ty) = program
        .field_type(decl, node, false)
        .filter(|_| node.child_by_field_name("dimensions").is_none())
    {
        ty
    } else {
        report.add(decl.source, node, "Java return type needs manual migration; the typed stub uses unit as its success type.");
        "()".into()
    }
}

pub(super) fn arguments(
    program: &Program<'_>,
    decl: &Decl<'_>,
    node: Node<'_>,
    report: &mut Report,
) -> Vec<String> {
    let mut used = BTreeSet::new();
    parameters(node)
        .filter_map(|p| {
            let source = decl.source;
            for ann in annotations(source, p) {
                ann.report(
                    report,
                    "Unsupported parameter annotation on this method/constructor.",
                );
            }
            if p.kind() == "formal_parameter"
                && let Some(ty) = program
                    .field_type(decl, p, false)
                    .filter(|_| p.child_by_field_name("dimensions").is_none())
            {
                let base = format!(
                    "_{}",
                    name(source.field(p, "name"), false).trim_start_matches("r#")
                );
                return Some(format!("{}: {ty}", unique(&base, &mut used)));
            }
            report.add(
                source,
                p,
                "Unsupported parameter type or declaration; parameter omitted from the typed stub.",
            );
            None
        })
        .collect()
}

fn handler_arguments(
    program: &Program<'_>,
    decl: &Decl<'_>,
    node: Node<'_>,
    report: &mut Report,
) -> Vec<String> {
    let mut used = BTreeSet::new();
    parameters(node).filter_map(|p| {
        let source = decl.source;
        if p.kind() == "formal_parameter" && let Some(ty) = program.field_type(decl, p, false) && let Some(arg) = spring::binding(program, decl, p, &ty) && let Some((_, name)) = arg.rsplit_once("] ") && let Some((name, _)) = name.split_once(':') && used.insert(name.to_owned()) { return Some(arg); }
        report.add(source, p, "MVC parameter binding and/or validation not migrated; the route stub does not bind this parameter.");
        None
    }).collect()
}

fn emit_method(
    out: &mut String,
    attrs: &MethodAttrs,
    name: &str,
    args: &[String],
    implementation: &str,
    ret: &str,
    receiver: bool,
) {
    emit_transaction(out, attrs.transaction.as_deref(), implementation, "    ");
    let args = receiver
        .then_some("&self")
        .into_iter()
        .chain(args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(", ");
    let async_kw = if attrs.transaction.is_some() {
        "async "
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "    /// Migrated Java method.\n    pub {async_kw}fn {name}({args}) -> Result<{ret}, MigrationError> {{ {implementation} }}"
    );
}

pub(super) fn emit_transaction(
    out: &mut String,
    tx: Option<&str>,
    implementation: &str,
    indent: &str,
) {
    if let Some(tx) = tx {
        if implementation.starts_with("Err(MigrationError::Unported") {
            let _ = writeln!(
                out,
                "{indent}// Restore #[{tx}] after implementing this operation."
            );
        } else {
            let _ = writeln!(out, "{indent}#[{tx}]");
        }
    }
}

pub(super) fn project(program: &Program<'_>, report: &mut Report) -> String {
    let mut generated = String::from(PRELUDE);
    let mut shapes: Vec<_> = program
        .decls
        .iter()
        .map(|decl| {
            (decl.node.kind() != "interface_declaration").then(|| fields(program, decl, report))
        })
        .collect();
    for (index, decl) in program.decls.iter().enumerate() {
        if let Some(id) = repository::target(program, decl) {
            repository::render(
                &mut generated,
                program,
                decl,
                index,
                shapes[id].as_ref().and_then(|shape| shape.entity.as_ref()),
                &program.decls[id].rust,
                report,
            );
        } else if decl.node.kind() == "interface_declaration" {
            report.add(decl.source, decl.node, "Only Spring Data repository interfaces with a locally resolvable entity are translated.");
        }
    }
    for (decl, shape) in program.decls.iter().zip(&mut shapes) {
        if let Some(shape) = shape {
            render_class(&mut generated, program, decl, shape, report);
        }
    }
    generated
}
