//! Parsers and expression objects.
//!
//! Spring: `SpelExpressionParser`, `SpelExpression`, `TemplateAwareExpressionParser`,
//! `ParserContext`/`TemplateParserContext`, `LiteralExpression`, `CompositeStringExpression`.

use std::sync::Arc;

use crate::ast::{Node, NodeKind};
use crate::context::{EvaluationContext, ParserConfiguration};
use crate::error::{ExceptionKind, ExpressionException, Insert, SpelMessage, SpelResult, eval_err};
use crate::eval::{self, State};
use crate::parser::Parser;
use crate::value::{JavaType, Value};

/// Spring: `org.springframework.expression.ParserContext` / `TemplateParserContext`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParserContext {
    prefix: String,
    suffix: String,
    template: bool,
}

impl ParserContext {
    /// Spring: `ParserContext.TEMPLATE_EXPRESSION` / `new TemplateParserContext()` (`#{` `}`).
    pub fn template_expression() -> Self {
        Self::template("#{", "}")
    }

    /// Spring: `new TemplateParserContext(prefix, suffix)`.
    pub fn template(prefix: &str, suffix: &str) -> Self {
        ParserContext {
            prefix: prefix.to_string(),
            suffix: suffix.to_string(),
            template: true,
        }
    }

    /// Spring: `getExpressionPrefix`.
    pub fn expression_prefix(&self) -> &str {
        &self.prefix
    }

    /// Spring: `getExpressionSuffix`.
    pub fn expression_suffix(&self) -> &str {
        &self.suffix
    }

    /// Spring: `isTemplate`.
    pub fn is_template(&self) -> bool {
        self.template
    }
}

/// Spring: `org.springframework.expression.spel.standard.SpelExpressionParser`.
#[derive(Debug, Clone, Default)]
pub struct SpelExpressionParser {
    config: ParserConfiguration,
}

impl SpelExpressionParser {
    /// Spring: `new SpelExpressionParser()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Spring: `new SpelExpressionParser(SpelParserConfiguration)`.
    pub fn with_config(config: ParserConfiguration) -> Self {
        SpelExpressionParser { config }
    }

    /// Spring: `parseExpression(String)`.
    pub fn parse_expression(&self, expression: &str) -> SpelResult<Expression> {
        if expression.trim().is_empty() {
            return Err(blank());
        }
        self.do_parse(expression).map(Expression::Spel)
    }

    /// Spring: `parseExpression(String, ParserContext)`; templates mix literal text and
    /// `#{...}` (or the context's delimiters).
    pub fn parse_template(
        &self,
        expression: &str,
        context: &ParserContext,
    ) -> SpelResult<Expression> {
        if !context.is_template() {
            return self.parse_expression(expression);
        }
        if expression.is_empty() {
            return Ok(Expression::Literal(LiteralExpression::new("")));
        }
        let mut parts = self.parse_template_parts(expression, context)?;
        if parts.len() == 1 {
            return Ok(parts.remove(0));
        }
        Ok(Expression::Composite(CompositeStringExpression {
            expression: expression.to_string(),
            parts,
        }))
    }

    /// Spring: `parseRaw(String)`.
    pub fn parse_raw(&self, expression: &str) -> SpelResult<SpelExpression> {
        if expression.trim().is_empty() {
            return Err(blank());
        }
        self.do_parse(expression)
    }

    fn do_parse(&self, expression: &str) -> SpelResult<SpelExpression> {
        let max = self.config.maximum_expression_length;
        if expression.encode_utf16().count() > max {
            return Err(eval_err(
                0,
                SpelMessage::MAX_EXPRESSION_LENGTH_EXCEEDED,
                vec![Insert::from(max)],
            ));
        }
        let ast = Parser::parse(expression)?;
        let folded = fold_constant(&ast, &self.config);
        Ok(SpelExpression {
            expression: Arc::from(expression),
            ast: Arc::new(ast),
            folded,
            config: self.config.clone(),
        })
    }

    fn parse_template_parts(&self, s: &str, ctx: &ParserContext) -> SpelResult<Vec<Expression>> {
        let chars: Vec<char> = s.chars().collect();
        let prefix: Vec<char> = ctx.prefix.chars().collect();
        let suffix: Vec<char> = ctx.suffix.chars().collect();
        let text = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        let perr = |pos: usize, msg: String| {
            ExpressionException::plain(ExceptionKind::Parse, Some(s.to_string()), pos as i32, msg)
        };
        let mut out = Vec::new();
        let mut start = 0;
        while start < chars.len() {
            match find(&chars, &prefix, start) {
                Some(p) => {
                    if p > start {
                        out.push(Expression::Literal(LiteralExpression::new(&text(start, p))));
                    }
                    let after = p + prefix.len();
                    let end =
                        skip_to_suffix(&chars, &suffix, after).map_err(|(pos, m)| perr(pos, m))?;
                    let Some(end) = end else {
                        return Err(perr(
                            p,
                            format!(
                                "No ending suffix '{}' for expression starting at character {p}: {}",
                                ctx.suffix,
                                text(p, chars.len())
                            ),
                        ));
                    };
                    let expr = text(after, end);
                    if end == after || expr.trim().is_empty() {
                        return Err(perr(
                            p,
                            format!(
                                "No expression defined within delimiter '{}{}' at character {p}",
                                ctx.prefix, ctx.suffix
                            ),
                        ));
                    }
                    out.push(Expression::Spel(self.do_parse(expr.trim())?));
                    start = end + suffix.len();
                }
                None => {
                    out.push(Expression::Literal(LiteralExpression::new(&text(
                        start,
                        chars.len(),
                    ))));
                    start = chars.len();
                }
            }
        }
        Ok(out)
    }
}

fn blank() -> ExpressionException {
    ExpressionException::plain(
        ExceptionKind::IllegalArgument,
        None,
        0,
        "'expressionString' must not be null or blank",
    )
}

fn find(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == *needle)
}

fn is_suffix_here(chars: &[char], pos: usize, suffix: &[char]) -> bool {
    chars.len() >= pos + suffix.len() && chars[pos..pos + suffix.len()] == *suffix
}

/// Spring `TemplateAwareExpressionParser#skipToCorrectEndSuffix`.
fn skip_to_suffix(
    chars: &[char],
    suffix: &[char],
    after: usize,
) -> Result<Option<usize>, (usize, String)> {
    if find(chars, suffix, after).is_none() {
        return Ok(None);
    }
    let close_for = |c: char| match c {
        '{' => '}',
        '[' => ']',
        _ => ')',
    };
    let open_for = |c: char| match c {
        '}' => '{',
        ']' => '[',
        _ => '(',
    };
    let mut stack: Vec<(char, usize)> = Vec::new();
    let mut pos = after;
    while pos < chars.len() {
        if is_suffix_here(chars, pos, suffix) && stack.is_empty() {
            break;
        }
        let ch = chars[pos];
        match ch {
            '{' | '[' | '(' => stack.push((ch, pos)),
            '}' | ']' | ')' => {
                let Some((open, at)) = stack.pop() else {
                    return Err((
                        pos,
                        format!(
                            "Found closing '{ch}' at position {pos} without an opening '{}'",
                            open_for(ch)
                        ),
                    ));
                };
                if close_for(open) != ch {
                    return Err((
                        pos,
                        format!(
                            "Found closing '{ch}' at position {pos} but most recent opening is '{open}' at position {at}"
                        ),
                    ));
                }
            }
            '\'' | '"' => match chars[pos + 1..].iter().position(|c| *c == ch) {
                Some(off) => pos += off + 1,
                None => {
                    return Err((
                        pos,
                        format!("Found non terminating string literal starting at position {pos}"),
                    ));
                }
            },
            _ => {}
        }
        pos += 1;
    }
    if let Some((open, at)) = stack.pop() {
        return Err((
            at,
            format!(
                "Missing closing '{}' for '{open}' at position {at}",
                close_for(open)
            ),
        ));
    }
    if !is_suffix_here(chars, pos, suffix) {
        return Ok(None);
    }
    Ok(Some(pos))
}

/// Constant folding: a literal-only expression (no variables, properties, methods, types)
/// is evaluated once at parse time. Failures (division by zero, ...) are left to runtime.
fn fold_constant(ast: &Node, config: &ParserConfiguration) -> Option<Value> {
    if !is_constant_tree(ast) || ast.is_literal() {
        return None;
    }
    let ctx = EvaluationContext::simple_read_only();
    let mut st = State::new(&ctx, Value::Null, config).folding();
    let v = eval::eval(ast, &mut st).ok()?;
    // Mutable results (lists, maps) must be fresh per evaluation.
    match v {
        Value::List(_) | Value::Map(_) | Value::Array(_) | Value::Object(_) => None,
        other => Some(other),
    }
}

fn is_constant_tree(n: &Node) -> bool {
    let own = matches!(
        n.kind,
        NodeKind::IntLiteral(_)
            | NodeKind::LongLiteral(_)
            | NodeKind::FloatLiteral(_)
            | NodeKind::RealLiteral(_)
            | NodeKind::StringLiteral(_)
            | NodeKind::BooleanLiteral(_)
            | NodeKind::NullLiteral
            | NodeKind::Not
            | NodeKind::Ternary
            | NodeKind::Elvis
    ) || matches!(
        n.kind,
        NodeKind::Op(op) if !matches!(
            op,
            crate::ast::Operator::Inc { .. }
                | crate::ast::Operator::Dec { .. }
                | crate::ast::Operator::Instanceof
                | crate::ast::Operator::Matches
                | crate::ast::Operator::Between
        )
    );
    own && n.children.iter().all(is_constant_tree)
}

/// Spring: `org.springframework.expression.spel.standard.SpelExpression`.
#[derive(Clone)]
pub struct SpelExpression {
    expression: Arc<str>,
    ast: Arc<Node>,
    folded: Option<Value>,
    config: ParserConfiguration,
}

impl std::fmt::Debug for SpelExpression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SpelExpression({})", self.expression)
    }
}

impl SpelExpression {
    /// Spring: `getExpressionString`.
    pub fn expression_string(&self) -> &str {
        &self.expression
    }

    /// Spring: `getAST`.
    pub fn ast(&self) -> &Node {
        &self.ast
    }

    /// Spring: `toStringAST`.
    pub fn to_string_ast(&self) -> String {
        self.ast.to_string_ast()
    }

    /// True when the expression was folded to a constant at parse time.
    pub fn is_constant_folded(&self) -> bool {
        self.folded.is_some()
    }

    fn located(&self, mut e: ExpressionException) -> ExpressionException {
        if e.message_code().is_some() || e.is_parse_exception() {
            e.set_expression_string(&self.expression);
        }
        e
    }

    fn run(&self, ctx: &EvaluationContext, root: Option<Value>) -> SpelResult<Value> {
        if let Some(v) = &self.folded {
            return Ok(v.clone());
        }
        let root = root.unwrap_or_else(|| ctx.root_object());
        let mut st = State::new(ctx, root, &self.config);
        eval::eval(&self.ast, &mut st).map_err(|e| self.located(e))
    }

    /// Spring: `getValue()` (fresh `StandardEvaluationContext`).
    pub fn get_value(&self) -> SpelResult<Value> {
        self.run(&EvaluationContext::standard(), None)
    }

    /// Spring: `getValue(rootObject)`.
    pub fn get_value_with_root(&self, root: impl Into<Value>) -> SpelResult<Value> {
        self.run(&EvaluationContext::standard(), Some(root.into()))
    }

    /// Spring: `getValue(EvaluationContext)`.
    pub fn get_value_in(&self, ctx: &EvaluationContext) -> SpelResult<Value> {
        self.run(ctx, None)
    }

    /// Spring: `getValue(EvaluationContext, rootObject)`.
    pub fn get_value_in_with_root(
        &self,
        ctx: &EvaluationContext,
        root: impl Into<Value>,
    ) -> SpelResult<Value> {
        self.run(ctx, Some(root.into()))
    }

    /// Spring: `getValue(EvaluationContext, Class)` — converts the result.
    pub fn get_value_as(&self, ctx: &EvaluationContext, target: &JavaType) -> SpelResult<Value> {
        let v = self.run(ctx, None)?;
        eval::convert_result(ctx, v, Some(target)).map_err(|e| self.located(e))
    }

    /// Spring: `getValueType(EvaluationContext)`.
    pub fn get_value_type(&self, ctx: &EvaluationContext) -> SpelResult<Option<JavaType>> {
        Ok(self.run(ctx, None)?.java_class())
    }

    /// Spring: `setValue(EvaluationContext, value)`.
    pub fn set_value(&self, ctx: &EvaluationContext, value: impl Into<Value>) -> SpelResult<()> {
        let mut st = State::new(ctx, ctx.root_object(), &self.config);
        eval::set_value(&self.ast, &mut st, value.into())
            .map(|_| ())
            .map_err(|e| self.located(e))
    }

    /// Spring: `setValue(rootObject, value)`.
    pub fn set_value_on(&self, root: impl Into<Value>, value: impl Into<Value>) -> SpelResult<()> {
        let ctx = EvaluationContext::with_root(root);
        self.set_value(&ctx, value)
    }

    /// Spring: `isWritable(EvaluationContext)`.
    pub fn is_writable(&self, ctx: &EvaluationContext) -> SpelResult<bool> {
        let mut st = State::new(ctx, ctx.root_object(), &self.config);
        eval::is_writable(&self.ast, &mut st).map_err(|e| self.located(e))
    }
}

/// Spring: `org.springframework.expression.common.LiteralExpression`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralExpression {
    literal: String,
}

impl LiteralExpression {
    /// Spring: `new LiteralExpression(literalValue)`.
    pub fn new(literal: &str) -> Self {
        LiteralExpression {
            literal: literal.to_string(),
        }
    }

    /// Spring: `getExpressionString`.
    pub fn expression_string(&self) -> &str {
        &self.literal
    }

    /// Spring: `getValue()` — always the literal text.
    pub fn get_value(&self) -> Value {
        Value::str(&self.literal)
    }

    /// Spring: `setValue(..)` — always an `EvaluationException`.
    pub fn set_value(&self) -> SpelResult<()> {
        Err(ExpressionException::plain(
            ExceptionKind::Evaluation,
            Some(self.literal.clone()),
            -1,
            "Cannot call setValue() on a LiteralExpression",
        ))
    }
}

/// Spring: `org.springframework.expression.common.CompositeStringExpression`.
#[derive(Debug, Clone)]
pub struct CompositeStringExpression {
    expression: String,
    parts: Vec<Expression>,
}

impl CompositeStringExpression {
    /// Spring: `getExpressions`.
    pub fn expressions(&self) -> &[Expression] {
        &self.parts
    }
}

/// Any parsed expression (Spring: `org.springframework.expression.Expression`).
#[derive(Debug, Clone)]
pub enum Expression {
    /// A SpEL expression.
    Spel(SpelExpression),
    /// Literal template text.
    Literal(LiteralExpression),
    /// Literal text and expressions concatenated as strings.
    Composite(CompositeStringExpression),
}

impl Expression {
    /// Spring: `getExpressionString`.
    pub fn expression_string(&self) -> &str {
        match self {
            Expression::Spel(e) => e.expression_string(),
            Expression::Literal(l) => l.expression_string(),
            Expression::Composite(c) => &c.expression,
        }
    }

    /// The SpEL expression, if this is one.
    pub fn as_spel(&self) -> Option<&SpelExpression> {
        match self {
            Expression::Spel(e) => Some(e),
            _ => None,
        }
    }

    /// Spring: `getValue()`.
    pub fn get_value(&self) -> SpelResult<Value> {
        self.get_value_in(&EvaluationContext::standard())
    }

    /// Spring: `getValue(rootObject)`.
    pub fn get_value_with_root(&self, root: impl Into<Value>) -> SpelResult<Value> {
        self.get_value_in(&EvaluationContext::with_root(root))
    }

    /// Spring: `getValue(EvaluationContext)`.
    pub fn get_value_in(&self, ctx: &EvaluationContext) -> SpelResult<Value> {
        match self {
            Expression::Spel(e) => e.get_value_in(ctx),
            Expression::Literal(l) => Ok(l.get_value()),
            Expression::Composite(c) => {
                let mut out = String::new();
                for p in &c.parts {
                    let v = p.get_value_in(ctx)?;
                    let v = ctx.convert_value(&v, &crate::convert::types::string())?;
                    if !v.is_null() {
                        out.push_str(&v.to_java_string());
                    }
                }
                Ok(Value::str(out))
            }
        }
    }

    /// Spring: `getValue(EvaluationContext, rootObject)`.
    pub fn get_value_in_with_root(
        &self,
        ctx: &EvaluationContext,
        root: impl Into<Value>,
    ) -> SpelResult<Value> {
        match self {
            Expression::Spel(e) => e.get_value_in_with_root(ctx, root),
            other => other.get_value_in(ctx),
        }
    }

    /// Spring: `getValue(EvaluationContext, Class)`.
    pub fn get_value_as(&self, ctx: &EvaluationContext, target: &JavaType) -> SpelResult<Value> {
        let v = self.get_value_in(ctx)?;
        eval::convert_result(ctx, v, Some(target))
    }

    /// Spring: `getValueType()` (templates are always `String`).
    pub fn get_value_type(&self, ctx: &EvaluationContext) -> SpelResult<Option<JavaType>> {
        match self {
            Expression::Spel(e) => e.get_value_type(ctx),
            _ => Ok(Some(crate::convert::types::string())),
        }
    }

    /// Spring: `setValue(EvaluationContext, value)`.
    pub fn set_value(&self, ctx: &EvaluationContext, value: impl Into<Value>) -> SpelResult<()> {
        match self {
            Expression::Spel(e) => e.set_value(ctx, value),
            Expression::Literal(l) => l.set_value(),
            Expression::Composite(c) => Err(ExpressionException::plain(
                ExceptionKind::Evaluation,
                Some(c.expression.clone()),
                -1,
                "Cannot call setValue on a composite expression",
            )),
        }
    }

    /// Spring: `isWritable(EvaluationContext)`.
    pub fn is_writable(&self, ctx: &EvaluationContext) -> SpelResult<bool> {
        match self {
            Expression::Spel(e) => e.is_writable(ctx),
            _ => Ok(false),
        }
    }
}
