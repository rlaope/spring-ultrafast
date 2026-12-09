use crate::{
    Binding, Engine, Error, Model, Result, SpelObject, Value, escape,
    expr::{self, Expr, FragmentExpr, Syntax},
    html::{self, Attr, Node, Tag, Template},
    text,
    utility::{self, Utility},
};
use std::{any::Any, cell::Cell, collections::BTreeMap, rc::Rc, sync::Arc};
use ultrafast_expression::{EvaluationContext, MapAccessor};

#[derive(Clone)]
struct Fragment {
    template: Arc<Template>,
    selector: Option<String>,
    parameters: BTreeMap<String, Value>,
    fragments: BTreeMap<String, Option<Self>>,
}
#[derive(Clone)]
struct Scope<'a> {
    model: &'a Model,
    vars: BTreeMap<String, Value>,
    fragments: BTreeMap<String, Option<Fragment>>,
    selection: Option<(Value, Option<String>)>,
    switch: Option<(Value, Rc<Cell<bool>>)>,
    selected_option: Option<Value>,
    inline: bool,
}
impl Scope<'_> {
    fn binding(&self) -> Binding {
        self.selection
            .as_ref()
            .and_then(|(_, name)| name.as_ref())
            .and_then(|name| self.model.bindings.get(name))
            .cloned()
            .unwrap_or_default()
    }
    fn evaluation(&self, selected: bool) -> EvaluationContext {
        let e = EvaluationContext::simple_read_only();
        let root = if selected {
            self.selection.as_ref().map(|(v, _)| v.clone())
        } else {
            None
        };
        e.set_root_object(root.unwrap_or_else(|| Value::object(Arc::new(Root(self.vars.clone())))));
        e.add_property_accessor(Arc::new(MapAccessor));
        for (name, value) in [
            ("dates", Utility::Dates),
            ("temporals", Utility::Temporals),
            ("strings", Utility::Strings),
            ("numbers", Utility::Numbers),
            ("lists", Utility::Lists),
            (
                "fields",
                Utility::Fields(
                    self.binding(),
                    Arc::clone(&self.model.messages),
                    self.model.locale.clone(),
                ),
            ),
            (
                "messages",
                Utility::Messages(Arc::clone(&self.model.messages), self.model.locale.clone()),
            ),
        ] {
            e.set_variable(name, Value::object(Arc::new(value)));
        }
        e
    }
}
struct Root(BTreeMap<String, Value>);
impl SpelObject for Root {
    fn type_name(&self) -> &str {
        "org.thymeleaf.context.Context"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn read_property(&self, name: &str) -> Option<Value> {
        Some(self.0.get(name).cloned().unwrap_or(Value::Null))
    }
}

enum Output {
    Value(Value),
    Fragment(Option<Fragment>),
    NoOp,
}
impl Output {
    fn value(self) -> Syntax<Value> {
        if let Self::Value(v) = self {
            Ok(v)
        } else {
            Err("expected a value, not a fragment or no-operation token".into())
        }
    }
}
struct Renderer<'a> {
    engine: &'a Engine,
}
pub(crate) fn render(engine: &Engine, template: &Arc<Template>, model: &Model) -> Result<String> {
    let scope = Scope {
        model,
        vars: model.vars.clone(),
        fragments: BTreeMap::new(),
        selection: None,
        switch: None,
        selected_option: None,
        inline: true,
    };
    let mut html = String::new();
    Renderer { engine }.nodes(template, &template.nodes, &scope, &mut html, 0)?;
    Ok(html)
}
fn at(template: &Template, line: usize, what: impl Into<String>) -> Error {
    Error::Render {
        source: template.source.clone(),
        line,
        what: what.into(),
    }
}
impl Renderer<'_> {
    fn eval(&self, t: &Arc<Template>, scope: &Scope<'_>, raw: &str) -> Syntax<Output> {
        let expanded = self.expand(t, scope, raw)?;
        self.expression(t, scope, &Expr::parse(&expanded)?)
    }
    fn expand(&self, t: &Arc<Template>, scope: &Scope<'_>, raw: &str) -> Syntax<String> {
        expr::preprocess(raw, |s| {
            self.expression(t, scope, &Expr::parse(s)?)?
                .value()
                .map(|v| text(&v))
        })
    }
    fn expression(&self, t: &Arc<Template>, scope: &Scope<'_>, expr: &Expr) -> Syntax<Output> {
        let value = match expr {
            Expr::Literal(v) => v.clone(),
            Expr::NoOp => return Ok(Output::NoOp),
            Expr::Variable(e) => {
                if let Some(f) = scope.fragments.get(e.expression_string().trim()) {
                    return Ok(Output::Fragment(f.clone()));
                }
                expr::evaluate(e, &scope.evaluation(false))?
            }
            Expr::Selection(e) => expr::evaluate(e, &scope.evaluation(true))?,
            Expr::Message(code, args) => {
                let args = args
                    .iter()
                    .map(|a| self.expression(t, scope, a)?.value().map(|v| text(&v)))
                    .collect::<Syntax<Vec<_>>>()?;
                Value::str(
                    utility::message(&*scope.model.messages, &scope.model.locale, code, &args)
                        .unwrap_or_else(|| utility::absent_message(&scope.model.locale, code)),
                )
            }
            Expr::Link(base, args) => {
                let base = if base.starts_with('\'')
                    || ["${", "*{", "|"].iter().any(|p| base.starts_with(p))
                {
                    text(&self.expression(t, scope, &Expr::parse(base)?)?.value()?)
                } else {
                    base.clone()
                };
                let args = args
                    .iter()
                    .map(|(key, expression)| {
                        Ok((
                            key.as_str(),
                            expression
                                .as_ref()
                                .map(|a| self.expression(t, scope, a)?.value())
                                .transpose()?,
                        ))
                    })
                    .collect::<Syntax<Vec<_>>>()?;
                let context_relative = base.starts_with('/') && !base.starts_with("//");
                let link = build_link(base, args, "")?;
                Value::str(if context_relative {
                    let mut link = self.engine.resources.rewrite_url(link);
                    if let Some(id) = &scope.model.url_session {
                        let split = link.find(['?', '#']).unwrap_or(link.len());
                        link.insert_str(split, &format!(";jsessionid={id}"));
                    }
                    format!("{}{link}", scope.model.context_path.trim_end_matches('/'))
                } else {
                    link
                })
            }
            Expr::Fragment(f) => return self.fragment(t, scope, f).map(Output::Fragment),
            Expr::Composite(e, args) => {
                let context = scope.evaluation(false);
                for (i, arg) in args.iter().enumerate() {
                    context.set_variable(
                        &format!("uf_arg_{i}"),
                        self.expression(t, scope, arg)?.value()?,
                    );
                }
                expr::evaluate(e, &context)?
            }
            Expr::Conditional(condition, yes, no) => {
                let v = self.expression(t, scope, condition)?.value()?;
                if let Some(yes) = yes {
                    return self.expression(t, scope, if expr::truth(&v) { yes } else { no });
                }
                if v.is_null() {
                    return self.expression(t, scope, no);
                }
                v
            }
            Expr::Interpolate(parts) => {
                let items = parts
                    .iter()
                    .map(|p| self.expression(t, scope, p)?.value().map(|v| text(&v)))
                    .collect::<Syntax<Vec<_>>>()?;
                Value::str(items.concat())
            }
        };
        Ok(Output::Value(value))
    }

    fn fragment(
        &self,
        current: &Arc<Template>,
        scope: &Scope<'_>,
        f: &FragmentExpr,
    ) -> Syntax<Option<Fragment>> {
        if f.template.is_none() && f.selector.is_none() {
            return Ok(None);
        }
        let template = match &f.template {
            Some(n) => self.engine.load(n).map_err(|e| e.to_string())?,
            None => Arc::clone(current),
        };
        let signature = if let Some(selector) = &f.selector {
            let tag = find(&template.nodes, selector)
                .ok_or_else(|| format!("fragment {selector} not found in {}", template.source))?;
            tag.directive("fragment")
                .map(expr::signature)
                .transpose()?
                .map(|(_, keys)| keys)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut parameters = BTreeMap::new();
        let mut fragments = BTreeMap::new();
        for (i, (key, arg)) in f.args.iter().enumerate() {
            let key = key
                .as_deref()
                .or_else(|| signature.get(i).copied())
                .ok_or("fragment argument has no matching parameter")?;
            if parameters.contains_key(key) || fragments.contains_key(key) {
                return Err(format!("duplicate fragment argument {key}"));
            }
            match self.expression(current, scope, arg)? {
                Output::Value(v) => {
                    parameters.insert(key.into(), v);
                }
                Output::Fragment(f) => {
                    fragments.insert(key.into(), f);
                }
                Output::NoOp => return Err("no-operation fragment argument".into()),
            }
        }
        if signature
            .iter()
            .any(|key| !parameters.contains_key(*key) && !fragments.contains_key(*key))
        {
            return Err("missing required fragment argument".into());
        }
        Ok(Some(Fragment {
            template,
            selector: f.selector.clone(),
            parameters,
            fragments,
        }))
    }
    fn included(
        &self,
        f: &Fragment,
        outer: &Scope<'_>,
        out: &mut String,
        depth: usize,
    ) -> Result<()> {
        if depth > 64 {
            return Err(at(
                &f.template,
                1,
                "fragment recursion exceeds 64 inclusions",
            ));
        }
        let mut scope = outer.clone();
        for (key, value) in &f.parameters {
            scope.fragments.remove(key);
            scope.vars.insert(key.clone(), value.clone());
        }
        for (key, value) in &f.fragments {
            scope.vars.remove(key);
            scope.fragments.insert(key.clone(), value.clone());
        }
        if let Some(selector) = &f.selector {
            let tag = find(&f.template.nodes, selector)
                .ok_or_else(|| at(&f.template, 1, format!("fragment {selector} not found")))?;
            self.tag(&f.template, tag, &scope, out, depth, "")
        } else {
            self.nodes(&f.template, &f.template.nodes, &scope, out, depth)
        }
    }
    fn nodes(
        &self,
        t: &Arc<Template>,
        nodes: &[Node],
        scope: &Scope<'_>,
        out: &mut String,
        depth: usize,
    ) -> Result<()> {
        let mut preceding = "";
        for node in nodes {
            match node {
                Node::Tag(tag) => self.tag(t, tag, scope, out, depth, preceding)?,
                Node::Raw(raw) => out.push_str(raw),
                Node::Text { value, line }
                    if scope.inline && (value.contains("[[") || value.contains("[(")) =>
                {
                    let body = expr::inline(value, |s, escaped| {
                        let value = text(&self.eval(t, scope, &html::decode(s))?.value()?);
                        Ok(if escaped { escape(&value) } else { value })
                    })
                    .map_err(|e| at(t, *line, e))?;
                    out.push_str(&body);
                }
                Node::Text { value, .. } => out.push_str(value),
            }
            preceding = match node {
                Node::Text { value, .. } if value.chars().all(char::is_whitespace) => value,
                _ => "",
            };
        }
        Ok(())
    }
    fn tag(
        &self,
        t: &Arc<Template>,
        tag: &Tag,
        scope: &Scope<'_>,
        out: &mut String,
        depth: usize,
        preceding: &str,
    ) -> Result<()> {
        let loc = |what: String| at(t, tag.line, what);
        let mut inserted = None;
        for name in ["replace", "insert"] {
            if let Some(raw) = tag.directive(name) {
                match self.eval(t, scope, raw).map_err(loc)? {
                    Output::Fragment(f) if name == "replace" => {
                        return if let Some(f) = f {
                            self.included(&f, scope, out, depth + 1)
                        } else {
                            Ok(())
                        };
                    }
                    Output::Fragment(f) => inserted = Some(f),
                    Output::NoOp => {}
                    Output::Value(_) => return Err(loc(format!("th:{name} requires a fragment"))),
                }
            }
        }
        if let Some(each) = tag.directive("each") {
            let (name, status, raw) = expr::each(each).map_err(loc)?;
            let value = self
                .eval(t, scope, raw)
                .and_then(Output::value)
                .map_err(loc)?;
            let status_name = status
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{name}Stat"));
            let values = match &value {
                Value::Null => Vec::new(),
                Value::Map(map) => map
                    .entries()
                    .into_iter()
                    .map(|(key, value)| object([("key", key), ("value", value)]))
                    .collect(),
                _ => utility::items(&value).unwrap_or_else(|| vec![value]),
            };
            let size = values.len();
            let mut loop_scope = scope.clone();
            for (index, value) in values.into_iter().enumerate() {
                let status = object([
                    ("current", value.clone()),
                    ("index", Value::Long(index as i64)),
                    ("count", Value::Long((index + 1) as i64)),
                    ("size", Value::Long(size as i64)),
                    ("first", Value::Bool(index == 0)),
                    ("last", Value::Bool(index + 1 == size)),
                    ("even", Value::Bool(index % 2 != 0)),
                    ("odd", Value::Bool(index % 2 == 0)),
                ]);
                loop_scope.fragments.remove(name);
                loop_scope.fragments.remove(&status_name);
                loop_scope.vars.insert(name.into(), value);
                loop_scope.vars.insert(status_name.clone(), status);
                if index != 0
                    && matches!(
                        tag.name.to_ascii_lowercase().as_str(),
                        "address"
                            | "article"
                            | "aside"
                            | "audio"
                            | "blockquote"
                            | "canvas"
                            | "dd"
                            | "div"
                            | "dl"
                            | "dt"
                            | "fieldset"
                            | "figcaption"
                            | "figure"
                            | "footer"
                            | "form"
                            | "h1"
                            | "h2"
                            | "h3"
                            | "h4"
                            | "h5"
                            | "h6"
                            | "header"
                            | "hgroup"
                            | "hr"
                            | "li"
                            | "main"
                            | "nav"
                            | "noscript"
                            | "ol"
                            | "option"
                            | "output"
                            | "p"
                            | "pre"
                            | "section"
                            | "table"
                            | "tbody"
                            | "td"
                            | "tfoot"
                            | "th"
                            | "tr"
                            | "ul"
                            | "video"
                    )
                {
                    out.push_str(preceding);
                }
                self.element(t, tag, &loop_scope, inserted.as_ref(), out, depth)?;
            }
            Ok(())
        } else {
            self.element(t, tag, scope, inserted.as_ref(), out, depth)
        }
    }

    fn element(
        &self,
        t: &Arc<Template>,
        tag: &Tag,
        outer: &Scope<'_>,
        inserted: Option<&Option<Fragment>>,
        out: &mut String,
        depth: usize,
    ) -> Result<()> {
        let mut scope = outer.clone();
        let loc = |what: String| at(t, tag.line, what);
        let evaluate =
            |scope: &Scope<'_>, s| self.eval(t, scope, s).and_then(Output::value).map_err(loc);
        if let Some(raw) = tag.directive("switch") {
            scope.switch = Some((evaluate(&scope, raw)?, Rc::new(Cell::new(false))));
        }
        if let Some(raw) = tag.directive("case") {
            let (switch, seen) = scope
                .switch
                .as_ref()
                .ok_or_else(|| loc("th:case has no enclosing th:switch".into()))?;
            if seen.get() || (raw.trim() != "*" && !equals(switch, &evaluate(&scope, raw)?)) {
                return Ok(());
            }
            seen.set(true);
        }
        for (condition, expected) in [("if", true), ("unless", false)] {
            if let Some(raw) = tag.directive(condition)
                && expr::truth(&evaluate(&scope, raw)?) != expected
            {
                return Ok(());
            }
        }
        if let Some(raw) = tag.directive("object") {
            scope.selection = Some((
                evaluate(&scope, raw)?,
                raw.trim()
                    .strip_prefix("${")
                    .and_then(|v| v.strip_suffix('}'))
                    .map(str::trim)
                    .filter(|v| expr::identifier(v))
                    .map(str::to_owned),
            ));
        }
        if let Some(raw) = tag.directive("with") {
            for (name, expr) in expr::assignment_list(raw).map_err(loc)? {
                match self.eval(t, &scope, expr).map_err(loc)? {
                    Output::Value(v) => {
                        scope.vars.insert(name.into(), v);
                        scope.fragments.remove(name);
                    }
                    Output::Fragment(f) => {
                        scope.fragments.insert(name.into(), f);
                        scope.vars.remove(name);
                    }
                    Output::NoOp => {}
                }
            }
        }
        if let Some(mode) = tag.directive("inline") {
            scope.inline = mode == "text";
        }
        let mut attrs = Attributes::new(&tag.attrs);
        if let Some(raw) = tag.directive("attr") {
            for (name, e) in expr::attribute_list(raw).map_err(loc)? {
                if let Output::Value(v) = self.eval(t, &scope, e).map_err(loc)? {
                    attrs.standard(name, v, None).map_err(loc)?;
                }
            }
        }
        for (i, attr) in tag.attrs.iter().enumerate() {
            if let Some(name) = attr.directive()
                && html::DIRECT_ATTRIBUTES.contains(&name)
            {
                let value = self
                    .eval(t, &scope, attr.value.as_deref().unwrap_or_default())
                    .map_err(|e| at(t, attr.line, e))?;
                if let Output::Value(mut value) = value {
                    if name == "value"
                        && tag.name.eq_ignore_ascii_case("option")
                        && scope.selected_option.is_some()
                        && let Value::Object(object) = &value
                        && let Some(result) = object.format_value()
                    {
                        value = Value::str(result.map_err(|e| loc(e.to_string()))?);
                    }
                    attrs.standard(name, value, Some(i)).map_err(loc)?;
                } else if matches!(value, Output::NoOp) {
                    attrs.remove(i);
                } else {
                    return Err(loc(format!("th:{name} requires a value")));
                }
            }
        }
        if let Some(raw) = tag.directive("classappend") {
            let diff = text(&evaluate(&scope, raw)?);
            if !diff.is_empty() {
                let value = attrs
                    .get("class")
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| diff.clone(), |old| format!("{old} {diff}"));
                attrs.set("class", Some(value), None);
            }
        }
        let mut body = None;
        for (name, escaped) in [("text", true), ("utext", false)] {
            if let Some(raw) = tag.directive(name) {
                match self.eval(t, &scope, raw).map_err(loc)? {
                    Output::Value(v) => {
                        let value = text(&v);
                        body = Some(if escaped { escape(&value) } else { value });
                    }
                    Output::Fragment(_) => return Err(loc(format!("th:{name} requires a value"))),
                    Output::NoOp => {}
                }
            }
        }
        let remove = tag.directive("remove").unwrap_or("none").trim();
        if remove == "all" {
            return Ok(());
        }
        if let Some(raw) = tag.directive("field") {
            let expanded = self.expand(t, &scope, raw).map_err(loc)?;
            let field =
                selection_path(&expanded).ok_or_else(|| loc("invalid th:field path".into()))?;
            if scope.selection.is_none() {
                return Err(loc("th:field requires th:object".into()));
            }
            let binding = scope.binding();
            let rejected = binding
                .matching(field)
                .find_map(|e| e.rejected_value.clone());
            let actual = || {
                let formatted = scope.selection.as_ref().and_then(|(value, _)| match value {
                    Value::Object(object) => object.format_property(field),
                    _ => None,
                });
                match formatted {
                    Some(result) => result.map(Value::str).map_err(|e| loc(e.to_string())),
                    None => evaluate(&scope, &expanded),
                }
            };
            let value = match &rejected {
                Some(value) => value.clone(),
                None => actual()?,
            };
            match tag.name.to_ascii_lowercase().as_str() {
                "input" => {
                    let input_type = attrs.get("type").unwrap_or("text").to_ascii_lowercase();
                    if matches!(input_type.as_str(), "checkbox" | "radio" | "file") {
                        return Err(loc(format!(
                            "unsupported form input th:field type {input_type}"
                        )));
                    }
                    attrs.field_names(field);
                    attrs.set_with_escape(
                        "value",
                        Some(text(&value)),
                        None,
                        crate::form_escapes::escape,
                    );
                }
                "select" => {
                    attrs.field_names(field);
                    scope.selected_option = Some(if rejected.is_some() {
                        Value::list(vec![value, actual()?])
                    } else {
                        value
                    });
                }
                "textarea" => {
                    attrs.field_names(field);
                    body = Some(format!("\n{}", escape(&text(&value))));
                }
                _ => return Err(loc(format!("th:field on {}", tag.name))),
            }
        }
        if tag.name.eq_ignore_ascii_case("option")
            && let Some(selected) = &scope.selected_option
        {
            let value = attrs
                .get("value")
                .ok_or_else(|| loc("bound option requires value".into()))?;
            let selected = utility::items(selected).map_or_else(
                || text(selected) == value,
                |items| items.iter().any(|v| text(v) == value),
            );
            attrs.set("selected", selected.then(|| "selected".into()), None);
        }
        if let Some(raw) = tag.directive("errors") {
            let expanded = self.expand(t, &scope, raw).map_err(loc)?;
            let field =
                selection_path(&expanded).ok_or_else(|| loc("invalid th:errors path".into()))?;
            let errors: Vec<_> = scope
                .binding()
                .matching(field)
                .map(|e| {
                    e.resolve_message(&*scope.model.messages, &scope.model.locale)
                        .map(|message| escape(&message))
                })
                .collect::<std::result::Result<_, _>>()
                .map_err(loc)?;
            if errors.is_empty() {
                return Ok(());
            }
            body = Some(errors.join("<br />"));
        }
        let omit_tag = tag.name.eq_ignore_ascii_case("th:block") || remove == "tag";
        let has_inserted_body = inserted.is_some_and(Option::is_some);
        let converted = tag.self_closed()
            && !tag.is_void()
            && (body.is_some() || has_inserted_body || remove == "body");
        if !omit_tag {
            attrs.write(tag, converted, out);
        }
        if remove != "body" {
            if let Some(body) = body {
                out.push_str(&body);
            } else if let Some(fragment) = inserted {
                if let Some(fragment) = fragment {
                    self.included(fragment, &scope, out, depth + 1)?;
                }
            } else if remove == "all-but-first" {
                let mut seen = false;
                for node in &tag.children {
                    if matches!(node, Node::Tag(_)) {
                        if seen {
                            continue;
                        }
                        seen = true;
                    }
                    self.nodes(t, std::slice::from_ref(node), &scope, out, depth)?;
                }
            } else {
                self.nodes(t, &tag.children, &scope, out, depth)?;
            }
        }
        if !omit_tag {
            if converted {
                out.push_str("</");
                out.push_str(&tag.name);
                out.push('>');
            } else {
                out.push_str(&tag.end);
            }
        }
        Ok(())
    }
}
fn selection_path(value: &str) -> Option<&str> {
    value
        .trim()
        .strip_prefix("*{")?
        .strip_suffix('}')
        .map(str::trim)
}
fn equals(a: &Value, b: &Value) -> bool {
    a.java_equals(b) || (a.is_number() && b.is_number() && a.as_f64() == b.as_f64())
}
fn object<const N: usize>(values: [(&str, Value); N]) -> Value {
    Value::map(
        values
            .into_iter()
            .map(|(k, v)| (Value::str(k), v))
            .collect(),
    )
}
fn find<'a>(nodes: &'a [Node], selector: &str) -> Option<&'a Tag> {
    for node in nodes {
        if let Node::Tag(tag) = node {
            let matched = if let Some(id) = selector.strip_prefix('#') {
                tag.attr("id") == Some(id)
            } else {
                tag.directive("fragment")
                    .and_then(|s| expr::signature(s).ok())
                    .is_some_and(|(name, _)| name == selector)
                    || tag.name.eq_ignore_ascii_case(selector)
            };
            if matched {
                return Some(tag);
            }
            if let Some(found) = find(&tag.children, selector) {
                return Some(found);
            }
        }
    }
    None
}

struct Attributes(Vec<Option<Attr>>);
impl Attributes {
    fn new(attrs: &[Attr]) -> Self {
        let mut output = Self(attrs.iter().cloned().map(Some).collect());
        for (i, attr) in attrs.iter().enumerate() {
            if attr
                .directive()
                .is_some_and(|d| !html::DIRECT_ATTRIBUTES.contains(&d))
                || attr.name.eq_ignore_ascii_case("xmlns:th")
            {
                output.remove(i);
            }
        }
        output
    }
    fn remove(&mut self, i: usize) {
        if let Some(removed) = self.0[i].take()
            && let Some(next) = self.0[i + 1..].iter_mut().flatten().next()
        {
            next.space = removed.space;
        }
    }
    fn index(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|a| {
            a.as_ref()
                .is_some_and(|a| a.name.eq_ignore_ascii_case(name))
        })
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.index(name)
            .and_then(|i| self.0[i].as_ref())
            .and_then(|a| a.value.as_deref())
    }
    fn set(&mut self, name: &str, value: Option<String>, slot: Option<usize>) {
        self.set_with_escape(name, value, slot, escape);
    }
    fn set_with_escape(
        &mut self,
        name: &str,
        value: Option<String>,
        slot: Option<usize>,
        escape: fn(&str) -> String,
    ) {
        let existing = self.index(name);
        if let (Some(existing), Some(directive)) = (existing, slot)
            && existing != directive
        {
            self.remove(directive);
        }
        let slot = existing.or(slot);
        let space = slot
            .and_then(|i| self.0[i].as_ref())
            .map_or_else(|| " ".into(), |a| a.space.clone());
        if let Some(i) = slot
            && value.is_none()
        {
            self.remove(i);
            return;
        }
        let replacement = value.map(|value| Attr {
            space,
            name: name.into(),
            raw: format!("{name}=\"{}\"", escape(&value)),
            value: Some(value),
            line: 0,
        });
        if let Some(i) = slot {
            self.0[i] = replacement;
        } else if replacement.is_some() {
            self.0.push(replacement);
        }
    }
    fn standard(&mut self, name: &str, value: Value, slot: Option<usize>) -> Syntax<()> {
        let value = text(&value);
        if matches!(name, "href" | "src" | "action") {
            check_scheme(&value)?;
        }
        self.set(
            name,
            (!value.is_empty() || name == "value").then_some(value),
            slot,
        );
        Ok(())
    }
    fn field_names(&mut self, field: &str) {
        if self.get("id").is_none() {
            self.set("id", Some(field.replace(['[', ']'], "")), None);
        }
        self.set("name", Some(field.into()), None);
    }
    fn write(&self, tag: &Tag, converted: bool, out: &mut String) {
        out.push('<');
        out.push_str(&tag.name);
        for attr in self.0.iter().flatten() {
            out.push_str(&attr.space);
            out.push_str(&attr.raw);
        }
        out.push_str(if converted {
            tag.tail.strip_suffix("/>").unwrap_or_default()
        } else {
            &tag.tail
        });
        if converted {
            out.push('>');
        }
    }
}

fn check_scheme(url: &str) -> Syntax<()> {
    let collapsed = url
        .trim_start_matches(|c: char| c <= '\u{20}')
        .chars()
        .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
        .collect::<String>();
    if collapsed
        .get(..11)
        .is_some_and(|s| s.eq_ignore_ascii_case("javascript:"))
    {
        return Err("'javascript:' is forbidden in this context".into());
    }
    Ok(())
}
pub(crate) fn build_link(
    mut base: String,
    args: Vec<(&str, Option<Value>)>,
    path: &str,
) -> Syntax<String> {
    check_scheme(&base)?;
    let mut query = Vec::new();
    for (key, value) in args {
        let single = format!("{{{key}}}");
        let multi = format!("{{/{key}}}");
        if base.contains(&single) || base.contains(&multi) {
            let value = value.as_ref().map(text).unwrap_or_default();
            base = base.replace(&single, &percent(&value, ":@!$&'()*+,;="));
            base = base.replace(&multi, &percent(&value, "/:@!$&'()*+,;="));
        } else {
            let values = value.map_or_else(
                || vec![Value::Null],
                |v| utility::items(&v).unwrap_or_else(|| vec![v]),
            );
            for value in values {
                let key = percent(key, "");
                query.push(if value.is_null() {
                    key
                } else {
                    format!("{key}={}", percent(&text(&value), ""))
                });
            }
        }
    }
    if !query.is_empty() {
        let (head, anchor) = base
            .split_once('#')
            .map_or((base.as_str(), None), |(h, a)| (h, Some(a)));
        base = format!(
            "{head}{}{}{suffix}",
            if head.contains('?') { '&' } else { '?' },
            query.join("&"),
            suffix = anchor.map(|a| format!("#{a}")).unwrap_or_default()
        );
    }
    check_scheme(&base)?;
    if base.starts_with("~/") {
        base.remove(0);
    } else if base.starts_with('/') && !base.starts_with("//") {
        base.insert_str(0, path.trim_end_matches('/'));
    }
    Ok(base)
}
fn percent(s: &str, extra: &str) -> String {
    let mut result = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) || extra.as_bytes().contains(&b) {
            result.push(char::from(b));
        } else {
            use std::fmt::Write;
            let _ = write!(result, "%{b:02X}");
        }
    }
    result
}
