use std::{collections::BTreeSet, fmt::Write as _};

use tree_sitter::Node;

use super::{
    Report,
    java::{self, Decl, Program, annotations, child, children, generic, name, simple, unique},
    render::{Entity, emit_transaction, method_return, unported},
    spring,
};

fn base<'a>(program: &Program<'_>, decl: &Decl<'a>) -> Option<(Node<'a>, &'a str, String, String)> {
    if decl.node.kind() != "interface_declaration" {
        return None;
    }
    let extends = child(decl.node, "extends_interfaces")?;
    let list = child(extends, "type_list")?;
    let mut types = children(list);
    let ty = types.next()?;
    if types.next().is_some() {
        return None;
    }
    let raw = java::type_spelling(decl.source, ty)?;
    let (base, args) = generic(&raw)?;
    let (entity, id) = args.split_once(',')?;
    let (kind, package) = match simple(base) {
        "JpaRepository" => ("JpaRepository", "org.springframework.data.jpa.repository"),
        "CrudRepository" | "ListCrudRepository" => {
            ("CrudRepository", "org.springframework.data.repository")
        }
        "PagingAndSortingRepository" | "ListPagingAndSortingRepository" => (
            "PagingAndSortingRepository",
            "org.springframework.data.repository",
        ),
        "Repository" => ("Repository", "org.springframework.data.repository"),
        _ => return None,
    };
    if !program.symbol_in(decl, base, &[package]) {
        return None;
    }
    Some((extends, kind, entity.into(), id.into()))
}

pub(super) fn target(program: &Program<'_>, decl: &Decl<'_>) -> Option<usize> {
    let (_, _, java, _) = base(program, decl)?;
    let id = program.resolve(decl, &java)?;
    (program.decls[id].node.kind() != "interface_declaration").then_some(id)
}

struct Arg {
    name: String,
    ty: String,
}

struct Method {
    name: String,
    args: Vec<Arg>,
    ret: String,
    tx: Option<String>,
    body: String,
    sql: Option<String>,
    derived: bool,
}

pub(super) fn render(
    out: &mut String,
    program: &Program<'_>,
    decl: &Decl<'_>,
    index: usize,
    entity: Option<&Entity>,
    entity_name: &str,
    report: &mut Report,
) {
    let source = decl.source;
    let Some((extends, base, _, id)) = base(program, decl) else {
        return;
    };
    let entity =
        entity.filter(|entity| program.ty(decl, &id, false).as_deref() == Some(&entity.id));
    if entity.is_none() {
        report.add(source, extends, "Repository is not connected to an ORM entity: the entity or its declared key type did not map.");
    }
    let mut type_tx = None;
    let mut unsafe_type = false;
    let mut bean_name = None;
    for ann in annotations(source, decl.node) {
        let stereotype = || program.annotation_in(decl, ann, &["org.springframework.stereotype"]);
        match ann.name() {
            "Repository" if stereotype() && ann.marker() => {}
            "Repository" if stereotype() && ann.string().is_some_and(|s| !s.is_empty()) => {
                bean_name = ann.string()
            }
            "Transactional"
                if program.annotation_in(
                    decl,
                    ann,
                    &["org.springframework.transaction.annotation"],
                ) =>
            {
                type_tx = spring::transaction(ann, report);
                unsafe_type |= type_tx.is_none();
            }
            _ => {
                ann.report(
                    report,
                    "Unsupported Spring Data interface annotation; operations remain typed stubs.",
                );
                unsafe_type = true;
            }
        }
    }
    let mut methods = Vec::new();
    let mut used = BTreeSet::from(["new".into()]);
    for node in children(decl.body) {
        if node.kind() != "method_declaration" {
            report.add(source, node, "Unsupported Spring Data interface member.");
            continue;
        }
        let mut args = Vec::new();
        let mut arg_names = BTreeSet::new();
        let mut valid = !unsafe_type
            && node.child_by_field_name("body").is_none()
            && node.child_by_field_name("type_parameters").is_none();
        let mut original_args = Vec::new();
        for param in node
            .child_by_field_name("parameters")
            .into_iter()
            .flat_map(children)
        {
            let raw = source.field(param, "name");
            let ident = unique(&name(raw, false), &mut arg_names);
            let mut query_name = raw.to_owned();
            for ann in annotations(source, param) {
                if ann.name() == "Param"
                    && program.annotation_in(
                        decl,
                        ann,
                        &["org.springframework.data.repository.query"],
                    )
                    && let Some(key) = ann.string()
                {
                    query_name = key;
                } else {
                    ann.report(report, "Unsupported Spring Data parameter annotation.");
                    valid = false;
                }
            }
            if param.kind() == "formal_parameter"
                && param.child_by_field_name("dimensions").is_none()
                && let Some(ty) = program.field_type(decl, param, false)
            {
                original_args.push(query_name);
                args.push(Arg { name: ident, ty });
            } else {
                report.add(
                    source,
                    param,
                    "Parameter type or shape needs manual migration.",
                );
                valid = false;
            }
        }
        let ret = method_return(program, decl, node, report);
        let mut tx = type_tx.clone();
        let mut sql = None;
        for ann in annotations(source, node) {
            match ann.name() {
                "Modifying" if entity.is_some_and(|shape| shape.versioned) => {
                    valid = false;
                    ann.report(report, "Repository write withheld: optimistic version metadata requires a manual port.");
                }
                "Transactional"
                    if program.annotation_in(
                        decl,
                        ann,
                        &["org.springframework.transaction.annotation"],
                    ) =>
                {
                    tx = spring::transaction(ann, report);
                    valid &= tx.is_some();
                }
                "Query"
                    if sql.is_none()
                        && program.annotation_in(
                            decl,
                            ann,
                            &["org.springframework.data.jpa.repository"],
                        ) =>
                {
                    sql = native_sql(ann, &args, &original_args, &ret, entity_name);
                    if sql.is_none() {
                        ann.report(report, "JPQL, write queries, or unsupported SQL bindings require manual migration; query was not executed or reinterpreted as SQL.");
                        valid = false;
                    }
                }
                "Override" if ann.marker() && program.annotation_in(decl, ann, &["java.lang"]) => {}
                _ => {
                    valid = false;
                    ann.report(report, "Unsupported repository method annotation; this method will not run without it.");
                }
            }
        }
        let raw_name = source.field(node, "name");
        let snake = if raw_name == "findAll"
            && args
                .first()
                .is_some_and(|arg| arg.ty == "ultrafast::orm::Pageable")
        {
            "find_all_paged".into()
        } else {
            name(raw_name, false)
        };
        let rust = unique(&snake, &mut used);
        let reserved = matches!(
            rust.as_str(),
            "new" | "save" | "find_by_id" | "find_all" | "find_all_paged" | "delete" | "rows"
        );
        if snake == "delete_by_id" && entity.is_some_and(|shape| shape.versioned) {
            valid = false;
            report.add(
                source,
                node,
                "Repository write withheld: optimistic version metadata requires a manual port.",
            );
        }
        let core = entity
            .filter(|_| valid && sql.is_none())
            .and_then(|e| core_method(&snake, &args, &ret, entity_name, e));
        let derived = valid
            && !reserved
            && entity.is_some_and(|entity| {
                sql.is_some()
                    || (rust == snake && derived_query(&snake, &args, &ret, entity_name, entity))
            });
        let body = if let Some(core) = core {
            core
        } else if derived {
            let params = args
                .iter()
                .map(|arg| arg.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "Ok(GeneratedQueries::{rust}(&self.queries{}{}).await?)",
                if params.is_empty() { "" } else { ", " },
                params
            )
        } else {
            report.add(source, node, "Spring Data operation has no faithful ORM translation (typed runtime stub emitted).");
            // A stub's known Java signature is still represented; never fire SQL for it.
            unported(&source.location(node))
        };
        methods.push(Method {
            name: rust,
            args,
            ret,
            tx,
            body,
            sql,
            derived,
        });
    }
    if let Some(entity) = entity {
        let location = source.location(extends);
        inherit(
            base,
            &mut methods,
            &mut used,
            entity,
            entity_name,
            type_tx.clone(),
            unsafe_type,
            &location,
            decl,
            extends,
            report,
        );
    }
    let module = format!("__uf_repository_{index}");
    let rust = &decl.rust;
    let _ = writeln!(
        out,
        "\nmod {module} {{\n    use super::*;\n    use ultrafast::orm::jdbc::JdbcTemplate;"
    );
    if entity.is_some() {
        let _ = writeln!(
            out,
            "    #[ultrafast::orm::repository_trait(entity = {entity_name})]\n    trait GeneratedQueries {{"
        );
        for method in methods.iter().filter(|m| m.derived) {
            if let Some(sql) = &method.sql {
                let _ = writeln!(out, "        #[query({sql:?})]");
            }
            let _ = writeln!(
                out,
                "        async fn {}({}) -> Result<{}, ultrafast::orm::jdbc::DataAccessError>;",
                method.name,
                signature(
                    &method.args,
                    if method.sql.is_some() {
                        Signature::Original
                    } else {
                        Signature::Derived
                    }
                ),
                method.ret
            );
        }
        out.push_str("    }\n");
    }
    let _ = writeln!(
        out,
        "    /// Migrated Spring Data repository `{}`.\n    #[allow(async_fn_in_trait)]\n    pub trait {rust} {{",
        decl.java
    );
    for method in &methods {
        let _ = writeln!(
            out,
            "        /// Spring Data operation.\n        async fn {}({}) -> Result<{}, MigrationError>;",
            method.name,
            signature(&method.args, Signature::Original),
            method.ret
        );
    }
    out.push_str("    }\n");
    if entity.is_some() {
        let _ = writeln!(
            out,
            "    /// Rust ORM implementation for `{rust}`.\n    pub struct {rust}Impl {{ queries: GeneratedQueriesImpl }}\n    impl {rust}Impl {{\n        /// Create a repository on an application-owned JdbcTemplate.\n        pub fn new(jdbc: JdbcTemplate) -> Result<Self, MigrationError> {{\n            Ok(Self {{ queries: GeneratedQueriesImpl::new(jdbc)? }})\n        }}\n    }}"
        );
        if !unsafe_type {
            let bean = bean_name.map_or_else(String::new, |name| format!("(name = {name:?})"));
            let method = name(decl.java, false);
            let _ = writeln!(
                out,
                "    #[ultrafast::configuration]\n    struct Wiring{index};\n    #[ultrafast::configuration]\n    impl Wiring{index} {{\n        #[bean{bean}]\n        fn {method}(jdbc: std::sync::Arc<JdbcTemplate>) -> Result<{rust}Impl, MigrationError> {{\n            {rust}Impl::new((*jdbc).clone())\n        }}\n    }}"
            );
        }
    } else {
        let _ = writeln!(
            out,
            "    /// Spring Data migration stub with no ORM backend.\n    pub struct {rust}Impl;\n    impl {rust}Impl {{\n        /// Reports that this repository has no mapped entity.\n        pub fn new(_jdbc: JdbcTemplate) -> Result<Self, MigrationError> {{ {} }}\n    }}",
            unported(&source.location(extends))
        );
    }
    let _ = writeln!(out, "    impl {rust} for {rust}Impl {{");
    for method in &methods {
        emit_transaction(out, method.tx.as_deref(), &method.body, "        ");
        let _ = writeln!(
            out,
            "        async fn {}({}) -> Result<{}, MigrationError> {{ {} }}",
            method.name,
            signature(
                &method.args,
                if method.body.starts_with("Err(") {
                    Signature::Stub
                } else {
                    Signature::Original
                }
            ),
            method.ret,
            method.body
        );
    }
    let _ = writeln!(out, "    }}\n}}\npub use {module}::{{{rust}, {rust}Impl}};");
}

enum Signature {
    Original,
    Derived,
    Stub,
}

fn signature(args: &[Arg], kind: Signature) -> String {
    let mut signature = "&self".to_owned();
    for arg in args {
        let ident = arg.name.trim_start_matches("r#");
        let name = match kind {
            Signature::Stub => format!("_{ident}"),
            // The pinned ORM derives `let filters = ...` before using the Pageable.
            // Only derived queries bind positionally; named SQL must keep its identifiers.
            Signature::Derived if arg.ty == "ultrafast::orm::Pageable" && ident == "filters" => {
                let mut used = args.iter().map(|a| a.name.clone()).collect();
                unique("__uf_page", &mut used)
            }
            _ => arg.name.clone(),
        };
        let _ = write!(signature, ", {name}: {}", arg.ty);
    }
    signature
}

fn core_method(
    name: &str,
    args: &[Arg],
    ret: &str,
    entity: &str,
    shape: &Entity,
) -> Option<String> {
    let body = match (name, args) {
        ("find_by_id", [id]) if id.ty == shape.id && ret == format!("Option<{entity}>") => {
            format!("find_by_id({})", id.name)
        }
        ("find_all", []) if ret == format!("Vec<{entity}>") => "find_all()".into(),
        ("find_all_paged", [page])
            if page.ty == "ultrafast::orm::Pageable"
                && ret == format!("ultrafast::orm::Page<{entity}>") =>
        {
            format!("find_all_paged({})", page.name)
        }
        ("delete_by_id", [id]) if !shape.writes_blocked() && id.ty == shape.id && ret == "()" => {
            return Some(format!("self.queries.delete({}).await?; Ok(())", id.name));
        }
        _ => return None,
    };
    Some(format!("Ok(self.queries.{body}.await?)"))
}

#[allow(clippy::too_many_arguments)]
fn inherit(
    base: &str,
    methods: &mut Vec<Method>,
    used: &mut BTreeSet<String>,
    entity: &Entity,
    rust: &str,
    tx: Option<String>,
    unsafe_type: bool,
    location: &str,
    decl: &Decl<'_>,
    node: Node<'_>,
    report: &mut Report,
) {
    let mut inherited = Vec::new();
    if matches!(base, "JpaRepository" | "CrudRepository") {
        inherited.extend([
            (
                "find_by_id",
                vec![Arg {
                    name: "id".into(),
                    ty: entity.id.clone(),
                }],
                format!("Option<{rust}>"),
                "Ok(self.queries.find_by_id(id).await?)",
            ),
            (
                "find_all",
                vec![],
                format!("Vec<{rust}>"),
                "Ok(self.queries.find_all().await?)",
            ),
            (
                "save",
                vec![Arg {
                    name: "entity".into(),
                    ty: format!("&mut {rust}"),
                }],
                "()".into(),
                "Ok(self.queries.save(entity).await?)",
            ),
            (
                "delete_by_id",
                vec![Arg {
                    name: "id".into(),
                    ty: entity.id.clone(),
                }],
                "()".into(),
                "self.queries.delete(id).await?; Ok(())",
            ),
        ]);
        report.add(decl.source, node, "Only findById, findAll, save, and deleteById from inherited CRUD are generated (plus unsorted Pageable where declared); bulk operations, sort, flush, and JPA lifecycle require review.");
    }
    if matches!(base, "JpaRepository" | "PagingAndSortingRepository") {
        inherited.push((
            "find_all_paged",
            vec![Arg {
                name: "page".into(),
                ty: "ultrafast::orm::Pageable".into(),
            }],
            format!("ultrafast::orm::Page<{rust}>"),
            "Ok(self.queries.find_all_paged(page).await?)",
        ));
        report.add(
            decl.source,
            node,
            "Spring Data Sort is not generated; Pageable covers unsorted queries only.",
        );
    }
    if matches!(base, "JpaRepository" | "CrudRepository") {
        if entity.partial {
            report.add(decl.source, node, "Inherited writes are disabled for a partial entity mapping: implement omitted associations and write behavior before enabling writes.");
        }
        if entity.versioned {
            report.add(decl.source, node, "Inherited writes are disabled: implement optimistic version checks before enabling writes.");
        }
    }
    for (name, args, ret, body) in inherited {
        if used.insert(name.into()) {
            let body = if unsafe_type
                || entity.writes_blocked() && matches!(name, "save" | "delete_by_id")
            {
                unported(location)
            } else {
                body.into()
            };
            methods.push(Method {
                name: name.into(),
                args,
                ret,
                tx: tx.clone(),
                body,
                sql: None,
                derived: false,
            });
        }
    }
}

fn derived_query(name: &str, args: &[Arg], ret: &str, entity: &str, shape: &Entity) -> bool {
    let (kind, filter, order) = if let Some(order) = name.strip_prefix("find_all_order_by_") {
        ("find", None, Some(order))
    } else if let Some((kind, rest)) = name
        .split_once("_by_")
        .filter(|(kind, _)| matches!(*kind, "find" | "count" | "exists"))
    {
        let (filter, order) = rest
            .split_once("_order_by_")
            .map_or((rest, None), |(f, o)| (f, Some(o)));
        (kind, Some(filter), order)
    } else {
        return false;
    };
    let filters = filter
        .into_iter()
        .flat_map(|n| n.split("_and_"))
        .collect::<Vec<_>>();
    let order_ok = order.is_none_or(|n| {
        let field = n
            .strip_suffix("_asc")
            .or_else(|| n.strip_suffix("_desc"))
            .unwrap_or(n);
        kind == "find" && shape.fields.contains_key(field)
    });
    let paged = args
        .last()
        .is_some_and(|arg| arg.ty == "ultrafast::orm::Pageable");
    let expected = match (kind, paged) {
        ("find", false) => ret == format!("Vec<{entity}>") || ret == format!("Option<{entity}>"),
        ("find", true) => ret == format!("ultrafast::orm::Page<{entity}>"),
        ("count", false) => ret == "i64",
        ("exists", false) => ret == "bool",
        _ => false,
    };
    order_ok
        && expected
        && filters.len() + usize::from(paged) == args.len()
        && filters.iter().zip(args).all(|(filter, arg)| {
            let prefix = filter.strip_suffix("_starting_with");
            shape
                .fields
                .get(prefix.unwrap_or(filter))
                .is_some_and(|ty| ty == &arg.ty && (prefix.is_none() || ty == "String"))
        })
}

fn native_sql(
    ann: java::Annotation<'_>,
    args: &[Arg],
    original: &[String],
    ret: &str,
    entity: &str,
) -> Option<String> {
    let mut opts = ann.args()?;
    if ann.source.text(opts.remove("nativeQuery")?) != "true" {
        return None;
    }
    let sql = java::string(ann.source, opts.remove("value")?)?;
    if !opts.is_empty()
        || !sql
            .split_whitespace()
            .next()?
            .eq_ignore_ascii_case("SELECT")
        || sql.contains(['?', ';'])
        || args.iter().any(|arg| !super::render::scalar(&arg.ty))
    {
        return None;
    }
    if ![
        "i64".into(),
        "bool".into(),
        format!("Vec<{entity}>"),
        format!("Option<{entity}>"),
    ]
    .contains(&ret.to_owned())
    {
        return None;
    }
    let declared: BTreeSet<_> = args
        .iter()
        .map(|arg| arg.name.trim_start_matches("r#"))
        .collect();
    // Restrict to the simple named-parameter subset, without interpreting quotes, casts or comments.
    if sql.contains(['\'', '"']) || sql.contains("--") || sql.contains("/*") || sql.contains("::") {
        return None;
    }
    let used: BTreeSet<_> = sql
        .split(':')
        .skip(1)
        .map(|part| {
            part.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or_default()
        })
        .collect();
    (declared == used
        && args
            .iter()
            .zip(original)
            .all(|(arg, original)| arg.name.trim_start_matches("r#") == original))
    .then_some(sql)
}
