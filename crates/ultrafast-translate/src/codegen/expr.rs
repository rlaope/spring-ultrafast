use super::{Emitter, Lower, add, flags, id, kids, sym, ty};
use crate::runtime::is_primitive;
use ultrafast_javac::hir::{Constant, Node, Symbol};

struct Place {
    setup: String,
    read: String,
    write: Option<String>,
    ty: String,
}

pub(super) fn qualifier_is_type(n: &Node) -> bool {
    sym(n).is_some_and(|s| {
        matches!(
            s.kind.as_str(),
            "CLASS" | "INTERFACE" | "ENUM" | "ANNOTATION_TYPE" | "RECORD" | "PACKAGE"
        )
    })
}
fn is_receiver(n: &Node) -> bool {
    n.kind == "IDENTIFIER" && matches!(n.name.as_deref(), Some("this" | "super"))
}
fn float(name: &str) -> bool {
    matches!(name, "float" | "double")
}
fn qualified_super(n: &Node) -> bool {
    n.kind == "MEMBER_SELECT" && n.name.as_deref() == Some("super")
}

impl Emitter<'_, '_> {
    pub(super) fn constant(&mut self, n: &Node, constant: &Constant) -> Lower {
        let value = &constant.value;
        Ok(match constant.kind.as_str() {
            "NULL" => "Value::Null".into(),
            "BOOLEAN" if matches!(value.as_str(), "true" | "false") => {
                format!("Value::Boolean({value})")
            }
            "STRING" => {
                let units = constant
                    .string_units()
                    .ok_or_else(|| self.unsupported(n, "invalid string constant"))?;
                format!("h.intern(&{units:?})")
            }
            "BYTE" => format!(
                "Value::Byte({:?})",
                value
                    .parse::<i8>()
                    .map_err(|_| self.unsupported(n, "invalid byte constant"))?
            ),
            "SHORT" => format!(
                "Value::Short({:?})",
                value
                    .parse::<i16>()
                    .map_err(|_| self.unsupported(n, "invalid short constant"))?
            ),
            "CHAR" => format!(
                "Value::Char({:?})",
                value
                    .parse::<u16>()
                    .map_err(|_| self.unsupported(n, "invalid UTF-16 constant"))?
            ),
            "INT" => format!(
                "Value::Int({:?})",
                value
                    .parse::<i32>()
                    .map_err(|_| self.unsupported(n, "invalid int constant"))?
            ),
            "LONG" => format!(
                "Value::Long({:?})",
                value
                    .parse::<i64>()
                    .map_err(|_| self.unsupported(n, "invalid long constant"))?
            ),
            _ => return Err(self.unsupported(n, format!("{} constant", constant.kind))),
        })
    }

    fn conversion(&self, n: &Node, target: &str) -> Lower<bool> {
        let source = ty(n);
        if float(source) || float(target) {
            return Err(self.unsupported(n, "floating-point lowering"));
        }
        if source == target || target == "void" {
            return Ok(false);
        }
        Ok(is_primitive(source) || is_primitive(target))
    }

    pub(super) fn value_as(&mut self, n: &Node, target: &str) -> Lower {
        let conversion = self.conversion(n, target)?;
        let value = self.expr(n)?;
        let primitive = match target {
            "java.lang.Boolean" => "boolean",
            "java.lang.Byte" => "byte",
            "java.lang.Short" => "short",
            "java.lang.Character" => "char",
            "java.lang.Integer" => "int",
            "java.lang.Long" => "long",
            _ => "",
        };
        let value = if !primitive.is_empty() && is_primitive(ty(n)) && primitive != ty(n) {
            format!("{{ let value = {value}; convert(h,value,{primitive:?})? }}")
        } else {
            value
        };
        let erased_type = super::generic::erased_storage(n);
        let guard = erased_type.as_deref().is_some_and(|stored| {
            stored != ty(n) && stored != target && target != "java.lang.Object" && target != "void"
        });
        Ok(if guard && is_primitive(target) && !is_primitive(ty(n)) {
            format!(
                "{{ let value = {value}; let value = adapt(h,value,{:?})?; convert(h,value,{target:?})? }}",
                ty(n)
            )
        } else if guard {
            format!("{{ let value = {value}; adapt(h,value,{target:?})? }}")
        } else if conversion {
            format!("{{ let value = {value}; convert(h,value,{target:?})? }}")
        } else {
            value
        })
    }

    pub(super) fn expr(&mut self, n: &Node) -> Lower {
        if float(ty(n)) {
            return Err(self.unsupported(n, "floating-point lowering"));
        }
        if let Some(constant) = &n.constant {
            let safe = n.kind != "MEMBER_SELECT"
                || n.child("Expression")
                    .is_some_and(|q| qualifier_is_type(q) || is_receiver(q));
            if safe {
                return self.constant(n, constant);
            }
        }
        Ok(match n.kind.as_str() {
            "PARENTHESIZED" => self.expr(self.required(n, "Expression")?)?,
            "IDENTIFIER" if is_receiver(n) => "this".into(),
            "MEMBER_SELECT" if n.name.as_deref() == Some("this") => {
                self.enclosing(n, ty(n), false)?
            }
            "MEMBER_SELECT" if n.name.as_deref() == Some("class") => {
                let target = self.required(n, "Expression")?;
                format!("h.class_object({:?})", ty(target))
            }
            "IDENTIFIER" | "MEMBER_SELECT" if id(n) == Some("java.lang.System#out") => {
                let side = self.qualifier_side_effect(n)?;
                format!("{{ {side} h.stdout() }}")
            }
            "MEMBER_SELECT"
                if n.name.as_deref() == Some("length")
                    && n.child("Expression").is_some_and(|a| ty(a).ends_with("[]")) =>
            {
                let recv = self.expr(self.required(n, "Expression")?)?;
                format!("{{ let array = {recv}; h.array_length(array)? }}")
            }
            "IDENTIFIER" | "MEMBER_SELECT" | "ARRAY_ACCESS" => {
                let place = self.place(n)?;
                format!("{{ {} {} }}", place.setup, place.read)
            }
            "ASSIGNMENT"
            | "PLUS_ASSIGNMENT"
            | "MINUS_ASSIGNMENT"
            | "MULTIPLY_ASSIGNMENT"
            | "DIVIDE_ASSIGNMENT"
            | "REMAINDER_ASSIGNMENT"
            | "LEFT_SHIFT_ASSIGNMENT"
            | "RIGHT_SHIFT_ASSIGNMENT"
            | "UNSIGNED_RIGHT_SHIFT_ASSIGNMENT"
            | "AND_ASSIGNMENT"
            | "OR_ASSIGNMENT"
            | "XOR_ASSIGNMENT" => {
                let a = self.required(n, "Variable")?;
                let b = self.required(n, "Expression")?;
                let place = self.place(a)?;
                let code = if n.kind == "ASSIGNMENT" {
                    let expr = self.value_as(b, &place.ty)?;
                    format!("let assigned = {expr};")
                } else {
                    let op = n.kind.trim_end_matches("_ASSIGNMENT");
                    let expr = self.expr(b)?;
                    let lhs = &place.read;
                    let target = &place.ty;
                    if op == "PLUS" && target == "java.lang.String" {
                        format!(
                            "let old = {lhs}; let mut units = java_string(h,old)?; let rhs = {expr}; units.extend(java_string(h,rhs)?); let assigned = h.string(units);"
                        )
                    } else {
                        if !is_primitive(target) || !is_primitive(ty(b)) {
                            return Err(self.unsupported(n, "boxed compound assignment"));
                        }
                        format!(
                            "let old = {lhs}; let rhs = {expr}; let next = binary(h,{op:?},old,rhs)?; let assigned = convert(h,next,{target:?})?;"
                        )
                    }
                };
                let write = place.write.ok_or_else(|| {
                    self.unsupported(a, "write to a mapped field without a setter")
                })?;
                format!("{{ {} {code} {write} assigned }}", place.setup)
            }
            "PREFIX_INCREMENT" | "POSTFIX_INCREMENT" | "PREFIX_DECREMENT" | "POSTFIX_DECREMENT" => {
                let place = self.place(self.required(n, "Expression")?)?;
                if !is_primitive(&place.ty) {
                    return Err(self.unsupported(n, "boxed increment"));
                }
                let op = if n.kind.ends_with("INCREMENT") {
                    "PLUS"
                } else {
                    "MINUS"
                };
                let result = if n.kind.starts_with("PREFIX") {
                    "assigned"
                } else {
                    "old"
                };
                let write = place.write.ok_or_else(|| {
                    self.unsupported(n, "increment of a mapped field without a setter")
                })?;
                format!(
                    "{{ {} let old = {}; let next = binary(h,{op:?},old,Value::Int(1))?; let assigned = convert(h,next,{:?})?; {write} {result} }}",
                    place.setup, place.read, place.ty
                )
            }
            "UNARY_PLUS" | "UNARY_MINUS" | "LOGICAL_COMPLEMENT" | "BITWISE_COMPLEMENT" => {
                let operand = self.required(n, "Expression")?;
                if !is_primitive(ty(operand)) {
                    return Err(self.unsupported(n, "boxed unary operand"));
                }
                let v = self.expr(operand)?;
                format!("{{ let value = {v}; unary(h,{:?},value)? }}", n.kind)
            }
            "CONDITIONAL_AND" | "CONDITIONAL_OR" => {
                let a = self.value_as(self.required(n, "LeftOperand")?, "boolean")?;
                let b = self.value_as(self.required(n, "RightOperand")?, "boolean")?;
                let flipped = if n.kind == "CONDITIONAL_AND" {
                    ("", false)
                } else {
                    ("!", true)
                };
                format!(
                    "{{ let lhs = {a}; if {}condition(h,lhs)? {{ {b} }} else {{ Value::Boolean({}) }} }}",
                    flipped.0, flipped.1
                )
            }
            "MULTIPLY"
            | "DIVIDE"
            | "REMAINDER"
            | "PLUS"
            | "MINUS"
            | "LEFT_SHIFT"
            | "RIGHT_SHIFT"
            | "UNSIGNED_RIGHT_SHIFT"
            | "LESS_THAN"
            | "GREATER_THAN"
            | "LESS_THAN_EQUAL"
            | "GREATER_THAN_EQUAL"
            | "EQUAL_TO"
            | "NOT_EQUAL_TO"
            | "AND"
            | "XOR"
            | "OR" => {
                let a = self.required(n, "LeftOperand")?;
                let b = self.required(n, "RightOperand")?;
                let left = self.expr(a)?;
                let right = self.expr(b)?;
                if n.kind == "PLUS" && ty(n) == "java.lang.String" {
                    format!(
                        "{{ let lhs = {left}; let mut units = java_string(h,lhs)?; let rhs = {right}; units.extend(java_string(h,rhs)?); h.string(units) }}"
                    )
                } else {
                    let is_equal = matches!(n.kind.as_str(), "EQUAL_TO" | "NOT_EQUAL_TO");
                    if if is_equal {
                        is_primitive(ty(a)) != is_primitive(ty(b))
                    } else {
                        !is_primitive(ty(a)) || !is_primitive(ty(b))
                    } {
                        return Err(self.unsupported(n, "boxed binary operand"));
                    }
                    format!(
                        "{{ let lhs = {left}; let rhs = {right}; binary(h,{:?},lhs,rhs)? }}",
                        n.kind
                    )
                }
            }
            "CONDITIONAL_EXPRESSION" => {
                let condition = self.value_as(self.required(n, "Condition")?, "boolean")?;
                let b = self.value_as(self.required(n, "TrueExpression")?, ty(n))?;
                let c = self.value_as(self.required(n, "FalseExpression")?, ty(n))?;
                format!("{{ let c = {condition}; if condition(h,c)? {{ {b} }} else {{ {c} }} }}")
            }
            "TYPE_CAST" => {
                let operand = self.required(n, "Expression")?;
                let v = self.value_as(operand, ty(n))?;
                if is_primitive(ty(n)) {
                    if !is_primitive(ty(operand))
                        && !matches!(
                            ty(operand),
                            "java.lang.Boolean"
                                | "java.lang.Byte"
                                | "java.lang.Short"
                                | "java.lang.Character"
                                | "java.lang.Integer"
                                | "java.lang.Long"
                        )
                    {
                        return Err(
                            self.unsupported(n, "casting a generic reference to a primitive")
                        );
                    }
                    v
                } else {
                    let target = self.required(n, "Type")?;
                    if target.kind == "INTERSECTION_TYPE" {
                        return Err(self.unsupported(n, "generic/intersection cast"));
                    }
                    format!(
                        "{{ let v = {v}; if v == Value::Null || h.is_instance(v,{:?}) {{ v }} else {{ return Err(h.throw(\"java.lang.ClassCastException\")); }} }}",
                        ty(n)
                    )
                }
            }
            "INSTANCE_OF" => {
                if let Some(pattern) = n.child("Pattern") {
                    return self.instance_pattern(n, pattern);
                }
                let t = self.required(n, "Type")?;
                let v = self.expr(self.required(n, "Expression")?)?;
                format!(
                    "{{ let v = {v}; Value::Boolean(h.is_instance(v,{:?})) }}",
                    ty(t)
                )
            }
            "LAMBDA_EXPRESSION" | "MEMBER_REFERENCE" => self.functional(n)?,
            "SWITCH_EXPRESSION" => self.switch(n)?,
            "NEW_ARRAY" => self.new_array(n)?,
            "METHOD_INVOCATION" => self.invocation(n)?,
            "NEW_CLASS" => {
                let symbol = sym(n).ok_or_else(|| self.unsupported(n, "unbound constructor"))?;
                let owner = symbol
                    .owner
                    .as_deref()
                    .ok_or_else(|| self.unsupported(n, "constructor without class"))?;
                let args = self.arguments(n, symbol)?;
                self.construct_nested(n, owner, &symbol.id, &args)?
            }
            _ => return Err(self.unsupported(n, format!("expression {}", n.kind))),
        })
    }

    fn qualifier_side_effect(&mut self, n: &Node) -> Lower {
        if let Some(qualifier) = n.child("Expression")
            && !qualifier_is_type(qualifier)
            && !is_receiver(qualifier)
        {
            return Ok(format!("let _ = {};", self.expr(qualifier)?));
        }
        Ok(String::new())
    }

    fn place(&mut self, n: &Node) -> Lower<Place> {
        if n.kind == "PARENTHESIZED" {
            return self.place(self.required(n, "Expression")?);
        }
        let target = ty(n).to_owned();
        if n.kind == "ARRAY_ACCESS" {
            let a = self.expr(self.required(n, "Expression")?)?;
            let index = self.value_as(self.required(n, "Index")?, "int")?;
            let recv = self.fresh();
            let off = self.fresh();
            return Ok(Place {
                setup: format!(
                    "let {recv} = {a}; let {off} = {index}; let {off} = integer(h,{off})?;"
                ),
                read: format!("h.array_get({recv},{off})?"),
                write: Some(format!("h.array_put({recv},{off},assigned)?;")),
                ty: target,
            });
        }
        let symbol = sym(n).ok_or_else(|| self.unsupported(n, "unbound storage"))?;
        let key = symbol.id.as_str();
        if let Some(local) = self.locals.get(key) {
            return Ok(Place {
                setup: String::new(),
                read: local.clone(),
                write: Some(format!("{local} = assigned;")),
                ty: target,
            });
        }
        if let Some(read) = self.captured_from_this(key) {
            return Ok(Place {
                setup: String::new(),
                read,
                write: None,
                ty: target,
            });
        }
        if self.cg.symbolic(n, symbol) && self.cg.registry.adapter(n, symbol).is_none() {
            // Visit the receiver and any later RHS even though this particular
            // access cannot be emitted. The unlinked key always blocks output.
            let setup = self.qualifier_side_effect(n)?;
            return Ok(Place {
                setup,
                read: "Value::Null".into(),
                write: Some(String::new()),
                ty: target,
            });
        }
        if let Some(mapping) = self.cg.registry.adapter(n, symbol) {
            let rust = &mapping.rust;
            let setter = mapping.write.as_deref();
            let (setup, read, write) = if mapping.is_static {
                (
                    self.qualifier_side_effect(n)?,
                    format!("{rust}(h)?"),
                    setter.map(|p| format!("{p}(h,assigned)?;")),
                )
            } else {
                let recv = self.fresh();
                let actual = n
                    .child("Expression")
                    .map_or_else(|| Ok("this".into()), |x| self.expr(x))?;
                let check = format!(
                    "if {recv} == Value::Null {{ return Err(h.throw(\"java.lang.NullPointerException\")); }}"
                );
                (
                    format!("let {recv} = {actual};"),
                    format!("{{ {check} {rust}(h,{recv})? }}"),
                    setter.map(|p| format!("{check} {p}(h,{recv},assigned)?;")),
                )
            };
            return Ok(Place {
                setup,
                read,
                write,
                ty: target,
            });
        }
        let Some(&(field, _)) = self
            .cg
            .members
            .get(key)
            .filter(|(m, _)| m.kind == "VARIABLE")
        else {
            return Err(self.unsupported(n, format!("field or out-of-scope local {key}")));
        };
        let owner = symbol.owner.as_deref().unwrap_or(self.class);
        if super::enum_class::static_field(field)
            || self
                .cg
                .classes
                .get(owner)
                .is_some_and(|c| c.node.kind == "INTERFACE")
        {
            let side = self.qualifier_side_effect(n)?;
            let (read, write) = if field.constant.is_some() {
                (format!("h.get_static({key:?})?"), String::new())
            } else {
                (
                    format!("{{ initialize(h,{owner:?})?; h.get_static({key:?})? }}"),
                    format!("initialize(h,{owner:?})?; h.set_static({key:?},assigned);"),
                )
            };
            return Ok(Place {
                setup: side,
                read,
                write: Some(write),
                ty: target,
            });
        }
        let recv = self.fresh();
        let actual = if let Some(expression) = n.child("Expression") {
            self.value_as(expression, owner)?
        } else {
            self.enclosing(n, owner, true)?
        };
        Ok(Place {
            setup: format!("let {recv} = {actual};"),
            read: format!("h.get({recv},{key:?})?"),
            write: Some(format!("h.put({recv},{key:?},assigned)?;")),
            ty: target,
        })
    }

    fn invocation(&mut self, n: &Node) -> Lower {
        let symbol = sym(n).ok_or_else(|| self.unsupported(n, "unbound invocation"))?;
        let key = symbol.id.as_str();
        let select = self.required(n, "MethodSelect")?;
        if self.cg.symbolic(n, symbol) && self.cg.registry.adapter(n, symbol).is_none() {
            // Check children normally; linkage, not a guessed dispatch mode,
            // is the reason that this call does not produce executable Rust.
            self.qualifier_side_effect(select)?;
            self.arguments(n, symbol)?;
            return Ok("Value::Null".into());
        }
        let member = self.cg.members.get(key).map(|&(m, _)| m);
        let enum_static = symbol
            .owner
            .as_deref()
            .and_then(|owner| self.cg.classes.get(owner))
            .is_some_and(|class| {
                class.node.kind == "ENUM" && matches!(symbol.name.as_str(), "values" | "valueOf")
            });
        let static_call = enum_static
            || member.is_some_and(|m| flags(m, "static"))
            || self
                .cg
                .registry
                .adapter(n, symbol)
                .is_some_and(|m| m.is_static);
        let ctor = symbol.kind == "CONSTRUCTOR";
        let mut direct = ctor || static_call || member.is_some_and(|m| flags(m, "private"));
        let mut side = String::new();
        let recv = if static_call {
            side = self.qualifier_side_effect(select)?;
            "Value::Null".into()
        } else if let Some(q) = select.child("Expression") {
            if q.name.as_deref() == Some("super") {
                if qualified_super(q) && !q.child("Expression").is_some_and(qualifier_is_type) {
                    return Err(self.unsupported(n, "qualified super without interface"));
                }
                direct = true;
                "this".into()
            } else {
                self.value_as(q, symbol.owner.as_deref().unwrap_or_else(|| ty(q)))?
            }
        } else if ctor {
            "this".into()
        } else if let Some(owner) = symbol.owner.as_deref() {
            self.enclosing(n, owner, true)?
        } else {
            return Err(self.unsupported(n, "implicit receiver without an owner"));
        };
        let args = self.arguments(n, symbol)?;
        let check = if direct && !static_call && !ctor {
            "if recv == Value::Null { return Err(h.throw(\"java.lang.NullPointerException\")); }"
        } else {
            ""
        };
        Ok(format!(
            "{{ {side} let recv = {recv}; let arguments = {args}; {check} call(h,recv,{key:?},&arguments,{})? }}",
            !direct
        ))
    }

    pub(super) fn arguments(&mut self, n: &Node, symbol: &Symbol) -> Lower {
        let signature = symbol
            .id
            .split_once('(')
            .and_then(|(_, sig)| sig.strip_suffix(')'))
            .ok_or_else(|| self.unsupported(n, "invalid attributed method signature"))?;
        let parameters = if signature.is_empty() {
            vec![]
        } else {
            signature.split(',').collect::<Vec<_>>()
        };
        let args = kids(n, "Arguments").collect::<Vec<_>>();
        let packed = parameters.last().and_then(|p| p.strip_suffix("[]"));
        let spread = args.len() != parameters.len()
            || packed.is_some_and(|component| {
                args.last().is_some_and(|arg| {
                    if ty(arg) == "<nulltype>" {
                        return false;
                    }
                    ty(arg).strip_suffix("[]").is_none_or(|actual| {
                        actual != component && (is_primitive(actual) || is_primitive(component))
                    })
                })
            });
        let mut output = String::from("[");
        let fixed = if spread {
            parameters.len().saturating_sub(1)
        } else {
            parameters.len()
        };
        if args.len() < fixed || spread && packed.is_none() {
            return Err(self.unsupported(n, format!("invocation arity {}", symbol.id)));
        }
        for (argument, param) in args.iter().zip(&parameters).take(fixed) {
            add(
                &mut output,
                format_args!("{},", self.value_as(argument, param)?),
            );
        }
        if spread && let Some(component) = packed {
            // The declaration descriptor is erased. For generic varargs, javac
            // exposes the instantiated array in the attributed method select.
            let component = n
                .child("MethodSelect")
                .and_then(|select| select.erased_type.as_deref())
                .and_then(|sig| sig.split_once(')'))
                .and_then(|(params, _)| params.rsplit(',').next())
                .map(|param| param.trim_start_matches('('))
                .and_then(|param| param.strip_suffix("[]"))
                .filter(|param| {
                    !param.contains(['<', '>', '?', '('])
                        && (param.contains('.') || param.len() > 1)
                })
                .unwrap_or(component);
            add(
                &mut output,
                format_args!(
                    "{{ let array = h.array({component:?},{})?;",
                    args.len() - fixed
                ),
            );
            for (index, arg) in args.iter().skip(fixed).enumerate() {
                let value = self.value_as(arg, component)?;
                add(
                    &mut output,
                    format_args!("let item = {value}; h.array_put(array,{index},item)?;"),
                );
            }
            output.push_str("array },");
        }
        output.push(']');
        Ok(output)
    }

    fn new_array(&mut self, n: &Node) -> Lower {
        let array = ty(n);
        let component = array
            .strip_suffix("[]")
            .ok_or_else(|| self.unsupported(n, "unbound array type"))?;
        let dimensions = kids(n, "Dimensions").collect::<Vec<_>>();
        if dimensions.is_empty() {
            let items = kids(n, "Initializers").collect::<Vec<_>>();
            let mut output = format!("{{ let array = h.array({component:?},{})?;", items.len());
            for (i, item) in items.into_iter().enumerate() {
                let v = self.value_as(item, component)?;
                add(
                    &mut output,
                    format_args!("let entry = {v}; h.array_put(array,{i},entry)?;"),
                );
            }
            output.push_str("array }");
            Ok(output)
        } else {
            let mut output = String::from("{ let dimensions: &[i32] = &[");
            for dimension in dimensions {
                let n = self.value_as(dimension, "int")?;
                add(
                    &mut output,
                    format_args!("{{ let n = {n}; integer(h,n)? }},"),
                );
            }
            add(
                &mut output,
                format_args!("]; multi_array(h,{array:?},dimensions)? }}"),
            );
            Ok(output)
        }
    }
}
