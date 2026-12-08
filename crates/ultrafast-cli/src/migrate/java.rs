use std::collections::{BTreeMap, BTreeSet};

use heck::{ToSnakeCase, ToUpperCamelCase};
use tree_sitter::{Node, Tree};

use super::Report;

pub(super) struct Source {
    pub path: String,
    pub text: String,
    pub tree: Tree,
}

impl Source {
    pub fn text(&self, node: Node<'_>) -> &str {
        node.utf8_text(self.text.as_bytes()).unwrap_or_default()
    }

    pub fn location(&self, node: Node<'_>) -> String {
        format!("{}:{}", self.path, node.start_position().row + 1)
    }

    pub fn field(&self, node: Node<'_>, key: &str) -> &str {
        node.child_by_field_name(key).map_or("", |n| self.text(n))
    }

    pub fn type_field(&self, node: Node<'_>) -> Option<String> {
        type_spelling(self, node.child_by_field_name("type")?)
    }
}

fn significant_children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    node.children(&mut node.walk())
        .filter(|child| !child.is_extra())
        .collect::<Vec<_>>()
        .into_iter()
}

fn spelling(source: &Source, node: Node<'_>, type_syntax: bool) -> Option<String> {
    fn append(source: &Source, node: Node<'_>, type_syntax: bool, out: &mut String) -> Option<()> {
        match node.kind() {
            "identifier" | "type_identifier" | "." => out.push_str(source.text(node)),
            "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "void_type"
            | "<"
            | ">"
            | ","
            | "["
            | "]"
                if type_syntax =>
            {
                out.push_str(source.text(node))
            }
            "scoped_identifier" | "scoped_type_identifier" | "field_access" => {
                for token in significant_children(node) {
                    append(source, token, false, out)?;
                }
            }
            "generic_type" | "type_arguments" | "array_type" | "dimensions" if type_syntax => {
                for token in significant_children(node) {
                    append(source, token, true, out)?;
                }
            }
            // Do not erase annotations, wildcards, or other unsupported type syntax.
            _ => return None,
        }
        Some(())
    }

    let mut out = String::new();
    append(source, node, type_syntax, &mut out)?;
    Some(out)
}

pub(super) fn type_spelling(source: &Source, node: Node<'_>) -> Option<String> {
    spelling(source, node, true)
}

pub(super) fn supertype_name(source: &Source, node: Node<'_>) -> Option<String> {
    let name = type_spelling(source, node)?;
    Some(match generic(&name) {
        Some((base, _)) => base.to_owned(),
        None => name,
    })
}

pub(super) fn children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
        .collect::<Vec<_>>()
        .into_iter()
}

pub(super) fn child<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    children(node).find(|n| n.kind() == kind)
}

pub(super) fn modifiers(node: Node<'_>) -> Option<Node<'_>> {
    child(node, "modifiers")
}

pub(super) fn has_modifier(node: Node<'_>, keyword: &str) -> bool {
    modifiers(node).is_some_and(|mods| {
        let mut cursor = mods.walk();
        mods.children(&mut cursor).any(|n| n.kind() == keyword)
    })
}

#[derive(Clone, Copy)]
pub(super) struct Annotation<'a> {
    pub source: &'a Source,
    pub node: Node<'a>,
}

impl<'a> Annotation<'a> {
    pub fn name(self) -> &'a str {
        self.node.child_by_field_name("name").map_or("", |name| {
            self.source
                .text(name.child_by_field_name("name").unwrap_or(name))
        })
    }

    fn qualified_name(self) -> Option<String> {
        spelling(self.source, self.node.child_by_field_name("name")?, false)
    }

    pub fn args(self) -> Option<BTreeMap<&'a str, Node<'a>>> {
        let mut args = BTreeMap::new();
        for arg in self
            .node
            .child_by_field_name("arguments")
            .into_iter()
            .flat_map(children)
        {
            let (key, value) = if arg.kind() == "element_value_pair" {
                (
                    self.source.field(arg, "key"),
                    arg.child_by_field_name("value")?,
                )
            } else {
                ("value", arg)
            };
            if args.insert(key, value).is_some() {
                return None;
            }
        }
        Some(args)
    }

    pub fn string(self) -> Option<String> {
        let args = self.args()?;
        if args.len() != 1 {
            return None;
        }
        string(self.source, *args.get("value")?)
    }

    pub fn marker(self) -> bool {
        self.args().is_some_and(|args| args.is_empty())
    }

    pub fn report(self, report: &mut Report, reason: impl Into<String>) {
        report.add(self.source, self.node, reason);
    }
}

fn is_annotation(node: Node<'_>) -> bool {
    matches!(node.kind(), "annotation" | "marker_annotation")
}

pub(super) fn annotations<'a>(
    source: &'a Source,
    node: Node<'a>,
) -> impl Iterator<Item = Annotation<'a>> {
    children(node)
        .flat_map(|n| {
            if n.kind() == "modifiers" {
                children(n).collect::<Vec<_>>()
            } else if is_annotation(n) {
                vec![n]
            } else {
                Vec::new()
            }
        })
        .filter(|n| is_annotation(*n))
        .map(|node| Annotation { source, node })
}

pub(super) fn annotation<'a>(
    source: &'a Source,
    node: Node<'a>,
    name: &str,
) -> Option<Annotation<'a>> {
    annotations(source, node).find(|a| a.name() == name)
}

pub(super) fn simple(text: &str) -> &str {
    text.rsplit('.').next().unwrap_or(text)
}

pub(super) fn elements(node: Node<'_>) -> Vec<Node<'_>> {
    if node.kind() == "element_value_array_initializer" {
        children(node).collect()
    } else {
        vec![node]
    }
}

pub(super) fn string(source: &Source, node: Node<'_>) -> Option<String> {
    if node.kind() != "string_literal" {
        return None;
    }
    let text = source.text(node);
    if text.starts_with("\"\"\"") {
        return None;
    }
    let mut chars = text.strip_prefix('"')?.strip_suffix('"')?.chars();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        if c != '\\' {
            result.push(c);
            continue;
        }
        result.push(match chars.next()? {
            'b' => '\u{0008}',
            't' => '\t',
            'n' => '\n',
            'f' => '\u{000c}',
            'r' => '\r',
            's' => ' ',
            '\\' => '\\',
            '\'' => '\'',
            '"' => '"',
            // Unicode pre-processing and octal escapes require a separate Java lexical pass.
            _ => return None,
        });
    }
    Some(result)
}

pub(super) struct Decl<'a> {
    pub source: &'a Source,
    pub node: Node<'a>,
    pub body: Node<'a>,
    pub java: &'a str,
    pub rust: String,
    package: String,
    imports: Vec<String>,
    static_imports: Vec<String>,
    wildcard_imports: Vec<String>,
    static_wildcards: bool,
}

impl<'a> Decl<'a> {
    pub fn annotation(&self, name: &str) -> Option<Annotation<'a>> {
        annotation(self.source, self.node, name)
    }
    pub fn members(&self, kind: &'static str) -> impl Iterator<Item = Node<'a>> {
        children(self.body).filter(move |n| n.kind() == kind)
    }

    fn single_imports(&self, name: &str) -> BTreeSet<&str> {
        self.imports
            .iter()
            .chain(&self.static_imports)
            .map(String::as_str)
            .filter(|import| simple(import) == name)
            .collect()
    }

    fn lexical_type(&self, name: &str) -> bool {
        children(self.body)
            .any(|node| is_type_declaration(node) && self.source.field(node, "name") == name)
            || self
                .node
                .child_by_field_name("type_parameters")
                .is_some_and(|params| {
                    children(params).any(|param| {
                        child(param, "type_identifier").is_some_and(|n| self.source.text(n) == name)
                    })
                })
    }
}

pub(super) fn is_type_declaration(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "class_declaration"
            | "interface_declaration"
            | "record_declaration"
            | "enum_declaration"
            | "annotation_type_declaration"
    )
}

pub(super) struct Program<'a> {
    pub decls: Vec<Decl<'a>>,
    local_types: BTreeMap<String, BTreeSet<&'a str>>,
}

impl<'a> Program<'a> {
    pub fn new(sources: &'a [Source], report: &mut Report) -> Self {
        let mut decls = Vec::new();
        let mut local_types = BTreeMap::<_, BTreeSet<_>>::new();
        let mut reserved = BTreeSet::from_iter(
            [
                "MigrationError",
                "String",
                "Vec",
                "Box",
                "Result",
                "Option",
                "Ok",
                "Err",
                "Some",
                "None",
                "Self",
                "Default",
                "GeneratedQueries",
                "GeneratedQueriesImpl",
                "JdbcTemplate",
            ]
            .map(str::to_owned),
        );
        for source in sources {
            let root = source.tree.root_node();
            if root.has_error() {
                report.add(source, root, "Java syntax error: this file was not partially converted; no routes or bindings were inferred from it.");
                continue;
            }
            let mut package = String::new();
            let mut imports = Vec::new();
            let mut static_imports = Vec::new();
            let mut static_wildcards = false;
            let mut wildcard_imports = Vec::new();
            for node in children(root) {
                match node.kind() {
                    "package_declaration" => {
                        if let Some(name) = children(node)
                            .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))
                        {
                            package = spelling(source, name, false).unwrap_or_default();
                        }
                        for ann in annotations(source, node) {
                            ann.report(report, "Package annotation needs manual migration.");
                        }
                    }
                    "import_declaration" => {
                        if let Some(name) = children(node)
                            .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))
                            && let Some(import) = spelling(source, name, false)
                        {
                            let is_static =
                                significant_children(node).any(|n| n.kind() == "static");
                            match (is_static, child(node, "asterisk").is_some()) {
                                (false, false) => imports.push(import),
                                (false, true) => wildcard_imports.push(import),
                                (true, false) => static_imports.push(import),
                                (true, true) => static_wildcards = true,
                            }
                        }
                    }
                    _ => {}
                }
            }
            for node in children(root) {
                if is_type_declaration(node) {
                    local_types
                        .entry(package.clone())
                        .or_default()
                        .insert(source.field(node, "name"));
                }
                match node.kind() {
                    "class_declaration" | "interface_declaration" | "record_declaration" => {
                        let java = source.field(node, "name");
                        let Some(body) = node.child_by_field_name("body") else {
                            continue;
                        };
                        let base = name(java, true);
                        let mut rust = base.clone();
                        let mut n = 2;
                        while reserved.contains(&rust) || reserved.contains(&format!("{rust}Impl"))
                        {
                            rust = format!("{base}{n}");
                            n += 1;
                        }
                        reserved.insert(rust.clone());
                        reserved.insert(format!("{rust}Impl"));
                        decls.push(Decl {
                            source,
                            node,
                            body,
                            java,
                            rust,
                            package: package.clone(),
                            imports: imports.clone(),
                            static_imports: static_imports.clone(),
                            static_wildcards,
                            wildcard_imports: wildcard_imports.clone(),
                        });
                    }
                    "package_declaration" | "import_declaration" => {}
                    _ => report.add(source, node, "Unsupported top-level Java declaration."),
                }
            }
        }
        Self { decls, local_types }
    }

    fn local_type(&self, package: &str, name: &str) -> bool {
        self.local_types
            .get(package)
            .is_some_and(|names| names.contains(name))
    }

    fn qualified_unshadowed(&self, from: &Decl<'_>, package: &str) -> bool {
        let head = package.split('.').next().unwrap_or_default();
        // Without a classpath, an on-demand static import can introduce a
        // member type that takes precedence over a package-name prefix.
        !from.static_wildcards
            && !from.lexical_type(head)
            && !self.local_type(&from.package, head)
            && from.single_imports(head).is_empty()
            && !from
                .wildcard_imports
                .iter()
                .any(|scope| self.local_type(scope, head))
    }

    pub fn annotation_in(&self, from: &Decl<'_>, ann: Annotation<'_>, packages: &[&str]) -> bool {
        ann.qualified_name()
            .is_some_and(|name| self.symbol_in(from, &name, packages))
    }

    pub fn symbol_in(&self, from: &Decl<'_>, name: &str, packages: &[&str]) -> bool {
        if let Some((package, _)) = name.rsplit_once('.') {
            return packages.contains(&package) && self.qualified_unshadowed(from, package);
        }
        if from.lexical_type(name) {
            return false;
        }
        let imports = from.single_imports(name);
        if !imports.is_empty() {
            return imports.len() == 1
                && imports.into_iter().all(|import| {
                    import
                        .rsplit_once('.')
                        .is_some_and(|(scope, _)| packages.contains(&scope))
                });
        }
        if self.local_type(&from.package, name) {
            return packages.contains(&from.package.as_str());
        }
        if from.static_wildcards
            || from
                .wildcard_imports
                .iter()
                .any(|scope| !packages.contains(&scope.as_str()) && self.local_type(scope, name))
        {
            return false;
        }
        let mut candidates = packages.iter().filter(|&&package| {
            package == "java.lang" || from.wildcard_imports.iter().any(|import| import == package)
        });
        if candidates.next().is_some() {
            return candidates.next().is_none();
        }
        // Keep bare-name snippets working when no import competes with that spelling.
        from.wildcard_imports.is_empty()
    }

    pub fn resolve(&self, from: &Decl<'_>, java: &str) -> Option<usize> {
        let exact = |package: &str, name: &str| {
            let mut matches = self
                .decls
                .iter()
                .enumerate()
                .filter(|(_, target)| target.package == package && target.java == name);
            let (id, _) = matches.next()?;
            matches.next().is_none().then_some(id)
        };
        let qualified = |name: &str| {
            let (package, name) = name.rsplit_once('.')?;
            exact(package, name)
        };
        if let Some((package, _)) = java.rsplit_once('.') {
            return self
                .qualified_unshadowed(from, package)
                .then(|| qualified(java))
                .flatten();
        }
        if from.lexical_type(java) {
            return None;
        }
        let imports = from.single_imports(java);
        if !imports.is_empty() {
            return (imports.len() == 1)
                .then(|| qualified(imports.into_iter().next()?))
                .flatten();
        }
        if self.local_type(&from.package, java) {
            return exact(&from.package, java);
        }
        // No classpath: multiple on-demand scopes could hide an ambiguous external type.
        if !from.static_wildcards
            && let [scope] = &from.wildcard_imports[..]
        {
            return exact(scope, java);
        }
        None
    }

    pub fn enum_value(
        &self,
        from: &Decl<'_>,
        node: Node<'_>,
        ty: &str,
        packages: &[&str],
    ) -> Option<String> {
        let name = spelling(from.source, node, false)?;
        if let Some((qualifier, value)) = name.rsplit_once('.') {
            return (simple(qualifier) == ty && self.symbol_in(from, qualifier, packages))
                .then(|| value.to_owned());
        }
        let mut imports = from
            .static_imports
            .iter()
            .filter(|import| simple(import) == name);
        let (qualifier, _) = imports.next()?.rsplit_once('.')?;
        let (package, enum_type) = qualifier.rsplit_once('.')?;
        (imports.all(|import| {
            import
                .rsplit_once('.')
                .is_some_and(|(base, _)| base == qualifier)
        }) && enum_type == ty
            && packages.contains(&package))
        .then_some(name)
    }

    pub fn field_type(&self, from: &Decl<'_>, node: Node<'_>, boxed: bool) -> Option<String> {
        self.ty(from, &from.source.type_field(node)?, boxed)
    }

    pub fn ty(&self, from: &Decl<'_>, java: &str, boxed: bool) -> Option<String> {
        if let Some(element) = java.strip_suffix("[]") {
            return if element == "byte" {
                Some("Vec<u8>".into())
            } else {
                Some(format!("Vec<{}>", self.ty(from, element, false)?))
            };
        }
        if let Some((base, argument)) = generic(java) {
            let (wrapper, boxed) = match simple(base) {
                "List" | "Collection" if self.symbol_in(from, base, &["java.util"]) => {
                    ("Vec", false)
                }
                "Iterable" if self.symbol_in(from, base, &["java.lang"]) => ("Vec", false),
                "Optional" if self.symbol_in(from, base, &["java.util"]) => ("Option", boxed),
                "Page" if self.symbol_in(from, base, &["org.springframework.data.domain"]) => {
                    ("ultrafast::orm::Page", false)
                }
                _ => return None,
            };
            return Some(format!("{wrapper}<{}>", self.ty(from, argument, boxed)?));
        }
        if let Some(id) = self.resolve(from, java) {
            let target = &self.decls[id];
            if target.node.kind() == "interface_declaration" {
                return None;
            }
            return Some(if boxed {
                format!("Box<{}>", target.rust)
            } else {
                target.rust.clone()
            });
        }
        let rust = match java {
            "void" => "()",
            "boolean" => "bool",
            "byte" => "i8",
            "short" => "i16",
            "int" => "i32",
            "long" => "i64",
            "float" => "f32",
            "double" => "f64",
            "char" => "char",
            _ => {
                let (package, rust) = match simple(java) {
                    "Boolean" => ("java.lang", "bool"),
                    "Byte" => ("java.lang", "i8"),
                    "Short" => ("java.lang", "i16"),
                    "Integer" => ("java.lang", "i32"),
                    "Long" => ("java.lang", "i64"),
                    "Float" => ("java.lang", "f32"),
                    "Double" => ("java.lang", "f64"),
                    "Character" => ("java.lang", "char"),
                    "String" => ("java.lang", "String"),
                    "LocalDate" => ("java.time", "chrono::NaiveDate"),
                    "LocalDateTime" => ("java.time", "chrono::NaiveDateTime"),
                    "LocalTime" => ("java.time", "chrono::NaiveTime"),
                    "Instant" => ("java.time", "chrono::DateTime<chrono::Utc>"),
                    "Pageable" => (
                        "org.springframework.data.domain",
                        "ultrafast::orm::Pageable",
                    ),
                    _ => return None,
                };
                if !self.symbol_in(from, java, &[package]) {
                    return None;
                }
                rust
            }
        };
        Some(rust.into())
    }
}

pub(super) fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

pub(super) fn generic(text: &str) -> Option<(&str, &str)> {
    let (base, arguments) = text.split_once('<')?;
    Some((base, arguments.strip_suffix('>')?))
}

pub(super) fn name(java: &str, upper: bool) -> String {
    let clean: String = java
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let mut name = if upper {
        clean.to_upper_camel_case()
    } else {
        clean.to_snake_case()
    };
    if name.is_empty() || name.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        name.insert_str(0, if upper { "Java" } else { "java_" });
    }
    if matches!(name.as_str(), "self" | "Self" | "super" | "crate") {
        return format!("{name}_java");
    }
    if matches!(
        name.as_str(),
        "abstract"
            | "as"
            | "async"
            | "await"
            | "become"
            | "box"
            | "break"
            | "const"
            | "continue"
            | "do"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "final"
            | "fn"
            | "for"
            | "gen"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "macro"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "override"
            | "priv"
            | "pub"
            | "ref"
            | "return"
            | "static"
            | "struct"
            | "trait"
            | "true"
            | "try"
            | "type"
            | "typeof"
            | "union"
            | "unsafe"
            | "unsized"
            | "use"
            | "virtual"
            | "where"
            | "while"
            | "yield"
    ) {
        name.insert_str(0, "r#");
    }
    name
}

pub(super) fn unique(base: &str, used: &mut BTreeSet<String>) -> String {
    let mut name = base.to_owned();
    let mut n = 2;
    while !used.insert(name.clone()) {
        name = format!("{}_{n}", base.trim_start_matches("r#"));
        n += 1;
    }
    name
}

pub(super) fn sql_ident(text: &str) -> bool {
    text.len() <= 63
        && text
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_lowercase() || *b == b'_')
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_wildcard_makes_qualified_types_ambiguous() {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_java::LANGUAGE.into())
            .unwrap();
        let sources: Vec<_> = [
            (
                "Marker.java",
                "package fixtures; public interface Marker {}",
            ),
            ("Direct.java", "package sample; class Direct {}"),
            (
                "Imported.java",
                "package sample; import static sample.Support.*; class Imported {}",
            ),
        ]
        .into_iter()
        .map(|(path, text)| {
            let tree = parser.parse(text, None).unwrap();
            assert!(!tree.root_node().has_error());
            Source {
                path: path.into(),
                text: text.into(),
                tree,
            }
        })
        .collect();
        let program = Program::new(&sources, &mut Report::default());
        let [marker, direct, imported] = &program.decls[..] else {
            panic!("expected one declaration per fixture");
        };
        assert_eq!(marker.java, "Marker");
        assert!(imported.static_wildcards);
        assert!(program.resolve(direct, "fixtures.Marker").is_some());
        assert!(program.symbol_in(direct, "fixtures.Marker", &["fixtures"]));
        assert!(program.resolve(imported, "fixtures.Marker").is_none());
        assert!(!program.symbol_in(imported, "fixtures.Marker", &["fixtures"]));
    }

    #[test]
    fn annotation_constants_are_java_string_literals_not_source_substrings() {
        let text = r#"@Value("${test:line\nwith \"quotes\"}") class App {}"#;
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_java::LANGUAGE.into())
            .unwrap();
        let tree = parser.parse(text, None).unwrap();
        assert!(!tree.root_node().has_error());
        let source = Source {
            path: "App.java".into(),
            text: text.into(),
            tree,
        };
        let declaration = child(source.tree.root_node(), "class_declaration").unwrap();
        let value = annotation(&source, declaration, "Value").unwrap();
        assert_eq!(
            value.string().as_deref(),
            Some("${test:line\nwith \"quotes\"}")
        );
    }
}
