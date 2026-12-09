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
        let Some((&target, def)) = self.cg.classes.get_key_value(ty(n)) else {
            return Err(self.unsupported(n, "external functional interface"));
        };
        if def.node.kind != "INTERFACE" || def.node.child("ImplementsClause").is_some() {
            return Err(self.unsupported(n, "inherited functional interface"));
        }
        let types = super::generic::functional_types(n, def)
            .ok_or_else(|| self.unsupported(n, "unresolved functional interface type arguments"))?;
        let mut defaults = BTreeMap::new();
        let mut abstract_methods = Vec::new();
        for method in &def.methods {
            if flags(method, "static") || flags(method, "private") {
                continue;
            }
            let Some((_, sig)) = id(method).and_then(|id| id.split_once('#')) else {
                return Err(self.unsupported(n, "unbound functional method"));
            };
            if flags(method, "default") {
                defaults.insert(sig, id(method).unwrap_or_default());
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
        let concrete_result = super::generic::result(sam, &types);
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
            if params.len() != kids(sam, "Parameters").count() {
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
            if constructor || declaration.is_none() {
                return Err(self.unsupported(n, "external or constructor method reference"));
            }
            let declaration =
                declaration.ok_or_else(|| self.unsupported(n, "method reference declaration"))?;
            let static_call = flags(declaration, "static");
            let direct = static_call || flags(declaration, "private");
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
            let expected = kids(declaration, "Parameters").map(ty).collect::<Vec<_>>();
            let incoming = kids(sam, "Parameters")
                .map(|p| super::generic::parameter(p, &types))
                .collect::<Vec<_>>();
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
            let call = format!(
                "let receiver = {receiver}; let arguments = {arguments}; {check} let value = call(h,receiver,{key:?},&arguments,{})?;",
                !direct
            );
            let conversion = if result_type == "void" {
                "Ok(Value::Void)".to_owned()
            } else if result_type == method_return(declaration) {
                "Ok(value)".into()
            } else if matches!(result_type, "float" | "double")
                || matches!(method_return(declaration), "float" | "double")
            {
                return Err(self.unsupported(n, "floating-point method reference result"));
            } else {
                format!("adapt(h,value,{result_type:?})")
            };
            // Ensure the declaring class is a translated class, not a mapping stub.
            if !self.cg.classes.contains_key(owner) {
                return Err(self.unsupported(n, "untranslated referenced method owner"));
            }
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
}
