//! Profile expressions. Spring: `org.springframework.core.env.Profiles` / `ProfilesParser`.

use std::fmt;
use std::hash::{Hash, Hasher};

use super::EnvError;

#[derive(Debug, Clone)]
enum Expr {
    Name(String),
    Not(Box<Expr>),
    And(Vec<Expr>),
    Or(Vec<Expr>),
}

impl Expr {
    fn matches(&self, active: &dyn Fn(&str) -> bool) -> bool {
        match self {
            Expr::Name(n) => active(n),
            Expr::Not(e) => !e.matches(active),
            Expr::And(v) => v.iter().all(|e| e.matches(active)),
            Expr::Or(v) => v.iter().any(|e| e.matches(active)),
        }
    }
}

/// Spring: `org.springframework.core.env.Profiles`: a parsed set of profile expressions such as
/// `"dev"`, `"!prod"`, `"(us & prod) | eu"`. Matches when any expression matches.
#[derive(Debug, Clone)]
pub struct Profiles {
    expressions: Vec<String>,
    parsed: Vec<Expr>,
}

impl Profiles {
    /// Spring: `Profiles.of(String...)`. Errors use Spring's messages (`IllegalArgumentException`).
    pub fn of<S: AsRef<str>>(expressions: &[S]) -> Result<Profiles, EnvError> {
        if expressions.is_empty() {
            return Err(EnvError::illegal_argument(
                "Must specify at least one profile expression",
            ));
        }
        let mut exprs: Vec<String> = Vec::new();
        let mut parsed = Vec::new();
        for e in expressions {
            let e = e.as_ref();
            parsed.push(parse_expression(e)?);
            if !exprs.iter().any(|x| x == e) {
                exprs.push(e.to_string());
            }
        }
        Ok(Profiles {
            expressions: exprs,
            parsed,
        })
    }

    /// Spring: `Profiles#matches(Predicate<String>)`.
    pub fn matches(&self, active: &dyn Fn(&str) -> bool) -> bool {
        self.parsed.iter().any(|p| p.matches(active))
    }
}

impl PartialEq for Profiles {
    /// Set equality of the original expressions (Spring: `ParsedProfiles#equals`).
    fn eq(&self, other: &Self) -> bool {
        self.expressions.len() == other.expressions.len()
            && self
                .expressions
                .iter()
                .all(|e| other.expressions.contains(e))
    }
}

impl Eq for Profiles {}

impl Hash for Profiles {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let mut v: Vec<&String> = self.expressions.iter().collect();
        v.sort();
        v.hash(state);
    }
}

impl fmt::Display for Profiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.expressions.len() == 1 {
            return f.write_str(&self.expressions[0]);
        }
        let parts: Vec<String> = self.expressions.iter().map(|e| format!("({e})")).collect();
        f.write_str(&parts.join(" | "))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    And,
    Or,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    None,
    Negate,
    Paren,
}

fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if "()&|!".contains(c) {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            out.push(c.to_string());
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_expression(expression: &str) -> Result<Expr, EnvError> {
    if expression.trim().is_empty() {
        return Err(EnvError::illegal_argument(format!(
            "Invalid profile expression [{expression}]: must contain text"
        )));
    }
    let tokens = tokenize(expression);
    let mut it = tokens.iter();
    parse_tokens(expression, &mut it, Ctx::None)
}

fn malformed(expression: &str) -> EnvError {
    EnvError::illegal_argument(format!("Malformed profile expression [{expression}]"))
}

fn parse_tokens(
    expression: &str,
    tokens: &mut std::slice::Iter<'_, String>,
    ctx: Ctx,
) -> Result<Expr, EnvError> {
    let mut elements: Vec<Expr> = Vec::new();
    let mut op: Option<Op> = None;
    while let Some(tok) = tokens.next() {
        let token = tok.trim();
        if token.is_empty() {
            continue;
        }
        match token {
            "(" => {
                let contents = parse_tokens(expression, tokens, Ctx::Paren)?;
                if ctx == Ctx::Negate {
                    return Ok(contents);
                }
                elements.push(contents);
            }
            "&" => {
                if !(op.is_none() || op == Some(Op::And)) {
                    return Err(malformed(expression));
                }
                op = Some(Op::And);
            }
            "|" => {
                if !(op.is_none() || op == Some(Op::Or)) {
                    return Err(malformed(expression));
                }
                op = Some(Op::Or);
            }
            "!" => {
                let inner = parse_tokens(expression, tokens, Ctx::Negate)?;
                elements.push(Expr::Not(Box::new(inner)));
            }
            ")" => {
                let merged = merge(expression, std::mem::take(&mut elements), op)?;
                if ctx == Ctx::Paren {
                    return Ok(merged);
                }
                elements.push(merged);
                op = None;
            }
            name => {
                let value = Expr::Name(name.to_string());
                if ctx == Ctx::Negate {
                    return Ok(value);
                }
                elements.push(value);
            }
        }
    }
    merge(expression, elements, op)
}

fn merge(expression: &str, mut elements: Vec<Expr>, op: Option<Op>) -> Result<Expr, EnvError> {
    if elements.is_empty() {
        return Err(malformed(expression));
    }
    if elements.len() == 1 {
        return Ok(elements.remove(0));
    }
    Ok(if op == Some(Op::And) {
        Expr::And(elements)
    } else {
        Expr::Or(elements)
    })
}
