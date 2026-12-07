//! Abstract syntax tree. Spring: `org.springframework.expression.spel.ast.*`.

use crate::value::{java_double, java_float};

/// Operator nodes (Spring: subclasses of `ast.Operator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// `and` / `&&` (Spring: `OpAnd`).
    And,
    /// `or` / `||` (Spring: `OpOr`).
    Or,
    /// `+`, unary or binary (Spring: `OpPlus`).
    Plus,
    /// `-`, unary or binary (Spring: `OpMinus`).
    Minus,
    /// `*` (Spring: `OpMultiply`).
    Multiply,
    /// `/` / `div` (Spring: `OpDivide`).
    Divide,
    /// `%` / `mod` (Spring: `OpModulus`).
    Modulus,
    /// `^` (Spring: `OperatorPower`).
    Power,
    /// `==` / `eq` (Spring: `OpEQ`).
    Eq,
    /// `!=` / `ne` (Spring: `OpNE`).
    Ne,
    /// `<` / `lt` (Spring: `OpLT`).
    Lt,
    /// `<=` / `le` (Spring: `OpLE`).
    Le,
    /// `>` / `gt` (Spring: `OpGT`).
    Gt,
    /// `>=` / `ge` (Spring: `OpGE`).
    Ge,
    /// `instanceof` (Spring: `OperatorInstanceof`).
    Instanceof,
    /// `matches` (Spring: `OperatorMatches`).
    Matches,
    /// `between` (Spring: `OperatorBetween`).
    Between,
    /// `++` (Spring: `OpInc`).
    Inc {
        /// `x++` rather than `++x`.
        postfix: bool,
    },
    /// `--` (Spring: `OpDec`).
    Dec {
        /// `x--` rather than `--x`.
        postfix: bool,
    },
}

impl Operator {
    /// Spring: `Operator#getOperatorName`.
    pub fn name(self) -> &'static str {
        match self {
            Operator::And => "and",
            Operator::Or => "or",
            Operator::Plus => "+",
            Operator::Minus => "-",
            Operator::Multiply => "*",
            Operator::Divide => "/",
            Operator::Modulus => "%",
            Operator::Power => "^",
            Operator::Eq => "==",
            Operator::Ne => "!=",
            Operator::Lt => "<",
            Operator::Le => "<=",
            Operator::Gt => ">",
            Operator::Ge => ">=",
            Operator::Instanceof => "instanceof",
            Operator::Matches => "matches",
            Operator::Between => "between",
            Operator::Inc { .. } => "++",
            Operator::Dec { .. } => "--",
        }
    }
}

/// Selection variant (Spring: `Selection.ALL/FIRST/LAST`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionKind {
    /// `?[...]`.
    All,
    /// `^[...]`.
    First,
    /// `$[...]`.
    Last,
}

/// Node payload.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// Spring: `IntLiteral`.
    IntLiteral(i32),
    /// Spring: `LongLiteral`.
    LongLiteral(i64),
    /// Spring: `FloatLiteral`.
    FloatLiteral(f32),
    /// Spring: `RealLiteral`.
    RealLiteral(f64),
    /// Spring: `StringLiteral` (unquoted value).
    StringLiteral(String),
    /// Spring: `BooleanLiteral`.
    BooleanLiteral(bool),
    /// Spring: `NullLiteral`.
    NullLiteral,
    /// Spring: `Operator` subclasses.
    Op(Operator),
    /// Spring: `OperatorNot`.
    Not,
    /// Spring: `Ternary`.
    Ternary,
    /// Spring: `Elvis`.
    Elvis,
    /// Spring: `Assign`.
    Assign,
    /// Spring: `CompoundExpression`.
    Compound,
    /// Spring: `PropertyOrFieldReference`.
    Property {
        /// `?.name`.
        null_safe: bool,
        /// Property name.
        name: String,
    },
    /// Spring: `MethodReference` (children are the arguments).
    Method {
        /// `?.name(..)`.
        null_safe: bool,
        /// Method name.
        name: String,
    },
    /// Spring: `VariableReference` (`#name`, `#this`, `#root`).
    Variable(String),
    /// Spring: `FunctionReference` (`#name(..)`).
    Function(String),
    /// Spring: `Indexer`.
    Indexer {
        /// `?.[..]`.
        null_safe: bool,
    },
    /// Spring: `Selection`.
    Selection {
        /// `?.?[..]`.
        null_safe: bool,
        /// Variant.
        kind: SelectionKind,
    },
    /// Spring: `Projection`.
    Projection {
        /// `?.![..]`.
        null_safe: bool,
    },
    /// Spring: `InlineList`.
    InlineList {
        /// Spring: `InlineList#isConstant`.
        constant: bool,
    },
    /// Spring: `InlineMap` (children alternate key, value).
    InlineMap {
        /// Spring: `InlineMap#isConstant`.
        constant: bool,
    },
    /// Spring: `TypeReference` (child: the qualified id).
    TypeReference {
        /// Array dimensions (`T(int[][])`).
        dims: usize,
    },
    /// Spring: `QualifiedIdentifier` (children: identifiers).
    QualifiedIdentifier,
    /// Spring: `Identifier`.
    Identifier(String),
    /// Spring: `ConstructorReference` (child 0: the type; then arguments or initializer).
    Constructor {
        /// `Some` for array construction: one entry per `[..]`, `None` for `[]`.
        array_dims: Option<Vec<Option<Box<Node>>>>,
        /// Array initializer present (`new int[] {1,2}`), stored as child 1.
        has_initializer: bool,
    },
    /// Spring: `BeanReference` (`@name`, `&name`).
    BeanReference(String),
}

/// An AST node. Spring: `SpelNodeImpl`.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Payload.
    pub kind: NodeKind,
    /// Spring: `getStartPosition`.
    pub start: i32,
    /// Spring: `getEndPosition`.
    pub end: i32,
    /// Spring: `getChild(i)`.
    pub children: Vec<Node>,
}

impl Node {
    pub(crate) fn new(kind: NodeKind, start: i32, end: i32, children: Vec<Node>) -> Self {
        Node {
            kind,
            start,
            end,
            children,
        }
    }

    /// Spring: `getStartPosition`.
    pub fn start_position(&self) -> i32 {
        self.start
    }

    /// Spring: `getEndPosition`.
    pub fn end_position(&self) -> i32 {
        self.end
    }

    /// Spring: `getChildCount`.
    pub fn child_count(&self) -> usize {
        self.children.len()
    }

    /// Spring: `getChild`.
    pub fn child(&self, i: usize) -> &Node {
        &self.children[i]
    }

    /// Spring: `Operator#getLeftOperand`.
    pub fn left_operand(&self) -> &Node {
        &self.children[0]
    }

    /// Spring: `Operator#getRightOperand`.
    pub fn right_operand(&self) -> &Node {
        &self.children[1]
    }

    /// Spring: `Operator#getOperatorName` (`None` for non-operators).
    pub fn operator_name(&self) -> Option<&'static str> {
        match self.kind {
            NodeKind::Op(op) => Some(op.name()),
            _ => None,
        }
    }

    /// Spring: `InlineList#isConstant` / `InlineMap#isConstant`.
    pub fn is_constant(&self) -> bool {
        matches!(
            self.kind,
            NodeKind::InlineList { constant: true } | NodeKind::InlineMap { constant: true }
        )
    }

    /// Spring: `SpelNodeImpl#isNullSafe`.
    pub fn is_null_safe(&self) -> bool {
        match &self.kind {
            NodeKind::Property { null_safe, .. }
            | NodeKind::Method { null_safe, .. }
            | NodeKind::Indexer { null_safe }
            | NodeKind::Selection { null_safe, .. }
            | NodeKind::Projection { null_safe } => *null_safe,
            _ => false,
        }
    }

    /// Spring: `Literal#isNumberLiteral`.
    pub fn is_number_literal(&self) -> bool {
        matches!(
            self.kind,
            NodeKind::IntLiteral(_)
                | NodeKind::LongLiteral(_)
                | NodeKind::FloatLiteral(_)
                | NodeKind::RealLiteral(_)
        )
    }

    /// True for literal nodes.
    pub fn is_literal(&self) -> bool {
        self.is_number_literal()
            || matches!(
                self.kind,
                NodeKind::StringLiteral(_) | NodeKind::BooleanLiteral(_) | NodeKind::NullLiteral
            )
    }

    /// Spring: `OpMinus#isNegativeNumberLiteral`.
    pub fn is_negative_number_literal(&self) -> bool {
        matches!(self.kind, NodeKind::Op(Operator::Minus))
            && self.children.len() == 1
            && self.children[0].is_number_literal()
    }

    /// Spring: `SpelNode#toStringAST`.
    pub fn to_string_ast(&self) -> String {
        match &self.kind {
            NodeKind::IntLiteral(v) => v.to_string(),
            NodeKind::LongLiteral(v) => v.to_string(),
            NodeKind::FloatLiteral(v) => java_float(*v),
            NodeKind::RealLiteral(v) => java_double(*v),
            NodeKind::StringLiteral(s) => format!("'{}'", s.replace('\'', "''")),
            NodeKind::BooleanLiteral(b) => b.to_string(),
            NodeKind::NullLiteral => "null".into(),
            NodeKind::Op(op) => match op {
                Operator::Inc { postfix } | Operator::Dec { postfix } => {
                    let ast = self.children[0].to_string_ast();
                    if *postfix {
                        format!("{ast}{}", op.name())
                    } else {
                        format!("{}{ast}", op.name())
                    }
                }
                Operator::Plus | Operator::Minus if self.children.len() < 2 => {
                    format!("{}{}", op.name(), self.children[0].to_string_ast())
                }
                _ => {
                    let mut sb = String::from("(");
                    sb.push_str(&self.children[0].to_string_ast());
                    for c in &self.children[1..] {
                        sb.push(' ');
                        sb.push_str(op.name());
                        sb.push(' ');
                        sb.push_str(&c.to_string_ast());
                    }
                    sb.push(')');
                    sb
                }
            },
            NodeKind::Not => format!("!{}", self.children[0].to_string_ast()),
            NodeKind::Ternary => format!(
                "({} ? {} : {})",
                self.children[0].to_string_ast(),
                self.children[1].to_string_ast(),
                self.children[2].to_string_ast()
            ),
            NodeKind::Elvis => format!(
                "({} ?: {})",
                self.children[0].to_string_ast(),
                self.children[1].to_string_ast()
            ),
            NodeKind::Assign => format!(
                "{}={}",
                self.children[0].to_string_ast(),
                self.children[1].to_string_ast()
            ),
            NodeKind::Compound => {
                let mut sb = String::new();
                for (i, c) in self.children.iter().enumerate() {
                    sb.push_str(&c.to_string_ast());
                    if let Some(next) = self.children.get(i + 1) {
                        if next.is_null_safe() {
                            sb.push_str("?.");
                        } else if !matches!(next.kind, NodeKind::Indexer { .. }) {
                            sb.push('.');
                        }
                    }
                }
                sb
            }
            NodeKind::Property { name, .. } => name.clone(),
            NodeKind::Method { name, .. } => format!("{name}{}", join_args(&self.children)),
            NodeKind::Variable(name) => format!("#{name}"),
            NodeKind::Function(name) => format!("#{name}{}", join_args(&self.children)),
            NodeKind::Indexer { .. } => format!("[{}]", self.children[0].to_string_ast()),
            NodeKind::Selection { kind, .. } => {
                let prefix = match kind {
                    SelectionKind::All => "?[",
                    SelectionKind::First => "^[",
                    SelectionKind::Last => "$[",
                };
                format!("{prefix}{}]", self.children[0].to_string_ast())
            }
            NodeKind::Projection { .. } => format!("![{}]", self.children[0].to_string_ast()),
            NodeKind::InlineList { .. } => {
                let parts: Vec<String> = self.children.iter().map(Node::to_string_ast).collect();
                format!("{{{}}}", parts.join(","))
            }
            NodeKind::InlineMap { .. } => {
                let parts: Vec<String> = self
                    .children
                    .chunks(2)
                    .map(|kv| {
                        let v = kv.get(1).map(Node::to_string_ast).unwrap_or_default();
                        format!("{}:{}", kv[0].to_string_ast(), v)
                    })
                    .collect();
                format!("{{{}}}", parts.join(","))
            }
            NodeKind::TypeReference { dims } => {
                format!(
                    "T({}{})",
                    self.children[0].to_string_ast(),
                    "[]".repeat(*dims)
                )
            }
            NodeKind::QualifiedIdentifier => {
                let parts: Vec<String> = self.children.iter().map(Node::to_string_ast).collect();
                parts.join(".")
            }
            NodeKind::Identifier(id) => id.clone(),
            NodeKind::Constructor {
                array_dims,
                has_initializer,
            } => {
                let mut sb = format!("new {}", self.children[0].to_string_ast());
                match array_dims {
                    Some(dims) => {
                        if *has_initializer {
                            sb.push_str("[] ");
                            sb.push_str(&self.children[1].to_string_ast());
                        } else {
                            for d in dims {
                                sb.push('[');
                                if let Some(d) = d {
                                    sb.push_str(&d.to_string_ast());
                                } else {
                                    sb.push_str("null");
                                }
                                sb.push(']');
                            }
                        }
                    }
                    None => sb.push_str(&join_args(&self.children[1..])),
                }
                sb
            }
            NodeKind::BeanReference(name) => {
                let mut sb = String::new();
                if !name.starts_with('&') {
                    sb.push('@');
                }
                if name.contains('.') {
                    sb.push('\'');
                    sb.push_str(name);
                    sb.push('\'');
                } else {
                    sb.push_str(name);
                }
                sb
            }
        }
    }
}

fn join_args(args: &[Node]) -> String {
    let parts: Vec<String> = args.iter().map(Node::to_string_ast).collect();
    format!("({})", parts.join(","))
}
