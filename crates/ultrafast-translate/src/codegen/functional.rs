use super::{
    Emitter, Lower, add, expr::qualifier_is_type, flags, id, kids, method_return, sym, ty,
};
use std::collections::{BTreeMap, BTreeSet};
use ultrafast_javac::hir::Node;

pub(super) struct Closure<'a> {
    pub class: String,
    pub function: String,
    pub method: &'a str,
    pub source: String,
    pub defaults: BTreeMap<&'a str, &'a str>,
}

impl<'a> Emitter<'a, '_> {
    pub(super) fn functional(&mut self, n: &Node) -> Lower {
        let target = ty(n);
        let mut defaults = BTreeMap::new();
        let (method, parameters, concrete_result) = if let Some(def) = self.cg.classes.get(target) {
            if def.node.kind != "INTERFACE" || def.node.child("ImplementsClause").is_some() {
                return Err(self.unsupported(n, "inherited functional interface"));
            }
            let types = super::generic::functional_types(n, def).ok_or_else(|| {
                self.unsupported(n, "unresolved functional interface type arguments")
            })?;
            let mut abstract_methods = Vec::new();
            for method in &def.methods {
                if flags(method, "static") || flags(method, "private") {
                    continue;
                }
                let (key, sig) = id(method)
                    .and_then(|key| key.split_once('#').map(|(_, sig)| (key, sig)))
                    .ok_or_else(|| self.unsupported(n, "unbound functional method"))?;
                if flags(method, "default") {
                    defaults.insert(sig, key);
                } else if !matches!(
                    sig,
                    "equals(java.lang.Object)" | "hashCode()" | "toString()"
                ) {
                    abstract_methods.push((*method, sig));
                }
            }
            let [(sam, method)] = abstract_methods.as_slice() else {
                return Err(self.unsupported(n, "functional interface without one abstract method"));
            };
            if sam.child("TypeParameters").is_some() {
                return Err(self.unsupported(n, "generic functional method"));
            }
            (
                *method,
                kids(sam, "Parameters")
                    .map(|p| super::generic::parameter(p, &types))
                    .collect::<Vec<_>>(),
                super::generic::result(sam, &types),
            )
        } else {
            let key = crate::Key {
                kind: crate::Kind::Type,
                symbol: target.into(),
                descriptor: None,
            };
            if self.cg.unlinked.contains(&key) {
                // The target interface is already a hard linkage error. Its
                // children still go through lowering so a missing jar adapter
                // cannot hide a Java construct in a callback body.
                self.validate_symbolic_function(n)?;
                return Ok("Value::Null".into());
            }
            let sam = self
                .cg
                .registry
                .get(&key)
                .and_then(|mapping| mapping.sam.as_ref())
                .ok_or_else(|| {
                    crate::Diagnostic::external(
                        n,
                        self.file,
                        crate::Kind::Type,
                        format!("{target} (functional interface adapter not registered)"),
                    )
                })?;
            let arguments = type_arguments(n.ty.as_deref().unwrap_or(target));
            let resolve = |ty: &str| -> Lower<String> {
                if let Some(position) = ty.strip_prefix('$') {
                    let position = position.parse::<usize>().map_err(|_| {
                        self.unsupported(n, "invalid functional type argument slot")
                    })?;
                    let binding = arguments
                        .get(position)
                        .ok_or_else(|| self.unsupported(n, "missing functional type argument"))?;
                    if binding.contains('?') {
                        return Err(self.unsupported(n, "wildcard functional target"));
                    }
                    Ok(binding.split('<').next().unwrap_or(binding).into())
                } else {
                    Ok(ty.into())
                }
            };
            (
                sam.method.as_str(),
                sam.parameters
                    .iter()
                    .map(|p| resolve(p))
                    .collect::<Lower<Vec<_>>>()?,
                resolve(&sam.result)?,
            )
        };
        let result_type = concrete_result.as_str();
        let seq = self.fresh();
        let class = format!("{}::<lambda-{seq}>", self.class);
        let function = format!("closure_{}_{seq}", self.class_number);
        let mut captures = vec!["this".to_owned()];
        let mut setup = String::from("let this = h.get(object,\"$0\")?;\n");
        let mut evaluate = String::new();
        let body = if n.kind == "LAMBDA_EXPRESSION" {
            let body = self.required(n, "Body")?;
            let params = kids(n, "Parameters").collect::<Vec<_>>();
            if params.len() != parameters.len() {
                return Err(self.unsupported(n, "lambda parameter count"));
            }
            let seen: BTreeSet<_> = body.walk().filter(|n| n.reference).filter_map(id).collect();
            let outer = self.locals.clone();
            let return_type = std::mem::replace(&mut self.ret, result_type.into());
            for (key, local) in &outer {
                if seen.contains(key.as_str()) {
                    let field = format!("${}", captures.len());
                    add(
                        &mut setup,
                        format_args!("let mut {local} = h.get(object,{field:?})?;\n"),
                    );
                    captures.push(local.clone());
                }
            }
            for (i, param) in params.into_iter().enumerate() {
                let local = self.local(param)?;
                add(
                    &mut setup,
                    format_args!("let mut {local} = adapt(h,args[{i}],{:?})?;\n", ty(param)),
                );
            }
            let value = if body.kind == "BLOCK" {
                let block = self.stmt(body, None)?;
                format!(
                    "match {block}? {{ Flow::Return(v)=>Ok(v), Flow::Next=>Ok(Value::Void), _=>Err(h.throw(\"java.lang.VerifyError\")) }}"
                )
            } else if result_type == "void" {
                let expr = self.expr(body)?;
                format!("let _ = {expr}; Ok(Value::Void)")
            } else {
                format!("Ok({})", self.value_as(body, result_type)?)
            };
            self.locals = outer;
            self.ret = return_type;
            value
        } else {
            let binding = sym(n).ok_or_else(|| self.unsupported(n, "unbound method reference"))?;
            let owner = binding
                .owner
                .as_deref()
                .ok_or_else(|| self.unsupported(n, "method reference without owner"))?;
            let qualifier = self.required(n, "QualifierExpression")?;
            let declaration = self
                .cg
                .members
                .get(binding.id.as_str())
                .map(|&(method, _)| method);
            let constructor = binding.kind == "CONSTRUCTOR";
            if self.cg.symbolic(n, binding) {
                if !qualifier_is_type(qualifier) {
                    self.expr(qualifier)?;
                }
                return Ok("Value::Null".into());
            }
            let mapped = self.cg.registry.adapter(n, binding);
            let static_call = constructor
                || declaration.is_some_and(|m| flags(m, "static"))
                || mapped.is_some_and(|m| m.is_static);
            let direct = static_call || declaration.is_some_and(|m| flags(m, "private"));
            let receiver_is_type = qualifier_is_type(qualifier);
            let key = binding.id.as_str();
            let mut offset = 0;
            let receiver = if static_call {
                "Value::Null".into()
            } else if receiver_is_type {
                offset = 1;
                format!("adapt(h,args[0],{owner:?})?")
            } else {
                if qualifier.name.as_deref() == Some("super") {
                    return Err(self.unsupported(n, "super method reference"));
                }
                let expr = self.expr(qualifier)?;
                evaluate = format!(
                    "let bound_receiver = {expr}; if bound_receiver == Value::Null {{ return Err(h.throw(\"java.lang.NullPointerException\")); }}"
                );
                let field = format!("${}", captures.len());
                captures.push("bound_receiver".into());
                format!("h.get(object,{field:?})?")
            };
            let (_, signature) = key
                .split_once('(')
                .ok_or_else(|| self.unsupported(n, "method reference signature"))?;
            let signature = signature
                .strip_suffix(')')
                .ok_or_else(|| self.unsupported(n, "method reference signature"))?;
            let expected = if signature.is_empty() {
                Vec::new()
            } else {
                signature.split(',').collect::<Vec<_>>()
            };
            let incoming = parameters;
            if incoming.len() != expected.len() + offset {
                return Err(self.unsupported(n, "method reference adapter arity"));
            }
            let mut arguments = String::from("[");
            for (i, (input, target)) in incoming.into_iter().skip(offset).zip(expected).enumerate()
            {
                let x = i + offset;
                if input == target {
                    add(
                        &mut arguments,
                        format_args!("adapt(h,args[{x}],{input:?})?,"),
                    );
                } else if matches!(input.as_str(), "float" | "double")
                    || matches!(target, "float" | "double")
                {
                    return Err(self.unsupported(n, "floating-point method reference adapter"));
                } else {
                    add(
                        &mut arguments,
                        format_args!(
                            "{{ let value = adapt(h,args[{x}],{input:?})?; adapt(h,value,{target:?})? }},"
                        ),
                    );
                }
            }
            arguments.push(']');
            let check = if direct && !static_call {
                "if receiver == Value::Null { return Err(h.throw(\"java.lang.NullPointerException\")); }"
            } else {
                ""
            };
            let call = if constructor {
                let construct = self.construct_nested(n, owner, key, &arguments)?;
                format!("let value = {construct};")
            } else {
                format!(
                    "let receiver = {receiver}; let arguments = {arguments}; {check} let value = call(h,receiver,{key:?},&arguments,{})?;",
                    !direct
                )
            };
            let conversion = if result_type == "void" {
                "Ok(Value::Void)".to_owned()
            } else if declaration.is_some_and(|m| result_type == method_return(m)) {
                "Ok(value)".into()
            } else if matches!(result_type, "float" | "double")
                || declaration.is_some_and(|m| matches!(method_return(m), "float" | "double"))
            {
                return Err(self.unsupported(n, "floating-point method reference result"));
            } else {
                format!("adapt(h,value,{result_type:?})")
            };
            format!("{call} {conversion}")
        };
        let source = format!(
            "fn {function}(h:&mut Heap, object:Value,args:&[Value])->JavaResult {{\n{setup}{body}\n}}\n"
        );
        let mut init = format!(
            "{{ {evaluate} h.set_parents({class:?},&[{target:?}]); let closure = h.object({class:?},&["
        );
        for i in 0..captures.len() {
            add(
                &mut init,
                format_args!("runtime::Field::new(\"${i}\",\"java.lang.Object\"),"),
            );
        }
        init.push_str("]);");
        for (i, value) in captures.iter().enumerate() {
            add(&mut init, format_args!("h.put(closure,\"${i}\",{value})?;"));
        }
        init.push_str("closure }");
        self.closures.push(Closure {
            class,
            function,
            method,
            source,
            defaults,
        });
        Ok(init)
    }

    fn validate_symbolic_function(&mut self, n: &Node) -> Lower<()> {
        if n.kind == "MEMBER_REFERENCE" {
            let q = self.required(n, "QualifierExpression")?;
            if !qualifier_is_type(q) {
                self.expr(q)?;
            }
            return Ok(());
        }
        let body = self.required(n, "Body")?;
        let outer = self.locals.clone();
        let ret = std::mem::replace(&mut self.ret, "void".into());
        let result = (|| -> Lower<()> {
            for parameter in kids(n, "Parameters") {
                self.local(parameter)?;
            }
            if body.kind == "BLOCK" {
                self.stmt(body, None)?;
            } else {
                self.expr(body)?;
            }
            Ok(())
        })();
        self.locals = outer;
        self.ret = ret;
        result
    }
}

fn type_arguments(target: &str) -> Vec<&str> {
    let Some((_, args)) = target.split_once('<') else {
        return Vec::new();
    };
    let Some(args) = args.strip_suffix('>') else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    for (i, ch) in args.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(args[start..i].trim());
                start = i + 1;
            }
            _ => (),
        }
    }
    parts.push(args[start..].trim());
    parts
}
