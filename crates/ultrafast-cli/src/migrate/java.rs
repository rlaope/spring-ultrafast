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
        simple(self.source.field(self.node, "name")).trim()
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
    imports: Vec<&'a str>,
    static_imports: Vec<&'a str>,
    wildcard_imports: Vec<&'a str>,
}

impl<'a> Decl<'a> {
    pub fn annotation(&self, name: &str) -> Option<Annotation<'a>> {
        annotation(self.source, self.node, name)
    }
    pub fn members(&self, kind: &'static str) -> impl Iterator<Item = Node<'a>> {
        children(self.body).filter(move |n| n.kind() == kind)
    }
}

pub(super) struct Program<'a> {
    pub decls: Vec<Decl<'a>>,
    local_annotations: BTreeMap<String, BTreeSet<&'a str>>,
}

impl<'a> Program<'a> {
    pub fn new(sources: &'a [Source], report: &mut Report) -> Self {
        let mut decls = Vec::new();
        let mut local_annotations = BTreeMap::<_, BTreeSet<_>>::new();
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
            let mut wildcard_imports = Vec::new();
            for node in children(root) {
                match node.kind() {
                    "package_declaration" => {
                        if let Some(name) = children(node)
                            .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))
                        {
                            package = compact(source.text(name));
                        }
                        for ann in annotations(source, node) {
                            ann.report(report, "Package annotation needs manual migration.");
                        }
                    }
                    "import_declaration" => {
                        if let Some(name) = children(node)
                            .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))
                        {
                            let import = source.text(name);
                            if child(node, "asterisk").is_some() {
                                wildcard_imports.push(import);
                            } else if node
                                .children(&mut node.walk())
                                .any(|n| n.kind() == "static")
                            {
                                static_imports.push(import);
                            } else {
                                imports.push(import);
                            }
                        }
                    }
                    _ => {}
                }
            }
            for node in children(root) {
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
                            wildcard_imports: wildcard_imports.clone(),
                        });
                    }
                    "annotation_type_declaration" => {
                        local_annotations
                            .entry(package.clone())
                            .or_default()
                            .insert(source.field(node, "name"));
                        report.add(source, node, "Unsupported top-level Java declaration.");
                    }
                    "package_declaration" | "import_declaration" => {}
                    _ => report.add(source, node, "Unsupported top-level Java declaration."),
                }
            }
        }
        Self {
            decls,
            local_annotations,
        }
    }

    pub fn annotation_in(&self, from: &Decl<'_>, ann: Annotation<'_>, packages: &[&str]) -> bool {
        let raw = compact(ann.source.field(ann.node, "name"));
        let simple = ann.name();
        let matches_package = |qualified: &str| {
            qualified
                .rsplit_once('.')
                .is_some_and(|(package, _)| packages.contains(&package))
        };
        if raw.contains('.') {
            return matches_package(&raw);
        }
        if let Some(import) = from
            .imports
            .iter()
            .chain(&from.static_imports)
            .find(|import| self::simple(import).trim() == simple)
        {
            return matches_package(&compact(import));
        }
        if self
            .local_annotations
            .get(&from.package)
            .is_some_and(|names| names.contains(simple))
        {
            return packages.contains(&from.package.as_str());
        }
        if from.wildcard_imports.iter().any(|import| {
            let package = compact(import);
            !packages.contains(&package.as_str())
                && self
                    .local_annotations
                    .get(&package)
                    .is_some_and(|names| names.contains(simple))
        }) {
            return false;
        }
        // Also accept bare names in source snippets without a conflicting import.
        from.wildcard_imports.is_empty()
            || packages.contains(&"java.lang")
            || from
                .wildcard_imports
                .iter()
                .any(|import| packages.contains(&compact(import).as_str()))
    }

    pub fn resolve(&self, from: &Decl<'_>, java: &str) -> Option<usize> {
        let exact = |qualified: &str| {
            self.decls
                .iter()
                .position(|target| qualified == format!("{}.{}", target.package, target.java))
        };
        if java.contains('.') {
            return exact(java);
        }
        if let Some(import) = from.imports.iter().find(|import| simple(import) == java) {
            return exact(import);
        }
        if let Some(found) = exact(&format!("{}.{}", from.package, java)) {
            return Some(found);
        }
        // Without an import, do not guess a same-named type from another package.
        None
    }

    pub fn ty(&self, from: &Decl<'_>, raw: &str, boxed: bool) -> Option<String> {
        let java = compact(raw);
        if let Some(element) = java.strip_suffix("[]") {
            return if element == "byte" {
                Some("Vec<u8>".into())
            } else {
                Some(format!("Vec<{}>", self.ty(from, element, false)?))
            };
        }
        if let Some((base, argument)) = generic(&java) {
            let (wrapper, boxed) = match simple(base) {
                "List" | "Collection" | "Iterable" => ("Vec", false),
                "Optional" => ("Option", boxed),
                "Page" => ("ultrafast::orm::Page", false),
                _ => return None,
            };
            return Some(format!("{wrapper}<{}>", self.ty(from, argument, boxed)?));
        }
        if let Some(id) = self.resolve(from, &java) {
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
        Some(
            match simple(&java) {
                "void" => "()",
                "boolean" | "Boolean" => "bool",
                "byte" | "Byte" => "i8",
                "short" | "Short" => "i16",
                "int" | "Integer" => "i32",
                "long" | "Long" => "i64",
                "float" | "Float" => "f32",
                "double" | "Double" => "f64",
                "char" | "Character" => "char",
                "String" => "String",
                "LocalDate" => "chrono::NaiveDate",
                "LocalDateTime" => "chrono::NaiveDateTime",
                "LocalTime" => "chrono::NaiveTime",
                "Instant" => "chrono::DateTime<chrono::Utc>",
                "Pageable" => "ultrafast::orm::Pageable",
                _ => return None,
            }
            .into(),
        )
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
