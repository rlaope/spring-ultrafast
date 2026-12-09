//! Stable, owned representation of javac's attributed source trees.

use serde::{Deserialize, Serialize};

/// One based line and column, and a half-open UTF-8 byte range in the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    /// Examples: `java.lang.String`, `java.util.List#add(java.lang.Object)`.
    /// A local declaration includes its source offset to disambiguate shadowing.
    pub id: String,
    pub kind: String,
    pub name: String,
    pub owner: Option<String>,
    /// JVMS descriptor (members and constructors), including the return type.
    pub descriptor: Option<String>,
    /// The declaration type before applying call-site inference/substitution.
    pub declaration_type: Option<String>,
    /// JVM binary spelling of a type declaration (including nested classes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_name: Option<String>,
}

/// A javac constant, preserving non-Unicode Java strings as code units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constant {
    pub kind: String,
    /// Text (including NaN/Infinity); empty when `utf16` carries a string.
    pub value: String,
    /// Exact code units when a Java string contains a lone surrogate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utf16: Option<Vec<u16>>,
}

impl Constant {
    /// Lossless view of a string constant; `None` for other kinds.
    pub fn string_units(&self) -> Option<std::borrow::Cow<'_, [u16]>> {
        if self.kind != "STRING" {
            return None;
        }
        Some(self.utf16.as_deref().map_or_else(
            || std::borrow::Cow::Owned(self.value.encode_utf16().collect()),
            std::borrow::Cow::Borrowed,
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Child {
    /// Name of the tree accessor without `get`, e.g. `MethodSelect` or `Arguments`.
    pub role: String,
    pub node: Node,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// OpenJDK Tree.Kind name. Unsupported kinds must be rejected by codegen.
    pub kind: String,
    pub span: Span,
    pub name: Option<String>,
    /// Attributed type at this site, including applied generic arguments where applicable.
    pub ty: Option<String>,
    pub erased_type: Option<String>,
    pub symbol: Option<Symbol>,
    pub constant: Option<Constant>,
    /// Whether this syntax denotes a name/call binding rather than a declaration.
    pub reference: bool,
    /// Additional bindings for a static import of an overload set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<Symbol>,
    /// Non-tree properties, e.g. `Flags`, `Mode`, `BodyKind`, and `CaseKind`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub properties: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Child>,
}

impl Node {
    /// Source-tree preorder. Evaluation order is defined by Java, not this iterator.
    pub fn walk(&self) -> impl Iterator<Item = &Node> {
        let mut stack = vec![self];
        std::iter::from_fn(move || {
            let node = stack.pop()?;
            stack.extend(node.children.iter().rev().map(|child| &child.node));
            Some(node)
        })
    }

    pub fn child(&self, role: &str) -> Option<&Node> {
        self.children
            .iter()
            .find(|child| child.role == role)
            .map(|child| &child.node)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    /// Relative to the specified source root, with `/` separators.
    pub path: String,
    pub package: String,
    pub tree: Node,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Program {
    pub units: Vec<Unit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declarations: Vec<ClassDeclaration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeclarationOrigin {
    Source { file: String, line: usize },
    Classpath { entry: String },
    Platform,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassDeclaration {
    pub name: String,
    pub binary_name: String,
    pub superclass: Option<String>,
    pub interfaces: Vec<String>,
    pub fields: Vec<MemberDeclaration>,
    pub methods: Vec<MemberDeclaration>,
    #[serde(flatten)]
    pub declaration: Declaration,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declaration {
    pub origin: DeclarationOrigin,
    pub modifiers: u16,
    pub signature: Option<String>,
    pub annotations: Vec<ResolvedAnnotation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberDeclaration {
    pub name: String,
    pub descriptor: String,
    #[serde(default)]
    pub parameters: Vec<ParameterDeclaration>,
    #[serde(flatten)]
    pub declaration: Declaration,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParameterDeclaration {
    pub name: Option<String>,
    pub descriptor: String,
    pub modifiers: u16,
    pub annotations: Vec<ResolvedAnnotation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedAnnotation {
    pub name: String,
    pub runtime_visible: bool,
    pub values: std::collections::BTreeMap<String, AnnotationArgument>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tag", content = "value", rename_all = "snake_case")]
pub enum AnnotationArgument {
    Constant(Constant),
    Enum(String),
    Class(String),
    Array(Vec<Self>),
    Annotation(ResolvedAnnotation),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub units: usize,
    pub resolved: usize,
    pub unresolved: usize,
}

impl Program {
    pub fn stats(&self) -> Stats {
        let mut stats = Stats {
            units: self.units.len(),
            ..Stats::default()
        };
        for node in self
            .units
            .iter()
            .flat_map(|unit| unit.tree.walk())
            .filter(|n| n.reference)
        {
            if node.symbol.is_some() || !node.alternatives.is_empty() {
                stats.resolved += 1;
            } else {
                stats.unresolved += 1;
            }
        }
        stats
    }
}
