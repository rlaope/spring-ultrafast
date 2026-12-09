use crate::{Value, html::DIRECT_ATTRIBUTES, text};
use ultrafast_expression::ast::{Node, NodeKind};
use ultrafast_expression::{EvaluationContext, SpelExpression, parse};

pub(crate) type Syntax<T> = std::result::Result<T, String>;

pub(crate) fn split(s: &str, delimiter: char) -> Vec<&str> {
    let mut stack = Vec::new();
    let mut quote = false;
    let mut start = 0;
    let mut parts = Vec::new();
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\\' && quote {
            chars.next();
            continue;
        }
        if c == '\'' {
            if quote && chars.peek().is_some_and(|(_, c)| *c == '\'') {
                chars.next();
            } else {
                quote = !quote;
            }
        } else if !quote {
            if stack.is_empty() && c == delimiter {
                parts.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            match c {
                '(' => stack.push(')'),
                '[' => stack.push(']'),
                '{' => stack.push('}'),
                '}' | ')' | ']' if stack.last() == Some(&c) => {
                    stack.pop();
                }
                _ => {}
            }
        }
    }
    parts.push(&s[start..]);
    parts
}

fn balanced(s: &str, open: char, close: char) -> Syntax<usize> {
    let mut chars = s.char_indices().peekable();
    let mut depth = 0usize;
    let mut quote = false;
    while let Some((i, c)) = chars.next() {
        if quote && c == '\\' {
            chars.next();
            continue;
        }
        if c == '\'' {
            if quote && chars.peek().is_some_and(|(_, c)| *c == '\'') {
                chars.next();
            } else {
                quote = !quote;
            }
        } else if !quote {
            if c == open {
                depth += 1;
            }
            if c == close && depth > 0 {
                depth -= 1;
                if depth == 0 {
                    return Ok(i);
                }
            }
        }
    }
    Err(format!("unclosed expression: {s}"))
}
fn prefixed(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.get(1) == Some(&b'{') && matches!(bytes[0], b'$' | b'*' | b'#' | b'@' | b'~')
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'[' | b']'))
}
pub(crate) fn identifier(s: &str) -> bool {
    s.as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(crate) fn spel(s: &str) -> Syntax<SpelExpression> {
    let e = parse(s).map_err(|e| e.to_string())?;
    fn validate(n: &Node) -> Syntax<()> {
        match &n.kind {
            NodeKind::Assign
            | NodeKind::TypeReference { .. }
            | NodeKind::Constructor { .. }
            | NodeKind::BeanReference(_)
            | NodeKind::Function(_) => {
                return Err(format!("restricted SpEL construct {}", n.to_string_ast()));
            }
            NodeKind::Method { name, .. } if !crate::utility::supported_method(name) => {
                return Err(format!("SpEL method {name}"));
            }
            NodeKind::Property { name, .. }
                if matches!(name.as_str(), "class" | "getClass" | "classLoader") =>
            {
                return Err(format!("restricted SpEL property {name}"));
            }
            _ => {}
        }
        for child in &n.children {
            validate(child)?;
        }
        Ok(())
    }
    validate(e.ast())?;
    Ok(e)
}

#[derive(Debug)]
pub(crate) enum Expr {
    Literal(Value),
    NoOp,
    Variable(SpelExpression),
    Selection(SpelExpression),
    Message(String, Vec<Expr>),
    Link(String, Vec<(String, Option<Expr>)>),
    Fragment(FragmentExpr),
    Composite(SpelExpression, Vec<Expr>),
    Conditional(Box<Self>, Option<Box<Self>>, Box<Self>),
    Interpolate(Vec<Self>),
}
#[derive(Debug)]
pub(crate) struct FragmentExpr {
    pub template: Option<String>,
    pub selector: Option<String>,
    pub args: Vec<(Option<String>, Expr)>,
}
impl FragmentExpr {
    fn parse(s: &str) -> Syntax<Self> {
        let mut parts = s.splitn(2, "::");
        let file = parts.next().unwrap_or_default().trim();
        if !file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'/' | b'.'))
            || file.split('/').any(|part| part == "..")
        {
            return Err(format!("dynamic or invalid fragment template {file}"));
        }
        let mut args = Vec::new();
        let selector = if let Some(selector) = parts.next() {
            let (selector, body) = invocation(selector)?;
            if !selector
                .strip_prefix('#')
                .unwrap_or(selector)
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                || selector.is_empty()
            {
                return Err(format!("fragment selector {selector}"));
            }
            if let Some(body) = body
                && !body.trim().is_empty()
            {
                for arg in split(body, ',') {
                    if let Some((name, value)) = named(arg) {
                        args.push((Some(name.into()), Expr::parse(value)?));
                    } else {
                        args.push((None, Expr::parse(arg)?));
                    }
                }
            }
            Some(selector.into())
        } else {
            None
        };
        Ok(Self {
            template: (!file.is_empty()).then(|| file.into()),
            selector,
            args,
        })
    }
}
fn invocation(s: &str) -> Syntax<(&str, Option<&str>)> {
    let s = s.trim();
    let parts = split(s, '(');
    if parts.len() == 1 {
        return Ok((s, None));
    }
    let start = parts[0].len();
    let end = start + balanced(&s[start..], '(', ')')?;
    if !s[end + 1..].trim().is_empty() {
        return Err(format!("invalid parameter list {s}"));
    }
    Ok((s[..start].trim(), Some(&s[start + 1..end])))
}
pub(crate) fn named(s: &str) -> Option<(&str, &str)> {
    let parts = split(s, '=');
    let key = parts.first()?.trim();
    (parts.len() > 1 && identifier(key) && !parts[1].is_empty())
        .then(|| (key, s[parts[0].len() + 1..].trim()))
}
pub(crate) fn signature(s: &str) -> Syntax<(&str, Vec<&str>)> {
    let (name, body) = invocation(s)?;
    let params: Vec<_> = body
        .filter(|s| !s.trim().is_empty())
        .map(|s| split(s, ',').into_iter().map(str::trim).collect())
        .unwrap_or_default();
    if !identifier(name)
        || params.iter().any(|p| !identifier(p))
        || params
            .iter()
            .enumerate()
            .any(|(i, p)| params[..i].contains(p))
    {
        return Err(format!("invalid fragment signature {s}"));
    }
    Ok((name, params))
}
impl Expr {
    pub fn parse(s: &str) -> Syntax<Self> {
        let s = s.trim();
        if s.is_empty() {
            return Err("empty expression".into());
        }
        if s.len() > 4096 {
            return Err("template expression longer than 4096 bytes".into());
        }
        let questions = split(s, '?');
        if questions.len() > 1 && !questions[1].starts_with('.') {
            let (cond, rest) = (&s[..questions[0].len()], &s[questions[0].len() + 1..]);
            let mut colon = 0;
            let mut nested = 0usize;
            let mut found = None;
            for part in split(rest, ':') {
                colon += part.len();
                nested += split(part, '?').len() - 1;
                if colon == rest.len() {
                    break;
                }
                if nested == 0 {
                    found = Some(colon);
                    break;
                }
                nested -= 1;
                colon += 1;
            }
            let (yes, no) = found.map_or((rest, None), |i| (&rest[..i], Some(&rest[i + 1..])));
            return Ok(Self::Conditional(
                Box::new(Self::parse(cond)?),
                if yes.trim().is_empty() {
                    None
                } else {
                    Some(Box::new(Self::parse(yes)?))
                },
                Box::new(match no {
                    Some(v) => Self::parse(v)?,
                    None => Self::Literal(Value::Null),
                }),
            ));
        }
        if let Some(body) = s.strip_prefix('|').and_then(|s| s.strip_suffix('|')) {
            return Ok(Self::Interpolate(interpolate_parts(body)?));
        }
        if s == "_" {
            return Ok(Self::NoOp);
        }
        if prefixed(s) && balanced(&s[1..], '{', '}')? + 2 == s.len() {
            let body = &s[2..s.len() - 1];
            return match s.as_bytes()[0] {
                b'$' => Ok(Self::Variable(spel(body)?)),
                b'*' => Ok(Self::Selection(spel(body)?)),
                b'#' => {
                    let (key, args) = invocation(body)?;
                    if !token(key) {
                        return Err(format!("message key {key}"));
                    }
                    let args = args
                        .filter(|s| !s.trim().is_empty())
                        .map(|args| split(args, ',').into_iter().map(Self::parse).collect())
                        .transpose()?
                        .unwrap_or_default();
                    Ok(Self::Message(key.into(), args))
                }
                b'@' => {
                    let (base, args) = invocation(body)?;
                    if base.starts_with('\'') || prefixed(base) {
                        Self::parse(base)?;
                    }
                    let args = args
                        .filter(|s| !s.trim().is_empty())
                        .map(|args| {
                            split(args, ',')
                                .into_iter()
                                .map(|arg| {
                                    if let Some((key, value)) = named(arg) {
                                        Ok((key.into(), Some(Self::parse(value)?)))
                                    } else if identifier(arg.trim()) {
                                        Ok((arg.trim().into(), None))
                                    } else {
                                        Err(format!("link parameter {arg}"))
                                    }
                                })
                                .collect::<Syntax<Vec<_>>>()
                        })
                        .transpose()?
                        .unwrap_or_default();
                    Ok(Self::Link(base.into(), args))
                }
                b'~' => Ok(Self::Fragment(FragmentExpr::parse(body)?)),
                _ => Err("unknown expression".into()),
            };
        }
        if !matches!(s, "true" | "false" | "null") && token(s) && s.parse::<f64>().is_err() {
            return Ok(Self::Literal(Value::str(s)));
        }
        let (rewritten, holes) = holes(s)?;
        let expression = spel(&rewritten)?;
        if holes.is_empty() && matches!(&expression.ast().kind, NodeKind::Property { .. }) {
            return Err(format!("unknown expression {s}"));
        }
        Ok(Self::Composite(expression, holes))
    }
}

fn holes(s: &str) -> Syntax<(String, Vec<Expr>)> {
    let mut rewritten = String::new();
    let mut values = Vec::new();
    let mut pos = 0;
    let mut quoted = false;
    while pos < s.len() {
        let rest = &s[pos..];
        if !quoted && prefixed(rest) {
            let len = balanced(&rest[1..], '{', '}')? + 2;
            rewritten.push_str(&format!("#uf_arg_{}", values.len()));
            values.push(Expr::parse(&rest[..len])?);
            pos += len;
        } else {
            let ch = rest.chars().next().ok_or("end of expression")?;
            pos += ch.len_utf8();
            // Standard literals have backslash escapes; Spring SpEL uses doubled quotes.
            if quoted && rest.starts_with("\\'") {
                rewritten.push_str("''");
                pos += 1;
                continue;
            }
            if ch == '\'' {
                quoted = !quoted;
            }
            rewritten.push(ch);
        }
    }
    Ok((rewritten, values))
}
fn interpolate_parts(mut s: &str) -> Syntax<Vec<Expr>> {
    let mut out = Vec::new();
    while !s.is_empty() {
        let next = s
            .char_indices()
            .find(|(i, _)| prefixed(&s[*i..]))
            .map(|(i, _)| i)
            .unwrap_or(s.len());
        if next > 0 {
            out.push(Expr::Literal(Value::str(&s[..next])));
            s = &s[next..];
        }
        if s.is_empty() {
            break;
        }
        let len = balanced(&s[1..], '{', '}')? + 2;
        out.push(Expr::parse(&s[..len])?);
        s = &s[len..];
    }
    Ok(out)
}

pub(crate) fn preprocess(s: &str, mut eval: impl FnMut(&str) -> Syntax<String>) -> Syntax<String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once("__") {
        let expression = after.trim_start();
        if !prefixed(expression) {
            out.push_str(before);
            out.push_str("__");
            rest = after;
            continue;
        }
        let length = balanced(&expression[1..], '{', '}')? + 2;
        let suffix = expression[length..]
            .trim_start()
            .strip_prefix("__")
            .ok_or("unclosed expression preprocessing")?;
        out.push_str(before);
        out.push_str(&eval(&expression[..length])?);
        rest = suffix;
    }
    out.push_str(rest);
    Ok(out)
}

pub(crate) fn inline(
    mut s: &str,
    mut eval: impl FnMut(&str, bool) -> Syntax<String>,
) -> Syntax<String> {
    let mut out = String::new();
    while let Some((at, opener, close, escaped)) = s
        .find("[[")
        .map(|i| (i, "[[", "]]", true))
        .into_iter()
        .chain(s.find("[(").map(|i| (i, "[(", ")]", false)))
        .min_by_key(|tuple| tuple.0)
    {
        out.push_str(&s[..at]);
        let after = &s[at + opener.len()..];
        // Plain text containing an unmatched opener is emitted unchanged.
        let mut end = 0;
        let mut matched = false;
        for piece in split(after, close.chars().next().ok_or("invalid inliner")?) {
            end += piece.len();
            if after[end..].starts_with(close) {
                matched = true;
                break;
            }
            if end == after.len() {
                break;
            }
            end += 1;
        }
        if !matched {
            out.push_str(&s[at..]);
            return Ok(out);
        }
        out.push_str(&eval(&after[..end], escaped)?);
        s = &after[end + close.len()..];
    }
    out.push_str(s);
    Ok(out)
}

pub(crate) fn assignment_list(s: &str) -> Syntax<Vec<(&str, &str)>> {
    split(s, ',')
        .into_iter()
        .map(|arg| named(arg).ok_or_else(|| format!("assignment {arg}")))
        .collect()
}
pub(crate) fn attribute_list(s: &str) -> Syntax<Vec<(&str, &str)>> {
    split(s, ',')
        .into_iter()
        .map(|arg| {
            let pieces = split(arg, '=');
            let key = pieces[0].trim();
            let lower = key.to_ascii_lowercase();
            if pieces.len() < 2
                || key.is_empty()
                || !key.as_bytes()[0].is_ascii_alphabetic()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                || lower.starts_with("on")
                || lower.starts_with("data-th-")
                || lower == "srcdoc"
            {
                return Err(format!("th:attr assignment to {key}"));
            }
            Ok((key, arg[pieces[0].len() + 1..].trim()))
        })
        .collect()
}
pub(crate) fn each(s: &str) -> Syntax<(&str, Option<&str>, &str)> {
    let parts = split(s, ':');
    if parts.len() < 2 {
        return Err(format!("iteration {s}"));
    }
    let names = split(parts[0], ',');
    if names.len() > 2 || names.iter().any(|p| !identifier(p.trim())) {
        return Err(format!("iteration names {}", parts[0]));
    }
    Ok((
        names[0].trim(),
        names.get(1).map(|n| n.trim()),
        s[parts[0].len() + 1..].trim(),
    ))
}

fn validate_expr(s: &str) -> Syntax<()> {
    let s = preprocess(s, |e| {
        Expr::parse(e)?;
        Ok("ufPlaceholder".into())
    })?;
    Expr::parse(&s).map(|_| ())
}
pub(crate) fn validate_inline(s: &str) -> Syntax<()> {
    inline(s, |e, _| {
        validate_expr(&crate::html::decode(e))?;
        Ok(String::new())
    })
    .map(|_| ())
}
pub(crate) fn validate_directive(name: &str, value: &str) -> Syntax<()> {
    match name {
        "each" => validate_expr(each(value)?.2),
        "attr" => attribute_list(value)?
            .iter()
            .try_for_each(|(_, v)| validate_expr(v)),
        "with" => assignment_list(value)?
            .iter()
            .try_for_each(|(_, v)| validate_expr(v)),
        "fragment" => signature(value).map(|_| ()),
        "case" if value.trim() == "*" => Ok(()),
        "remove"
            if matches!(
                value.trim(),
                "all" | "body" | "tag" | "all-but-first" | "none"
            ) =>
        {
            Ok(())
        }
        "inline" if matches!(value.trim(), "none" | "text") => Ok(()),
        "field" | "errors" if !value.trim().starts_with("*{") => {
            Err(format!("th:{name} outside selection syntax"))
        }
        "errors" if matches!(value.trim(), "*{*}" | "*{global}") => Ok(()),
        "text" | "utext" | "if" | "unless" | "switch" | "case" | "object" | "classappend"
        | "replace" | "insert" | "field" | "errors" => validate_expr(value),
        _ if DIRECT_ATTRIBUTES.contains(&name) => validate_expr(value),
        _ => Err(format!("th:{name}")),
    }
}

pub(crate) fn evaluate(e: &SpelExpression, context: &EvaluationContext) -> Syntax<Value> {
    e.get_value_in(context).map_err(|e| e.to_string())
}

pub(crate) fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Char(v) => *v != '\0',
        v if v.is_number() => v.as_f64().is_some_and(|n| n != 0.0),
        Value::Str(_) => !matches!(
            text(v).to_ascii_lowercase().as_str(),
            "false" | "off" | "no"
        ),
        _ => true,
    }
}
