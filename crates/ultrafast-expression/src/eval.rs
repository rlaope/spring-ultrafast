//! Tree-walking evaluator.
//!
//! Spring: `ExpressionState` plus the `getValueInternal` / `getValueRef` / `setValueInternal`
//! methods of every `ast.*` node. Operation tracking (`maximumOperations`), positions and
//! message codes follow Spring.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::ast::{Node, NodeKind, Operator, SelectionKind};
use crate::builtins;
use crate::context::{EvaluationContext, ParserConfiguration};
use crate::convert::{self, NumClass, types};
use crate::decimal::BigDecimal;
use crate::error::{ExceptionKind, ExpressionException, Insert, SpelMessage, SpelResult, eval_err};
use crate::value::{Array, JavaType, List, ListKind, Map, MapKind, TypeKind, Value};

const MAX_CONCATENATED_STRING_LENGTH: usize = 100_000;
const MAX_REPEATED_TEXT_SIZE: i64 = 256;
const MAX_REGEX_LENGTH: usize = 1000;
const MAX_ARRAY_ELEMENTS: i64 = 256 * 1024;

/// Spring: `org.springframework.expression.spel.ExpressionState`.
pub(crate) struct State<'a> {
    pub(crate) ctx: &'a EvaluationContext,
    pub(crate) config: &'a ParserConfiguration,
    root: Value,
    active: Vec<Value>,
    scopes: Vec<Value>,
    ops: usize,
    /// Constant folding: no type converter, no tolerant conversions.
    fold: bool,
}

impl<'a> State<'a> {
    pub(crate) fn new(
        ctx: &'a EvaluationContext,
        root: Value,
        config: &'a ParserConfiguration,
    ) -> Self {
        State {
            ctx,
            config,
            root,
            active: Vec::new(),
            scopes: Vec::new(),
            ops: 0,
            fold: false,
        }
    }

    pub(crate) fn folding(mut self) -> Self {
        self.fold = true;
        self
    }

    /// Spring: `ExpressionState#trackOperation`.
    fn track(&mut self) -> SpelResult<()> {
        self.ops += 1;
        let max = self.config.maximum_operations;
        if self.ops >= max {
            return Err(eval_err(
                0,
                SpelMessage::MAX_OPERATIONS_EXCEEDED,
                vec![Insert::from(max)],
            ));
        }
        Ok(())
    }

    fn active(&self) -> Value {
        self.active
            .last()
            .cloned()
            .unwrap_or_else(|| self.root.clone())
    }

    fn scope_root(&self) -> Value {
        self.scopes
            .last()
            .cloned()
            .unwrap_or_else(|| self.root.clone())
    }

    fn with_active<R>(&mut self, v: Value, f: impl FnOnce(&mut Self) -> R) -> R {
        self.active.push(v);
        let r = f(self);
        self.active.pop();
        r
    }

    fn with_scope<R>(&mut self, v: Value, f: impl FnOnce(&mut Self) -> R) -> R {
        self.active.push(v.clone());
        self.scopes.push(v);
        let r = f(self);
        self.scopes.pop();
        self.active.pop();
        r
    }

    fn convert(&self, v: &Value, target: &JavaType) -> SpelResult<Value> {
        if self.fold {
            if v.class_name() == target.boxed().name() {
                return Ok(v.clone());
            }
            return Err(ExpressionException::new("not foldable"));
        }
        self.ctx.convert_value(v, target)
    }
}

fn reposition(mut e: ExpressionException, pos: i32) -> ExpressionException {
    if matches!(e.kind(), ExceptionKind::SpelEvaluation(_)) {
        e.set_position(pos);
    }
    e
}

fn arithmetic(msg: &str) -> ExpressionException {
    ExpressionException::plain(ExceptionKind::Arithmetic, None, 0, msg)
}

/// Spring: `SpelNodeImpl#getValue(state)`.
pub(crate) fn eval(node: &Node, st: &mut State<'_>) -> SpelResult<Value> {
    stacker::maybe_grow(64 * 1024, 1024 * 1024, || eval_inner(node, st))
}

fn eval_inner(node: &Node, st: &mut State<'_>) -> SpelResult<Value> {
    match &node.kind {
        NodeKind::IntLiteral(v) => Ok(Value::Int(*v)),
        NodeKind::LongLiteral(v) => Ok(Value::Long(*v)),
        NodeKind::FloatLiteral(v) => Ok(Value::Float(*v)),
        NodeKind::RealLiteral(v) => Ok(Value::Double(*v)),
        NodeKind::StringLiteral(s) => Ok(Value::str(s)),
        NodeKind::BooleanLiteral(b) => Ok(Value::Bool(*b)),
        NodeKind::NullLiteral => Ok(Value::Null),
        NodeKind::Op(op) => eval_operator(*op, node, st),
        NodeKind::Not => {
            let b = get_bool(&node.children[0], st)?;
            st.track()?;
            Ok(Value::Bool(!b))
        }
        NodeKind::Ternary => {
            let c = &node.children[0];
            let v = eval(c, st)?;
            let b = st.convert(&v, &types::boolean())?;
            let Value::Bool(b) = b else {
                return Err(eval_err(
                    c.start,
                    SpelMessage::TYPE_CONVERSION_ERROR,
                    vec!["null".into(), "boolean".into()],
                ));
            };
            st.track()?;
            eval(&node.children[if b { 1 } else { 2 }], st)
        }
        NodeKind::Elvis => {
            st.track()?;
            let left = eval(&node.children[0], st)?;
            let empty = matches!(&left, Value::Str(s) if s.is_empty());
            if !left.is_null() && !empty {
                Ok(left)
            } else {
                eval(&node.children[1], st)
            }
        }
        NodeKind::Assign => {
            if !st.ctx.is_assignment_enabled() {
                return Err(eval_err(
                    node.start,
                    SpelMessage::NOT_ASSIGNABLE,
                    vec![node.to_string_ast().into()],
                ));
            }
            st.track()?;
            let value = eval(&node.children[1], st)?;
            set_value(&node.children[0], st, value)
        }
        NodeKind::Compound => value_ref(node, st)?.get(st),
        NodeKind::Property { .. } => {
            let target = st.active();
            read_property(node, &target, st)
        }
        NodeKind::Method { null_safe, name } => {
            let args = eval_args(&node.children, st)?;
            let target = st.active();
            invoke_method(node, *null_safe, name, &target, &args, st)
        }
        NodeKind::Variable(name) => match name.as_str() {
            "this" => Ok(st.active()),
            "root" => Ok(st.root.clone()),
            _ => {
                st.track()?;
                Ok(st.ctx.lookup_variable(name).unwrap_or_default())
            }
        },
        NodeKind::Function(name) => eval_function(node, name, st),
        NodeKind::Indexer { .. } => index_ref(node, st)?.get(st),
        NodeKind::Selection { null_safe, kind } => eval_selection(node, *null_safe, *kind, st),
        NodeKind::Projection { null_safe } => eval_projection(node, *null_safe, st),
        NodeKind::InlineList { constant } => {
            st.track()?;
            let mut items = Vec::with_capacity(node.children.len());
            for c in &node.children {
                st.track()?;
                items.push(eval(c, st)?);
            }
            let kind = if *constant {
                ListKind::Unmodifiable
            } else {
                ListKind::ArrayList
            };
            Ok(Value::List(List::new(kind, items)))
        }
        NodeKind::InlineMap { constant } => {
            st.track()?;
            let mut entries = Vec::with_capacity(node.children.len() / 2);
            for kv in node.children.chunks(2) {
                let key = match &kv[0].kind {
                    NodeKind::Property { name, .. } => Value::str(name),
                    _ => eval(&kv[0], st)?,
                };
                let value = match kv.get(1) {
                    Some(v) => eval(v, st)?,
                    None => Value::Null,
                };
                st.track()?;
                entries.push((key, value));
            }
            let kind = if *constant {
                MapKind::Unmodifiable
            } else {
                MapKind::LinkedHashMap
            };
            Ok(Value::Map(Map::new(kind, entries)))
        }
        NodeKind::TypeReference { dims } => {
            let name = qualified_name(&node.children[0]);
            st.track()?;
            let mut ty = match convert::primitive_type(&name) {
                Some(p) if !name.contains('.') => p,
                _ => st.ctx.find_type(&name)?,
            };
            for _ in 0..*dims {
                ty = JavaType::array_of(&ty);
            }
            Ok(Value::Type(ty))
        }
        NodeKind::QualifiedIdentifier => Ok(Value::str(qualified_name(node))),
        NodeKind::Identifier(id) => Ok(Value::str(id)),
        NodeKind::Constructor {
            array_dims,
            has_initializer,
        } => {
            st.track()?;
            match array_dims {
                Some(dims) => create_array(node, dims, *has_initializer, st),
                None => create_instance(node, st),
            }
        }
        NodeKind::BeanReference(name) => {
            let Some(resolver) = st.ctx.bean_resolver() else {
                return Err(eval_err(
                    node.start,
                    SpelMessage::NO_BEAN_RESOLVER_REGISTERED,
                    vec![name.as_str().into()],
                ));
            };
            st.track()?;
            resolver.resolve(st.ctx, name).map_err(|msg| {
                eval_err(
                    node.start,
                    SpelMessage::EXCEPTION_DURING_BEAN_RESOLUTION,
                    vec![name.as_str().into(), msg.into()],
                )
            })
        }
    }
}

fn qualified_name(node: &Node) -> String {
    match &node.kind {
        NodeKind::QualifiedIdentifier => node
            .children
            .iter()
            .map(|c| match &c.kind {
                NodeKind::Identifier(s) => s.clone(),
                _ => c.to_string_ast(),
            })
            .collect::<Vec<_>>()
            .join("."),
        _ => node.to_string_ast(),
    }
}

fn eval_args(children: &[Node], st: &mut State<'_>) -> SpelResult<Vec<Value>> {
    let mut args = Vec::with_capacity(children.len());
    for c in children {
        let scope_root = st.scope_root();
        args.push(st.with_active(scope_root, |st| eval(c, st))?);
    }
    Ok(args)
}

/// Converts an operand to `boolean` (Spring: `getValue(state, Boolean.class)` + null check).
fn get_bool(operand: &Node, st: &mut State<'_>) -> SpelResult<bool> {
    let r = (|| {
        let v = eval(operand, st)?;
        match st.convert(&v, &types::boolean())? {
            Value::Bool(b) => Ok(b),
            _ => Err(eval_err(
                0,
                SpelMessage::TYPE_CONVERSION_ERROR,
                vec!["null".into(), "boolean".into()],
            )),
        }
    })();
    r.map_err(|e| reposition(e, operand.start))
}

fn format_method(name: &str, args: &[Value]) -> String {
    let parts: Vec<String> = args.iter().map(Value::class_name).collect();
    format!("{name}({})", parts.join(","))
}

fn type_display_name(target: &Value) -> String {
    match target {
        Value::Type(t) => t.name().to_string(),
        other => other.class_name(),
    }
}

// ------------------------------------------------------------------ operators

fn operate_error(op: &str, l: &Value, r: &Value) -> ExpressionException {
    eval_err(
        0,
        SpelMessage::OPERATOR_NOT_SUPPORTED_BETWEEN_TYPES,
        vec![op.into(), l.class_name().into(), r.class_name().into()],
    )
}

fn eval_operator(op: Operator, node: &Node, st: &mut State<'_>) -> SpelResult<Value> {
    match op {
        Operator::And | Operator::Or => {
            st.track()?;
            let left = get_bool(&node.children[0], st)?;
            if op == Operator::And && !left {
                return Ok(Value::Bool(false));
            }
            if op == Operator::Or && left {
                return Ok(Value::Bool(true));
            }
            Ok(Value::Bool(get_bool(&node.children[1], st)?))
        }
        Operator::Inc { postfix } | Operator::Dec { postfix } => {
            inc_dec(node, matches!(op, Operator::Inc { .. }), postfix, st)
        }
        Operator::Plus if node.children.len() == 1 => {
            let v = eval(&node.children[0], st)?;
            if v.is_number() {
                st.track()?;
                return Ok(v);
            }
            Err(operate_error("ADD", &v, &Value::Null))
        }
        Operator::Minus if node.children.len() == 1 => {
            let v = eval(&node.children[0], st)?;
            if v.is_number() {
                st.track()?;
                return Ok(match v {
                    Value::BigDecimal(d) => Value::from(d.neg()),
                    Value::BigInteger(b) => Value::from(-(*b).clone()),
                    Value::Double(d) => Value::Double(0.0 - d),
                    Value::Float(f) => Value::Float(0.0 - f),
                    Value::Long(l) => Value::Long(0i64.wrapping_sub(l)),
                    Value::Int(i) => Value::Int(0i32.wrapping_sub(i)),
                    Value::Short(s) => Value::Int(-i32::from(s)),
                    Value::Byte(b) => Value::Int(-i32::from(b)),
                    other => other,
                });
            }
            Err(operate_error("SUBTRACT", &v, &Value::Null))
        }
        Operator::Plus => {
            let left = eval(&node.children[0], st)?;
            let right = eval(&node.children[1], st)?;
            plus(node, &left, &right, st)
        }
        Operator::Minus => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            if let Some(v) = numeric_binary(op, &l, &r, st)? {
                return Ok(v);
            }
            if let (Value::Str(s), Value::Int(i)) = (&l, &r) {
                let mut chars = s.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    st.track()?;
                    let code = (c as u32 as i64 - i64::from(*i)) as u16;
                    return Ok(Value::str(String::from_utf16_lossy(&[code])));
                }
            }
            Err(operate_error("SUBTRACT", &l, &r))
        }
        Operator::Multiply => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            if let Some(v) = numeric_binary(op, &l, &r, st)? {
                return Ok(v);
            }
            if let (Value::Str(s), Value::Int(count)) = (&l, &r) {
                if *count < 0 {
                    return Err(eval_err(
                        node.start,
                        SpelMessage::NEGATIVE_REPEATED_TEXT_COUNT,
                        vec![Insert::from(*count)],
                    ));
                }
                let len = s.encode_utf16().count() as i64;
                if len * i64::from(*count) > MAX_REPEATED_TEXT_SIZE {
                    return Err(eval_err(
                        node.children[1].start,
                        SpelMessage::MAX_REPEATED_TEXT_SIZE_EXCEEDED,
                        vec![Insert::Int(MAX_REPEATED_TEXT_SIZE)],
                    ));
                }
                st.track()?;
                return Ok(Value::str(s.repeat(*count as usize)));
            }
            Err(operate_error("MULTIPLY", &l, &r))
        }
        Operator::Divide | Operator::Modulus => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            if let Some(v) = numeric_binary(op, &l, &r, st)? {
                return Ok(v);
            }
            let name = if op == Operator::Divide {
                "DIVIDE"
            } else {
                "MODULUS"
            };
            Err(operate_error(name, &l, &r))
        }
        Operator::Power => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            power(node, &l, &r, st)
        }
        Operator::Eq | Operator::Ne => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            st.track()?;
            let eq = equality_check(&l, &r);
            Ok(Value::Bool(if op == Operator::Eq { eq } else { !eq }))
        }
        Operator::Lt | Operator::Le | Operator::Gt | Operator::Ge => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            st.track()?;
            Ok(Value::Bool(relational(op, &l, &r)?))
        }
        Operator::Instanceof => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            st.track()?;
            let Value::Type(ty) = &r else {
                let name = if r.is_null() {
                    "null".to_string()
                } else {
                    r.class_name()
                };
                return Err(eval_err(
                    node.children[1].start,
                    SpelMessage::INSTANCEOF_OPERATOR_NEEDS_CLASS_OPERAND,
                    vec![name.into()],
                ));
            };
            Ok(Value::Bool(!l.is_null() && l.is_instance_of(ty)))
        }
        Operator::Matches => matches_op(node, st),
        Operator::Between => {
            let l = eval(&node.children[0], st)?;
            let r = eval(&node.children[1], st)?;
            let pair = match &r {
                Value::List(list) if list.len() == 2 && !list.is_set() => list.items(),
                _ => {
                    return Err(eval_err(
                        node.children[1].start,
                        SpelMessage::BETWEEN_RIGHT_OPERAND_MUST_BE_TWO_ELEMENT_LIST,
                        vec![],
                    ));
                }
            };
            let r = (|| {
                st.track()?;
                if convert::compare_values(&l, &pair[0])? == Ordering::Less {
                    return Ok(false);
                }
                st.track()?;
                Ok(convert::compare_values(&l, &pair[1])? != Ordering::Greater)
            })();
            r.map(Value::Bool).map_err(|e| reposition(e, node.start))
        }
    }
}

fn plus(node: &Node, l: &Value, r: &Value, st: &mut State<'_>) -> SpelResult<Value> {
    if let Some(v) = numeric_binary(Operator::Plus, l, r, st)? {
        return Ok(v);
    }
    let check = |n: usize| -> SpelResult<()> {
        if n > MAX_CONCATENATED_STRING_LENGTH {
            return Err(eval_err(
                node.start,
                SpelMessage::MAX_CONCATENATED_STRING_LENGTH_EXCEEDED,
                vec![Insert::from(MAX_CONCATENATED_STRING_LENGTH)],
            ));
        }
        Ok(())
    };
    let to_text = |v: &Value, st: &State<'_>| -> SpelResult<String> {
        if v.is_null() {
            return Ok("null".into());
        }
        if st.fold {
            return Err(ExpressionException::new("not foldable"));
        }
        Ok(st.convert(v, &types::string())?.to_java_string())
    };
    let (ls, rs) = match (l, r) {
        (Value::Str(a), Value::Str(b)) => {
            check(utf16_len(a))?;
            check(utf16_len(b))?;
            (a.to_string(), b.to_string())
        }
        (Value::Str(a), other) => {
            check(utf16_len(a))?;
            let b = to_text(other, st)?;
            check(utf16_len(&b))?;
            (a.to_string(), b)
        }
        (other, Value::Str(b)) => {
            check(utf16_len(b))?;
            let a = to_text(other, st)?;
            check(utf16_len(&a))?;
            (a, b.to_string())
        }
        _ => return Err(operate_error("ADD", l, r)),
    };
    check(utf16_len(&ls) + utf16_len(&rs))?;
    st.track()?;
    Ok(Value::str(ls + &rs))
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Binary `+ - * / %` over two numbers with Spring's promotion rules.
fn numeric_binary(
    op: Operator,
    l: &Value,
    r: &Value,
    st: &mut State<'_>,
) -> SpelResult<Option<Value>> {
    let Some(class) = convert::promote(l, r) else {
        return Ok(None);
    };
    st.track()?;
    let bad = || ExpressionException::new("number conversion failed");
    let v = match class {
        NumClass::BigDecimal => {
            let (a, b) = (
                l.to_big_decimal().ok_or_else(bad)?,
                r.to_big_decimal().ok_or_else(bad)?,
            );
            Value::from(match op {
                Operator::Plus => a.add(&b),
                Operator::Minus => a.sub(&b),
                Operator::Multiply => a.mul(&b),
                Operator::Divide => a
                    .div_half_even(&b, a.scale().max(b.scale()))
                    .ok_or_else(|| arithmetic("Division by zero"))?,
                _ => a.rem(&b).ok_or_else(|| arithmetic("Division by zero"))?,
            })
        }
        NumClass::Double => {
            let (a, b) = (l.as_f64().ok_or_else(bad)?, r.as_f64().ok_or_else(bad)?);
            Value::Double(match op {
                Operator::Plus => a + b,
                Operator::Minus => a - b,
                Operator::Multiply => a * b,
                Operator::Divide => a / b,
                _ => a % b,
            })
        }
        NumClass::Float => {
            let (a, b) = (
                l.float_value().ok_or_else(bad)?,
                r.float_value().ok_or_else(bad)?,
            );
            Value::Float(match op {
                Operator::Plus => a + b,
                Operator::Minus => a - b,
                Operator::Multiply => a * b,
                Operator::Divide => a / b,
                _ => a % b,
            })
        }
        NumClass::BigInteger => {
            let (a, b) = (
                l.to_big_integer().ok_or_else(bad)?,
                r.to_big_integer().ok_or_else(bad)?,
            );
            let zero = num_bigint::BigInt::from(0);
            if matches!(op, Operator::Divide | Operator::Modulus) && b == zero {
                return Err(arithmetic("BigInteger divide by zero"));
            }
            Value::from(match op {
                Operator::Plus => a + b,
                Operator::Minus => a - b,
                Operator::Multiply => a * b,
                Operator::Divide => a / b,
                _ => a % b,
            })
        }
        NumClass::Long => {
            let (a, b) = (
                l.long_value().ok_or_else(bad)?,
                r.long_value().ok_or_else(bad)?,
            );
            Value::Long(int_op(op, a, b)?)
        }
        NumClass::Int | NumClass::Short | NumClass::Byte => {
            let (a, b) = (
                l.int_value().ok_or_else(bad)?,
                r.int_value().ok_or_else(bad)?,
            );
            if matches!(op, Operator::Divide | Operator::Modulus) && b == 0 {
                return Err(arithmetic("/ by zero"));
            }
            Value::Int(match op {
                Operator::Plus => a.wrapping_add(b),
                Operator::Minus => a.wrapping_sub(b),
                Operator::Multiply => a.wrapping_mul(b),
                Operator::Divide => a.wrapping_div(b),
                _ => a.wrapping_rem(b),
            })
        }
    };
    Ok(Some(v))
}

fn int_op(op: Operator, a: i64, b: i64) -> SpelResult<i64> {
    if matches!(op, Operator::Divide | Operator::Modulus) && b == 0 {
        return Err(arithmetic("/ by zero"));
    }
    Ok(match op {
        Operator::Plus => a.wrapping_add(b),
        Operator::Minus => a.wrapping_sub(b),
        Operator::Multiply => a.wrapping_mul(b),
        Operator::Divide => a.wrapping_div(b),
        _ => a.wrapping_rem(b),
    })
}

fn power(node: &Node, l: &Value, r: &Value, st: &mut State<'_>) -> SpelResult<Value> {
    if !(l.is_number() && r.is_number()) {
        return Err(operate_error("POWER", l, r));
    }
    st.track()?;
    let check_bits = |bits: u64, exp: i32, st: &State<'_>| -> SpelResult<()> {
        let max = st.config.maximum_big_power_bits;
        if (bits as i64).saturating_mul(i64::from(exp)) > max as i64 {
            return Err(eval_err(
                node.start,
                SpelMessage::MAX_BIG_POWER_RESULT_EXCEEDED,
                vec![
                    Insert::Int(bits as i64),
                    Insert::from(exp),
                    Insert::Int(max as i64),
                ],
            ));
        }
        Ok(())
    };
    let exp = r.int_value().unwrap_or(0);
    match l {
        Value::BigDecimal(d) => {
            check_bits(d.unscaled_bit_length(), exp, st)?;
            if exp < 0 {
                return Err(arithmetic("Invalid operation"));
            }
            return Ok(Value::from(d.pow(exp as u32)));
        }
        Value::BigInteger(b) => {
            check_bits(crate::value::bit_length(b), exp, st)?;
            if exp < 0 {
                return Err(arithmetic("Negative exponent"));
            }
            return Ok(Value::from(num_traits::pow((**b).clone(), exp as usize)));
        }
        _ => {}
    }
    let is = |v: &Value, f: fn(&Value) -> bool| f(l) || f(r) || f(v);
    if is(l, |v| matches!(v, Value::Double(_))) {
        return Ok(Value::Double(
            l.as_f64().unwrap_or(0.0).powf(r.as_f64().unwrap_or(0.0)),
        ));
    }
    if is(l, |v| matches!(v, Value::Float(_))) {
        let (a, b) = (
            l.float_value().unwrap_or(0.0),
            r.float_value().unwrap_or(0.0),
        );
        return Ok(Value::Double(f64::from(a).powf(f64::from(b))));
    }
    let d = l.as_f64().unwrap_or(0.0).powf(r.as_f64().unwrap_or(0.0));
    if d > f64::from(i32::MAX) || matches!(l, Value::Long(_)) || matches!(r, Value::Long(_)) {
        Ok(Value::Long(convert::narrow_i64(d)))
    } else {
        Ok(Value::Int(convert::narrow_i32(d)))
    }
}

/// Spring: `Operator.equalityCheck`.
pub(crate) fn equality_check(l: &Value, r: &Value) -> bool {
    if let Some(eq) = convert::numbers_equal(l, r) {
        return eq;
    }
    if let (Some(a), Some(b)) = (l.as_char_sequence(), r.as_char_sequence()) {
        return a == b;
    }
    if l.java_equals(r) {
        return true;
    }
    if convert::can_compare(l, r) {
        return convert::compare_values(l, r).is_ok_and(|o| o == Ordering::Equal);
    }
    false
}

fn relational(op: Operator, l: &Value, r: &Value) -> SpelResult<bool> {
    let test = |o: Ordering| match op {
        Operator::Lt => o == Ordering::Less,
        Operator::Le => o != Ordering::Greater,
        Operator::Gt => o == Ordering::Greater,
        _ => o != Ordering::Less,
    };
    if let Some(class) = convert::promote(l, r) {
        if matches!(class, NumClass::Double | NumClass::Float) {
            let (a, b) = if class == NumClass::Double {
                (l.as_f64().unwrap_or(0.0), r.as_f64().unwrap_or(0.0))
            } else {
                (
                    f64::from(l.float_value().unwrap_or(0.0)),
                    f64::from(r.float_value().unwrap_or(0.0)),
                )
            };
            return Ok(match op {
                Operator::Lt => a < b,
                Operator::Le => a <= b,
                Operator::Gt => a > b,
                _ => a >= b,
            });
        }
        if let Some(o) = convert::compare_numbers(l, r) {
            return Ok(test(o));
        }
    }
    if let (Some(a), Some(b)) = (l.as_char_sequence(), r.as_char_sequence()) {
        return Ok(test(convert::java_string_cmp(&a, &b)));
    }
    Ok(test(convert::compare_values(l, r)?))
}

fn regex_cache() -> &'static Mutex<HashMap<String, Arc<fancy_regex::Regex>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<fancy_regex::Regex>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn compile_regex(pattern: &str) -> Result<Arc<fancy_regex::Regex>, String> {
    if let Some(r) = regex_cache()
        .lock()
        .ok()
        .and_then(|c| c.get(pattern).cloned())
    {
        return Ok(r);
    }
    let r = fancy_regex::RegexBuilder::new(&format!("\\A(?:{pattern})\\z"))
        .backtrack_limit(1_000_000)
        .build()
        .map_err(|e| e.to_string())?;
    let r = Arc::new(r);
    if let Ok(mut c) = regex_cache().lock() {
        if c.len() >= 256 {
            c.clear();
        }
        c.insert(pattern.to_string(), r.clone());
    }
    Ok(r)
}

fn matches_op(node: &Node, st: &mut State<'_>) -> SpelResult<Value> {
    if st.fold {
        return Err(ExpressionException::new("not foldable"));
    }
    let (lop, rop) = (&node.children[0], &node.children[1]);
    let input = eval(lop, st)?;
    let input = st.convert(&input, &types::string())?;
    let Value::Str(input) = input else {
        return Err(eval_err(
            lop.start,
            SpelMessage::INVALID_FIRST_OPERAND_FOR_MATCHES_OPERATOR,
            vec![Insert::Null],
        ));
    };
    let right = eval(rop, st)?;
    let Value::Str(regex) = &right else {
        let ins = if right.is_null() {
            Insert::Null
        } else {
            Insert::from(right.to_java_string())
        };
        return Err(eval_err(
            rop.start,
            SpelMessage::INVALID_SECOND_OPERAND_FOR_MATCHES_OPERATOR,
            vec![ins],
        ));
    };
    if utf16_len(regex) > MAX_REGEX_LENGTH {
        return Err(eval_err(
            rop.start,
            SpelMessage::MAX_REGEX_LENGTH_EXCEEDED,
            vec![Insert::from(MAX_REGEX_LENGTH)],
        ));
    }
    st.track()?;
    let re = compile_regex(regex).map_err(|_| {
        eval_err(
            rop.start,
            SpelMessage::INVALID_PATTERN,
            vec![regex.to_string().into()],
        )
    })?;
    match re.is_match(&input) {
        Ok(b) => Ok(Value::Bool(b)),
        Err(_) => Err(eval_err(
            rop.start,
            SpelMessage::FLAWED_PATTERN,
            vec![regex.to_string().into()],
        )),
    }
}

fn inc_dec(node: &Node, inc: bool, postfix: bool, st: &mut State<'_>) -> SpelResult<Value> {
    let not_supported = if inc {
        SpelMessage::OPERAND_NOT_INCREMENTABLE
    } else {
        SpelMessage::OPERAND_NOT_DECREMENTABLE
    };
    if !st.ctx.is_assignment_enabled() {
        return Err(eval_err(
            node.start,
            not_supported,
            vec![node.to_string_ast().into()],
        ));
    }
    let operand = &node.children[0];
    let r = value_ref(operand, st)?;
    let value = r.get(st)?;
    let delta = if inc { 1 } else { -1 };
    let new_value = if value.is_number() {
        st.track()?;
        match &value {
            Value::BigDecimal(d) => Value::from(d.add(&BigDecimal::from_i64(delta))),
            Value::Double(d) => Value::Double(d + delta as f64),
            Value::Float(f) => Value::Float(f + delta as f32),
            Value::BigInteger(b) => Value::from((**b).clone() + delta),
            Value::Long(l) => Value::Long(l.wrapping_add(delta)),
            Value::Int(i) => Value::Int(i.wrapping_add(delta as i32)),
            Value::Short(s) => Value::Short(s.wrapping_add(delta as i16)),
            Value::Byte(b) => Value::Byte(b.wrapping_add(delta as i8)),
            other => other.clone(),
        }
    } else {
        return Err(eval_err(
            operand.start,
            not_supported,
            vec![operand.to_string_ast().into()],
        ));
    };
    st.track()?;
    if let Err(e) = r.set(st, new_value.clone()) {
        if e.message_code() == Some(SpelMessage::SETVALUE_NOT_SUPPORTED) {
            return Err(eval_err(operand.start, not_supported, vec![]));
        }
        return Err(e);
    }
    Ok(if postfix { value } else { new_value })
}

// ------------------------------------------------------------------ references

/// Spring: `ast.ValueRef`.
pub(crate) enum Ref<'n> {
    Null,
    Holder {
        value: Value,
        ast: String,
        pos: i32,
    },
    Variable {
        name: String,
        value: Value,
    },
    Property {
        target: Value,
        node: &'n Node,
    },
    Array {
        array: Array,
        index: i32,
        pos: i32,
    },
    List {
        list: List,
        index: i32,
        pos: i32,
    },
    Collection {
        items: Vec<Value>,
        index: i32,
        pos: i32,
        class: String,
    },
    Map {
        map: Map,
        key: Value,
    },
    Str {
        s: Arc<str>,
        index: i32,
        pos: i32,
    },
}

impl Ref<'_> {
    pub(crate) fn get(&self, st: &mut State<'_>) -> SpelResult<Value> {
        match self {
            Ref::Null => Ok(Value::Null),
            Ref::Holder { value, .. } | Ref::Variable { value, .. } => Ok(value.clone()),
            Ref::Property { target, node } => read_property(node, target, st),
            Ref::Array { array, index, pos } => {
                st.track()?;
                if *index < 0 || *index as usize >= array.len() {
                    return Err(eval_err(
                        *pos,
                        SpelMessage::ARRAY_INDEX_OUT_OF_BOUNDS,
                        vec![Insert::from(array.len()), Insert::from(*index)],
                    ));
                }
                Ok(array.get(*index as usize).unwrap_or_default())
            }
            Ref::List { list, index, pos } => {
                if *index < 0 || *index as usize >= list.len() {
                    return Err(eval_err(
                        *pos,
                        SpelMessage::COLLECTION_INDEX_OUT_OF_BOUNDS,
                        vec![Insert::from(list.len()), Insert::from(*index)],
                    ));
                }
                st.track()?;
                Ok(list.get(*index as usize).unwrap_or_default())
            }
            Ref::Collection {
                items, index, pos, ..
            } => {
                for (i, v) in items.iter().enumerate() {
                    st.track()?;
                    if i as i32 == *index {
                        return Ok(v.clone());
                    }
                }
                Err(eval_err(
                    *pos,
                    SpelMessage::COLLECTION_INDEX_OUT_OF_BOUNDS,
                    vec![Insert::from(items.len()), Insert::from(*index)],
                ))
            }
            Ref::Map { map, key } => {
                st.track()?;
                Ok(map.get(key).unwrap_or_default())
            }
            Ref::Str { s, index, pos } => {
                let units: Vec<u16> = s.encode_utf16().collect();
                if *index < 0 || *index as usize >= units.len() {
                    return Err(eval_err(
                        *pos,
                        SpelMessage::STRING_INDEX_OUT_OF_BOUNDS,
                        vec![Insert::from(units.len()), Insert::from(*index)],
                    ));
                }
                st.track()?;
                Ok(Value::str(String::from_utf16_lossy(
                    &units[*index as usize..*index as usize + 1],
                )))
            }
        }
    }

    pub(crate) fn set(&self, st: &mut State<'_>, v: Value) -> SpelResult<()> {
        match self {
            Ref::Null => Err(eval_err(
                0,
                SpelMessage::NOT_ASSIGNABLE,
                vec!["null".into()],
            )),
            Ref::Holder { ast, pos, .. } => Err(eval_err(
                *pos,
                SpelMessage::NOT_ASSIGNABLE,
                vec![ast.as_str().into()],
            )),
            Ref::Variable { name, .. } => {
                st.ctx.set_variable(name, v);
                Ok(())
            }
            Ref::Property { target, node } => write_property(node, target, v, st),
            Ref::Array { array, index, pos } => {
                let v = st.convert(&v, array.component())?;
                if *index < 0 || *index as usize >= array.len() {
                    return Err(eval_err(
                        *pos,
                        SpelMessage::ARRAY_INDEX_OUT_OF_BOUNDS,
                        vec![Insert::from(array.len()), Insert::from(*index)],
                    ));
                }
                st.track()?;
                array.set(*index as usize, v);
                Ok(())
            }
            Ref::List { list, index, pos } => {
                if *index < 0 || *index as usize >= list.len() {
                    return Err(eval_err(
                        *pos,
                        SpelMessage::COLLECTION_INDEX_OUT_OF_BOUNDS,
                        vec![Insert::from(list.len()), Insert::from(*index)],
                    ));
                }
                st.track()?;
                list.set(*index as usize, v)
            }
            Ref::Collection { pos, class, .. } => Err(eval_err(
                *pos,
                SpelMessage::INDEXING_NOT_SUPPORTED_FOR_TYPE,
                vec![class.as_str().into()],
            )),
            Ref::Map { map, key } => {
                st.track()?;
                map.put(key.clone(), v).map(|_| ())
            }
            Ref::Str { pos, .. } => Err(eval_err(
                *pos,
                SpelMessage::INDEXING_NOT_SUPPORTED_FOR_TYPE,
                vec!["java.lang.String".into()],
            )),
        }
    }

    pub(crate) fn is_writable(&self, st: &mut State<'_>) -> bool {
        match self {
            Ref::Null | Ref::Holder { .. } => false,
            Ref::Property { target, node } => {
                let NodeKind::Property { name, .. } = &node.kind else {
                    return false;
                };
                is_writable_property(name, target, st)
            }
            _ => true,
        }
    }
}

/// Spring: `SpelNodeImpl#getValueRef`.
pub(crate) fn value_ref<'n>(node: &'n Node, st: &mut State<'_>) -> SpelResult<Ref<'n>> {
    match &node.kind {
        NodeKind::Compound => {
            let n = node.children.len();
            let first = &node.children[0];
            let mut result = eval(first, st).map_err(|e| reposition(e, first.start))?;
            for child in &node.children[1..n - 1] {
                result = st
                    .with_active(result, |st| eval(child, st))
                    .map_err(|e| reposition(e, child.start))?;
            }
            let last = &node.children[n - 1];
            st.with_active(result, |st| value_ref(last, st))
                .map_err(|e| reposition(e, last.start))
        }
        NodeKind::Property { .. } => Ok(Ref::Property {
            target: st.active(),
            node,
        }),
        NodeKind::Variable(name) => match name.as_str() {
            "this" => Ok(Ref::Holder {
                value: st.active(),
                ast: node.to_string_ast(),
                pos: node.start,
            }),
            "root" => Ok(Ref::Holder {
                value: st.root.clone(),
                ast: node.to_string_ast(),
                pos: node.start,
            }),
            _ => {
                st.track()?;
                Ok(Ref::Variable {
                    name: name.clone(),
                    value: st.ctx.lookup_variable(name).unwrap_or_default(),
                })
            }
        },
        NodeKind::Indexer { .. } => index_ref(node, st),
        NodeKind::Method {
            null_safe: true, ..
        }
        | NodeKind::Selection {
            null_safe: true, ..
        }
        | NodeKind::Projection { null_safe: true } => {
            if st.active().is_null() {
                return Ok(Ref::Null);
            }
            holder(node, st)
        }
        _ => holder(node, st),
    }
}

fn holder<'n>(node: &'n Node, st: &mut State<'_>) -> SpelResult<Ref<'n>> {
    Ok(Ref::Holder {
        value: eval(node, st)?,
        ast: node.to_string_ast(),
        pos: node.start,
    })
}

fn index_ref<'n>(node: &'n Node, st: &mut State<'_>) -> SpelResult<Ref<'n>> {
    let null_safe = node.is_null_safe();
    let target = st.active();
    if target.is_null() {
        if null_safe {
            return Ok(Ref::Null);
        }
        return Err(eval_err(
            node.start,
            SpelMessage::CANNOT_INDEX_INTO_NULL_VALUE,
            vec![],
        ));
    }
    let child = &node.children[0];
    let index = match (&target, &child.kind) {
        (Value::Map(_), NodeKind::Property { name, .. }) => Value::str(name),
        _ => {
            let root = st.root.clone();
            st.with_active(root, |st| eval(child, st))?
        }
    };
    let pos = node.start;
    let to_index = |st: &State<'_>, index: &Value| -> SpelResult<i32> {
        match st.convert(index, &types::integer())? {
            Value::Int(i) => Ok(i),
            other => Err(eval_err(
                0,
                SpelMessage::TYPE_CONVERSION_ERROR,
                vec![other.class_name().into(), "java.lang.Integer".into()],
            )),
        }
    };
    match &target {
        Value::Array(a) => Ok(Ref::Array {
            array: a.clone(),
            index: to_index(st, &index)?,
            pos,
        }),
        Value::List(l) if !l.is_set() => Ok(Ref::List {
            list: l.clone(),
            index: to_index(st, &index)?,
            pos,
        }),
        Value::Map(m) => Ok(Ref::Map {
            map: m.clone(),
            key: index,
        }),
        Value::Str(s) => Ok(Ref::Str {
            s: s.clone(),
            index: to_index(st, &index)?,
            pos,
        }),
        Value::List(l) => Ok(Ref::Collection {
            items: l.items(),
            index: to_index(st, &index)?,
            pos,
            class: l.class_name().to_string(),
        }),
        Value::Object(o) if o.iterate().is_some() && index.is_number() => Ok(Ref::Collection {
            items: o.iterate().unwrap_or_default(),
            index: to_index(st, &index)?,
            pos,
            class: o.type_name().to_string(),
        }),
        _ => {
            if let Value::Str(name) = &index {
                if matches!(target, Value::Object(_)) {
                    return Ok(Ref::Holder {
                        value: read_named_property(name, &target, node.start, st)?,
                        ast: node.to_string_ast(),
                        pos,
                    });
                }
            }
            Err(eval_err(
                pos,
                SpelMessage::INDEXING_NOT_SUPPORTED_FOR_TYPE,
                vec![target.class_name().into()],
            ))
        }
    }
}

/// Spring: `SpelNodeImpl#setValueInternal`.
pub(crate) fn set_value(node: &Node, st: &mut State<'_>, value: Value) -> SpelResult<Value> {
    match &node.kind {
        NodeKind::Variable(name) => {
            st.track()?;
            st.ctx
                .assign_variable(name, value)
                .map_err(|e| reposition(e, node.start))
        }
        NodeKind::Property { .. } => {
            let target = st.active();
            write_property(node, &target, value.clone(), st)?;
            Ok(value)
        }
        NodeKind::Compound | NodeKind::Indexer { .. } => {
            let r = value_ref(node, st)?;
            r.set(st, value.clone())?;
            Ok(value)
        }
        _ => Err(eval_err(
            node.start,
            SpelMessage::SETVALUE_NOT_SUPPORTED,
            vec![node_class_name(node).into()],
        )),
    }
}

/// Spring: `SpelNodeImpl#isWritable`.
pub(crate) fn is_writable(node: &Node, st: &mut State<'_>) -> SpelResult<bool> {
    Ok(match &node.kind {
        NodeKind::Variable(name) => name != "this" && name != "root",
        NodeKind::Property { name, .. } => {
            let target = st.active();
            is_writable_property(name, &target, st)
        }
        NodeKind::Compound | NodeKind::Indexer { .. } => value_ref(node, st)?.is_writable(st),
        _ => false,
    })
}

/// The Spring AST class name of a node (used in `SETVALUE_NOT_SUPPORTED`).
pub(crate) fn node_class_name(node: &Node) -> String {
    let simple = match &node.kind {
        NodeKind::IntLiteral(_) => "IntLiteral",
        NodeKind::LongLiteral(_) => "LongLiteral",
        NodeKind::FloatLiteral(_) => "FloatLiteral",
        NodeKind::RealLiteral(_) => "RealLiteral",
        NodeKind::StringLiteral(_) => "StringLiteral",
        NodeKind::BooleanLiteral(_) => "BooleanLiteral",
        NodeKind::NullLiteral => "NullLiteral",
        NodeKind::Op(op) => match op {
            Operator::And => "OpAnd",
            Operator::Or => "OpOr",
            Operator::Plus => "OpPlus",
            Operator::Minus => "OpMinus",
            Operator::Multiply => "OpMultiply",
            Operator::Divide => "OpDivide",
            Operator::Modulus => "OpModulus",
            Operator::Power => "OperatorPower",
            Operator::Eq => "OpEQ",
            Operator::Ne => "OpNE",
            Operator::Lt => "OpLT",
            Operator::Le => "OpLE",
            Operator::Gt => "OpGT",
            Operator::Ge => "OpGE",
            Operator::Instanceof => "OperatorInstanceof",
            Operator::Matches => "OperatorMatches",
            Operator::Between => "OperatorBetween",
            Operator::Inc { .. } => "OpInc",
            Operator::Dec { .. } => "OpDec",
        },
        NodeKind::Not => "OperatorNot",
        NodeKind::Ternary => "Ternary",
        NodeKind::Elvis => "Elvis",
        NodeKind::Assign => "Assign",
        NodeKind::Compound => "CompoundExpression",
        NodeKind::Property { .. } => "PropertyOrFieldReference",
        NodeKind::Method { .. } => "MethodReference",
        NodeKind::Variable(_) => "VariableReference",
        NodeKind::Function(_) => "FunctionReference",
        NodeKind::Indexer { .. } => "Indexer",
        NodeKind::Selection { .. } => "Selection",
        NodeKind::Projection { .. } => "Projection",
        NodeKind::InlineList { .. } => "InlineList",
        NodeKind::InlineMap { .. } => "InlineMap",
        NodeKind::TypeReference { .. } => "TypeReference",
        NodeKind::QualifiedIdentifier => "QualifiedIdentifier",
        NodeKind::Identifier(_) => "Identifier",
        NodeKind::Constructor { .. } => "ConstructorReference",
        NodeKind::BeanReference(_) => "BeanReference",
    };
    format!("org.springframework.expression.spel.ast.{simple}")
}

// ------------------------------------------------------------------ properties

fn read_property(node: &Node, target: &Value, st: &mut State<'_>) -> SpelResult<Value> {
    let NodeKind::Property { null_safe, name } = &node.kind else {
        return eval(node, st);
    };
    if *null_safe && target.is_null() {
        return Ok(Value::Null);
    }
    read_named_property(name, target, node.start, st)
}

fn read_named_property(
    name: &str,
    target: &Value,
    pos: i32,
    st: &mut State<'_>,
) -> SpelResult<Value> {
    if st.fold {
        return Err(ExpressionException::new("not foldable"));
    }
    for acc in st.ctx.property_accessors() {
        if acc.can_read(st.ctx, target, name) {
            st.track()?;
            return acc.read(st.ctx, target, name);
        }
    }
    if let Some(v) = builtins::read_property(st.ctx, target, name) {
        st.track()?;
        return v;
    }
    if target.is_null() {
        return Err(eval_err(
            0,
            SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE_ON_NULL,
            vec![name.into()],
        ));
    }
    Err(eval_err(
        pos,
        SpelMessage::PROPERTY_OR_FIELD_NOT_READABLE,
        vec![name.into(), type_display_name(target).into()],
    ))
}

fn write_property(node: &Node, target: &Value, value: Value, st: &mut State<'_>) -> SpelResult<()> {
    let NodeKind::Property { null_safe, name } = &node.kind else {
        return Err(eval_err(
            node.start,
            SpelMessage::SETVALUE_NOT_SUPPORTED,
            vec![node_class_name(node).into()],
        ));
    };
    if target.is_null() {
        if *null_safe {
            return Ok(());
        }
        return Err(eval_err(
            node.start,
            SpelMessage::PROPERTY_OR_FIELD_NOT_WRITABLE_ON_NULL,
            vec![name.as_str().into()],
        ));
    }
    for acc in st.ctx.property_accessors() {
        if acc.can_write(st.ctx, target, name) {
            st.track()?;
            return acc.write(st.ctx, target, name, value);
        }
    }
    if let Value::Object(o) = target {
        if o.can_write_property(name) {
            let value = match o.property_type(name) {
                Some(ty) => st.convert(&value, &ty)?,
                None => value,
            };
            st.track()?;
            return o.write_property(name, value).map_err(|e| {
                if e.message_code().is_some() {
                    e
                } else {
                    eval_err(
                        node.start,
                        SpelMessage::EXCEPTION_DURING_PROPERTY_WRITE,
                        vec![name.as_str().into(), e.simple_message().into()],
                    )
                }
            });
        }
    }
    Err(eval_err(
        node.start,
        SpelMessage::PROPERTY_OR_FIELD_NOT_WRITABLE,
        vec![name.as_str().into(), type_display_name(target).into()],
    ))
}

fn is_writable_property(name: &str, target: &Value, st: &State<'_>) -> bool {
    if target.is_null() {
        return false;
    }
    if st
        .ctx
        .property_accessors()
        .iter()
        .any(|a| a.can_write(st.ctx, target, name))
    {
        return true;
    }
    matches!(target, Value::Object(o) if o.can_write_property(name))
}

// ------------------------------------------------------------------ methods & functions

fn invoke_method(
    node: &Node,
    null_safe: bool,
    name: &str,
    target: &Value,
    args: &[Value],
    st: &mut State<'_>,
) -> SpelResult<Value> {
    if st.fold {
        return Err(ExpressionException::new("not foldable"));
    }
    if target.is_null() {
        if null_safe {
            return Ok(Value::Null);
        }
        return Err(eval_err(
            node.start,
            SpelMessage::METHOD_CALL_ON_NULL_OBJECT_NOT_ALLOWED,
            vec![format_method(name, args).into()],
        ));
    }
    let result = builtins::invoke_method(st.ctx, target, name, args);
    match result {
        Some(r) => {
            st.track()?;
            r
        }
        None => Err(eval_err(
            node.start,
            SpelMessage::METHOD_NOT_FOUND,
            vec![
                format_method(name, args).into(),
                type_display_name(target).into(),
            ],
        )),
    }
}

fn eval_function(node: &Node, name: &str, st: &mut State<'_>) -> SpelResult<Value> {
    if st.fold {
        return Err(ExpressionException::new("not foldable"));
    }
    st.track()?;
    let Some(value) = st.ctx.lookup_variable(name) else {
        return Err(eval_err(
            node.start,
            SpelMessage::FUNCTION_NOT_DEFINED,
            vec![name.into()],
        ));
    };
    let Value::Function(f) = value else {
        return Err(eval_err(
            0,
            SpelMessage::FUNCTION_REFERENCE_CANNOT_BE_INVOKED,
            vec![name.into(), format!("class {}", value.class_name()).into()],
        ));
    };
    let mut args = Vec::with_capacity(node.children.len());
    for c in &node.children {
        args.push(eval(c, st)?);
    }
    st.track()?;
    call_function(&f, name, args, st).map_err(|e| reposition(e, node.start))
}

fn call_function(
    f: &crate::context::Function,
    name: &str,
    mut args: Vec<Value>,
    st: &mut State<'_>,
) -> SpelResult<Value> {
    let declared = f.params.len();
    let supplied = args.len();
    if f.method_handle && f.varargs {
        if supplied + 1 < declared {
            return Err(eval_err(
                0,
                SpelMessage::INCORRECT_NUMBER_OF_ARGUMENTS_TO_FUNCTION,
                vec![
                    name.into(),
                    Insert::from(supplied),
                    format!("{} or more", declared - 1).into(),
                ],
            ));
        }
    } else if !f.varargs && supplied != declared {
        return Err(eval_err(
            0,
            SpelMessage::INCORRECT_NUMBER_OF_ARGUMENTS_TO_FUNCTION,
            vec![name.into(), Insert::from(supplied), Insert::from(declared)],
        ));
    }
    if !f.is_static {
        return Err(eval_err(
            0,
            SpelMessage::FUNCTION_MUST_BE_STATIC,
            vec![format!("{}.{}", "function", f.name).into(), name.into()],
        ));
    }
    if f.varargs && declared > 0 && supplied + 1 >= declared {
        let vpos = declared - 1;
        for (i, a) in args.iter_mut().enumerate().take(vpos) {
            *a = st.convert(a, &f.params[i])?;
        }
        let array_type = f.params[vpos].clone();
        let component = array_type.component().unwrap_or_else(types::object);
        if supplied == declared {
            let arg = args[vpos].clone();
            let needs = !arg.is_null()
                && (!convert::is_assignable(&arg, &component)
                    || (matches!(arg, Value::Array(_))
                        && !convert::is_assignable(&arg, &array_type))
                    || matches!(arg, Value::List(_)));
            if needs {
                let to_array = matches!(arg, Value::Array(_) | Value::List(_))
                    || st.convert(&arg, &array_type).is_ok();
                args[vpos] = if to_array {
                    st.convert(&arg, &array_type)?
                } else {
                    st.convert(&arg, &component)?
                };
            }
            if !(matches!(args[vpos], Value::Array(_))
                && convert::is_assignable(&args[vpos], &array_type))
            {
                let single = args.pop().unwrap_or_default();
                args.push(Value::array(component, vec![single]));
            }
        } else {
            let rest: Vec<Value> = args.drain(vpos..).collect();
            let mut packed = Vec::with_capacity(rest.len());
            for a in &rest {
                packed.push(st.convert(a, &component)?);
            }
            args.push(Value::array(component, packed));
        }
    } else {
        for (i, a) in args.iter_mut().enumerate() {
            if let Some(p) = f.params.get(i) {
                *a = st.convert(a, p)?;
            }
        }
    }
    (f.body)(&args).map_err(|e| {
        if e.message_code().is_some() {
            e
        } else {
            eval_err(
                0,
                SpelMessage::EXCEPTION_DURING_FUNCTION_CALL,
                vec![name.into(), e.simple_message().into()],
            )
        }
    })
}

// ------------------------------------------------------------------ selection & projection

enum Source {
    Map(Map),
    Items(Vec<Value>, Option<JavaType>),
}

fn source_of(v: &Value) -> Option<Source> {
    Some(match v {
        Value::Map(m) => Source::Map(m.clone()),
        Value::List(l) => Source::Items(l.items(), None),
        Value::Array(a) => Source::Items(a.items(), Some(a.component().boxed())),
        Value::Object(o) => Source::Items(o.iterate()?, None),
        _ => return None,
    })
}

fn eval_selection(
    node: &Node,
    null_safe: bool,
    kind: SelectionKind,
    st: &mut State<'_>,
) -> SpelResult<Value> {
    let operand = st.active();
    if null_safe && operand.is_null() {
        return Ok(Value::Null);
    }
    let criteria = &node.children[0];
    let invalid = |v: &Value| {
        let name = if v.is_null() {
            "null".to_string()
        } else {
            v.class_name()
        };
        eval_err(
            node.start,
            SpelMessage::INVALID_TYPE_FOR_SELECTION,
            vec![name.into()],
        )
    };
    let Some(source) = source_of(&operand) else {
        return Err(invalid(&operand));
    };
    let test = |st: &mut State<'_>, element: Value| -> SpelResult<bool> {
        st.track()?;
        match st.with_scope(element, |st| eval(criteria, st))? {
            Value::Bool(b) => Ok(b),
            _ => Err(eval_err(
                criteria.start,
                SpelMessage::RESULT_OF_SELECTION_CRITERIA_IS_NOT_BOOLEAN,
                vec![],
            )),
        }
    };
    match source {
        Source::Map(m) => {
            st.track()?;
            let mut result = Vec::new();
            for (k, v) in m.entries() {
                if test(st, builtins::map_entry(k.clone(), v.clone()))? {
                    result.push((k, v));
                    if kind == SelectionKind::First {
                        break;
                    }
                }
            }
            if kind != SelectionKind::All && result.is_empty() {
                return Ok(Value::Null);
            }
            if kind == SelectionKind::Last {
                let last = result.pop();
                result = last.into_iter().collect();
            }
            Ok(Value::Map(Map::new(MapKind::HashMap, result)))
        }
        Source::Items(items, array_type) => {
            st.track()?;
            let mut result = Vec::new();
            for e in items {
                if test(st, e.clone())? {
                    if kind == SelectionKind::First {
                        return Ok(e);
                    }
                    result.push(e);
                }
            }
            match kind {
                SelectionKind::First => Ok(Value::Null),
                SelectionKind::Last => Ok(result.pop().unwrap_or_default()),
                SelectionKind::All => Ok(match array_type {
                    Some(t) => Value::array(t, result),
                    None => Value::list(result),
                }),
            }
        }
    }
}

fn eval_projection(node: &Node, null_safe: bool, st: &mut State<'_>) -> SpelResult<Value> {
    let operand = st.active();
    if null_safe && operand.is_null() {
        return Ok(Value::Null);
    }
    let expr = &node.children[0];
    let Some(source) = source_of(&operand) else {
        let name = if operand.is_null() {
            "null".to_string()
        } else {
            operand.class_name()
        };
        return Err(eval_err(
            node.start,
            SpelMessage::PROJECTION_NOT_SUPPORTED_ON_TYPE,
            vec![name.into()],
        ));
    };
    st.track()?;
    match source {
        Source::Map(m) => {
            let mut result = Vec::new();
            for (k, v) in m.entries() {
                let r = st.with_scope(builtins::map_entry(k, v), |st| eval(expr, st))?;
                st.track()?;
                result.push(r);
            }
            Ok(Value::list(result))
        }
        Source::Items(items, array_type) => {
            let mut result = Vec::new();
            for e in items {
                let r = st.with_scope(e, |st| eval(expr, st))?;
                st.track()?;
                result.push(r);
            }
            if array_type.is_none() {
                return Ok(Value::list(result));
            }
            Ok(Value::array(common_type(&result), result))
        }
    }
}

fn common_type(values: &[Value]) -> JavaType {
    let mut classes = values
        .iter()
        .filter(|v| !v.is_null())
        .map(Value::class_name);
    let Some(first) = classes.next() else {
        return types::object();
    };
    let rest: Vec<String> = classes.collect();
    if rest.iter().all(|c| *c == first) {
        return JavaType::class(&first);
    }
    if values.iter().all(|v| v.is_null() || v.is_number()) {
        return JavaType::class("java.lang.Number");
    }
    types::object()
}

// ------------------------------------------------------------------ constructors

fn create_instance(node: &Node, st: &mut State<'_>) -> SpelResult<Value> {
    if st.fold {
        return Err(ExpressionException::new("not foldable"));
    }
    let mut args = Vec::with_capacity(node.children.len().saturating_sub(1));
    for c in &node.children[1..] {
        args.push(eval(c, st)?);
    }
    let type_name = qualified_name(&node.children[0]);
    let arg_types = format_method("", &args);
    if !st.ctx.has_type_locator() {
        return Err(eval_err(
            node.start,
            SpelMessage::CONSTRUCTOR_NOT_FOUND,
            vec![type_name.into(), arg_types.into()],
        ));
    }
    let Some(entry) = st.ctx.find_type_entry(&type_name) else {
        return Err(eval_err(
            0,
            SpelMessage::TYPE_NOT_FOUND,
            vec![type_name.into()],
        ));
    };
    let Some(ctor) = entry.constructor.clone() else {
        return Err(eval_err(
            node.start,
            SpelMessage::CONSTRUCTOR_NOT_FOUND,
            vec![type_name.into(), arg_types.into()],
        ));
    };
    match ctor(&args) {
        None => Err(eval_err(
            node.start,
            SpelMessage::CONSTRUCTOR_NOT_FOUND,
            vec![type_name.into(), arg_types.into()],
        )),
        Some(Ok(v)) => Ok(v),
        Some(Err(_)) => Err(eval_err(
            node.start,
            SpelMessage::CONSTRUCTOR_INVOCATION_PROBLEM,
            vec![type_name.into(), arg_types.into()],
        )),
    }
}

fn create_array(
    node: &Node,
    dims: &[Option<Box<Node>>],
    has_initializer: bool,
    st: &mut State<'_>,
) -> SpelResult<Value> {
    if st.fold {
        return Err(ExpressionException::new("not foldable"));
    }
    let type_name = qualified_name(&node.children[0]);
    if !st.ctx.has_type_locator() {
        return Err(eval_err(
            node.start,
            SpelMessage::CONSTRUCTOR_NOT_FOUND,
            vec![format!("{type_name}[]").into(), "[]".into()],
        ));
    }
    let component = match convert::primitive_type(&type_name) {
        Some(p) => p,
        None => st.ctx.find_type(&type_name)?,
    };
    if !has_initializer {
        let mut sizes = Vec::with_capacity(dims.len());
        let mut total: i64 = 1;
        for d in dims {
            let Some(d) = d else {
                return Err(eval_err(
                    node.start,
                    SpelMessage::MISSING_ARRAY_DIMENSION,
                    vec![],
                ));
            };
            let v = eval(d, st)?;
            let size = convert::to_int(&v)?;
            if size < 0 {
                return Err(ExpressionException::new(format!(
                    "NegativeArraySizeException: {size}"
                )));
            }
            total = total.saturating_mul(i64::from(size));
            if total >= MAX_ARRAY_ELEMENTS {
                return Err(eval_err(
                    node.start,
                    SpelMessage::MAX_ARRAY_ELEMENTS_THRESHOLD_EXCEEDED,
                    vec![Insert::Int(MAX_ARRAY_ELEMENTS)],
                ));
            }
            sizes.push(size as usize);
        }
        return Ok(build_array(&component, &sizes));
    }
    if dims.len() > 1 {
        return Err(eval_err(
            node.start,
            SpelMessage::MULTIDIM_ARRAY_INITIALIZER_NOT_SUPPORTED,
            vec![],
        ));
    }
    let initializer = &node.children[1];
    if !matches!(initializer.kind, NodeKind::InlineList { .. }) {
        return Err(eval_err(
            initializer.start,
            SpelMessage::TYPE_CONVERSION_ERROR,
            vec!["java.util.Map".into(), format!("{type_name}[]").into()],
        ));
    }
    if let Some(Some(d)) = dims.first() {
        let v = eval(d, st)?;
        if convert::to_int(&v)? as usize != initializer.children.len() {
            return Err(eval_err(
                node.start,
                SpelMessage::INITIALIZER_LENGTH_INCORRECT,
                vec![],
            ));
        }
    }
    let mut items = Vec::with_capacity(initializer.children.len());
    for c in &initializer.children {
        let v = eval(c, st)?;
        items.push(st.convert(&v, &component)?);
    }
    Ok(Value::array(component, items))
}

fn build_array(component: &JavaType, sizes: &[usize]) -> Value {
    match sizes {
        [] => Value::Null,
        [n] => Value::array(component.clone(), vec![convert::default_for(component); *n]),
        [n, rest @ ..] => {
            let mut inner_type = component.clone();
            for _ in rest {
                inner_type = JavaType::array_of(&inner_type);
            }
            let items = (0..*n).map(|_| build_array(component, rest)).collect();
            Value::array(inner_type, items)
        }
    }
}

/// Spring `SpelExpression#getValue(.., Class)`: converts the result when a type is requested.
pub(crate) fn convert_result(
    ctx: &EvaluationContext,
    v: Value,
    target: Option<&JavaType>,
) -> SpelResult<Value> {
    match target {
        None => Ok(v),
        Some(t) if t.kind() == TypeKind::Primitive && v.is_null() => Ok(Value::Null),
        Some(t) => ctx.convert_value(&v, t),
    }
}
