use super::{Emitter, Lower, add, kids, ty};
use ultrafast_javac::hir::Node;

pub(super) fn scope(body: &str) -> String {
    format!("(|h: &mut Heap| -> JavaResult<Flow> {{ {body} }})(h)")
}

impl Emitter<'_, '_> {
    pub(super) fn ctor_body(&mut self, body: &Node, parent: &str, class_number: usize) -> Lower {
        let mut items = kids(body, "Statements").peekable();
        let explicit = items
            .peek()
            .and_then(|s| s.child("Expression"))
            .filter(|n| n.kind == "METHOD_INVOCATION")
            .and_then(|n| n.child("MethodSelect"))
            .and_then(|n| n.name.as_deref())
            .filter(|name| matches!(*name, "this" | "super"));
        let setup = if explicit.is_some() {
            let item = items
                .next()
                .ok_or_else(|| self.unsupported(body, "missing constructor invocation"))?;
            let expr = self.required(item, "Expression")?;
            format!("let _ = {};", self.expr(expr)?)
        } else {
            if !self.cg.has_default_constructor(parent) {
                return Err(self.unsupported(body, "implicit superclass constructor"));
            }
            let key = format!("{parent}#<init>()");
            format!("call(h,this,{key:?},&[],false)?;")
        };
        let fields = if explicit == Some("this") {
            String::new()
        } else {
            format!("fields_{class_number}(h,this)?;")
        };
        let mut code = format!("{setup}{fields}\n");
        self.sequence(items, &mut code)?;
        Ok(scope(&code))
    }

    pub(super) fn sequence<'n>(
        &mut self,
        items: impl Iterator<Item = &'n Node>,
        code: &mut String,
    ) -> Lower<()> {
        let items = items.collect::<Vec<_>>();
        for item in &items {
            self.pattern_slots(item, code)?;
        }
        for child in items {
            if child.kind == "VARIABLE" {
                add(code, format_args!("{}\n", self.declare(child)?));
            } else {
                let stmt = self.stmt(child, None)?;
                add(
                    code,
                    format_args!("match {stmt}? {{ Flow::Next=>(), abrupt=>return Ok(abrupt) }}\n"),
                );
            }
        }
        code.push_str("Ok(Flow::Next)\n");
        Ok(())
    }

    fn declare(&mut self, n: &Node) -> Lower {
        let initial = n.child("Initializer").map_or_else(
            || Ok(format!("Value::default_for({:?})", ty(n))),
            |e| self.value_as(e, ty(n)),
        )?;
        if let Some(local) = super::id(n).and_then(|key| self.locals.get(key)) {
            Ok(format!("{local} = {initial};"))
        } else {
            let local = self.local(n)?;
            Ok(format!("let mut {local} = {initial};"))
        }
    }

    pub(super) fn condition_expr(&mut self, node: &Node) -> Lower {
        let value = self.value_as(node, "boolean")?;
        Ok(format!("{{ let c = {value}; condition(h,c)? }}"))
    }

    pub(super) fn stmt(&mut self, n: &Node, label: Option<&str>) -> Lower {
        Ok(match n.kind.as_str() {
            "BLOCK" => {
                let mut body = String::new();
                self.sequence(kids(n, "Statements"), &mut body)?;
                scope(&body)
            }
            "EMPTY_STATEMENT" | "CLASS" | "RECORD" | "ENUM" | "INTERFACE" => {
                "Ok::<Flow,Thrown>(Flow::Next)".into()
            }
            "EXPRESSION_STATEMENT" => {
                let expr = self.expr(self.required(n, "Expression")?)?;
                scope(&format!("let _ = {expr}; Ok(Flow::Next)"))
            }
            "RETURN" => {
                let target = self.ret.clone();
                let result = n
                    .child("Expression")
                    .map_or_else(|| Ok("Value::Void".into()), |e| self.value_as(e, &target))?;
                scope(&format!("Ok(Flow::Return({result}))"))
            }
            "THROW" => {
                let expr = self.expr(self.required(n, "Expression")?)?;
                scope(&format!(
                    "let ex = {expr}; Err(if ex == Value::Null {{ h.throw(\"java.lang.NullPointerException\") }} else {{ Thrown(ex) }})"
                ))
            }
            "IF" => {
                let condition = self.condition_expr(self.required(n, "Condition")?)?;
                let yes = self.stmt(self.required(n, "ThenStatement")?, None)?;
                let no = n
                    .child("ElseStatement")
                    .map_or_else(|| Ok("Ok(Flow::Next)".into()), |s| self.stmt(s, None))?;
                scope(&format!("if {condition} {{ {yes} }} else {{ {no} }}"))
            }
            "BREAK" | "CONTINUE" => {
                let target = n.name.as_deref();
                let kind = if n.kind == "BREAK" {
                    "Break"
                } else {
                    "Continue"
                };
                format!("Ok::<Flow,Thrown>(Flow::{kind}({target:?}))")
            }
            "LABELED_STATEMENT" => {
                let name = n
                    .name
                    .as_deref()
                    .ok_or_else(|| self.unsupported(n, "missing label"))?;
                let inner = self.required(n, "Statement")?;
                let body = self.stmt(inner, Some(name))?;
                scope(&format!(
                    "match {body}? {{ Flow::Break(Some({name:?}))=>Ok(Flow::Next), other=>Ok(other) }}"
                ))
            }
            "WHILE_LOOP" | "DO_WHILE_LOOP" | "FOR_LOOP" | "ENHANCED_FOR_LOOP" => {
                self.loop_stmt(n, label)?
            }
            "SWITCH" => self.switch(n)?,
            "YIELD" => {
                let target = self
                    .yield_type
                    .clone()
                    .ok_or_else(|| self.unsupported(n, "yield without a switch expression"))?;
                let value = self.value_as(self.required(n, "Value")?, &target)?;
                scope(&format!("Ok(Flow::Yield({value}))"))
            }
            "TRY" => self.try_stmt(n)?,
            "SYNCHRONIZED" => {
                let monitor = self.expr(self.required(n, "Expression")?)?;
                let block = self.stmt(self.required(n, "Block")?, None)?;
                scope(&format!(
                    "let monitor = {monitor}; h.monitor(monitor,|h| {block})"
                ))
            }
            _ => return Err(self.unsupported(n, format!("statement {}", n.kind))),
        })
    }

    fn loop_stmt(&mut self, n: &Node, label: Option<&str>) -> Lower {
        let mut before = String::new();
        for init in kids(n, "Initializer") {
            if init.kind == "VARIABLE" {
                add(&mut before, format_args!("{}\n", self.declare(init)?));
            } else {
                let stmt = self.stmt(init, None)?;
                add(&mut before, format_args!("let _ = {stmt}?;\n"));
            }
        }
        let condition = n
            .child("Condition")
            .map_or_else(|| Ok("true".into()), |c| self.condition_expr(c))?;
        let mut step = String::new();
        for update in kids(n, "Update") {
            let update = self.stmt(update, None)?;
            add(&mut step, format_args!("let _ = {update}?;\n"));
        }
        let mut iteration = String::new();
        let mut check = format!("if !{condition} {{ break; }}");
        if n.kind == "ENHANCED_FOR_LOOP" {
            let source = self.required(n, "Expression")?;
            let input = self.expr(source)?;
            let var = self.required(n, "Variable")?;
            let local = self.local(var)?;
            let target = ty(var);
            if ty(source).ends_with("[]") {
                add(
                    &mut before,
                    format_args!(
                        "let arr = {input}; let len = h.array_length(arr)?; let len = integer(h,len)?; let mut index = 0;"
                    ),
                );
                check = "if index == len { break; }".into();
                add(
                    &mut iteration,
                    format_args!(
                        "let item = h.array_get(arr,index)?; let mut {local} = convert(h,item,{target:?})?;"
                    ),
                );
                step.push_str("index += 1;");
            } else {
                add(
                    &mut before,
                    format_args!(
                        r#"let input = {input}; let iterator = call(h,input,"java.lang.Iterable#iterator()",&[],true)?;"#
                    ),
                );
                check = r#"let next = call(h,iterator,"java.util.Iterator#hasNext()",&[],true)?; if !condition(h,next)? { break; }"#.into();
                add(
                    &mut iteration,
                    format_args!(
                        r#"let item = call(h,iterator,"java.util.Iterator#next()",&[],true)?; let mut {local} = adapt(h,item,{target:?})?;"#
                    ),
                );
            }
        }
        let stmt = self.stmt(self.required(n, "Statement")?, None)?;
        if n.kind == "DO_WHILE_LOOP" {
            step.push_str(&check);
            check.clear();
        }
        Ok(scope(&format!(
            "{before}\nloop {{ {check} {iteration} match {stmt}? {{ Flow::Next=>(), Flow::Break(t) if t.is_none() || t == {label:?} => break, Flow::Continue(t) if t.is_none() || t == {label:?} => (), other=>return Ok(other) }} {step} }}\nOk(Flow::Next)"
        )))
    }

    fn try_stmt(&mut self, n: &Node) -> Lower {
        let mut resources = Vec::new();
        for resource in kids(n, "Resources") {
            if resource.kind == "VARIABLE" {
                let statement = self.declare(resource)?;
                let key = super::id(resource)
                    .ok_or_else(|| self.unsupported(resource, "unbound resource"))?;
                resources.push((statement, self.locals[key].clone()));
            } else {
                let expression = self.expr(resource)?;
                let local = self.fresh();
                resources.push((format!("let {local} = {expression};"), local));
            }
        }
        let mut trial = self.stmt(self.required(n, "Block")?, None)?;
        for (statement, local) in resources.into_iter().rev() {
            trial = scope(&format!("{statement} with_resource(h,{local},|h| {trial})"));
        }
        let mut result = format!("let previous = {trial};\n");
        for catch in kids(n, "Catches") {
            let param = self.required(catch, "Parameter")?;
            let catch_type = self.required(param, "Type")?;
            let types = if catch_type.kind == "UNION_TYPE" {
                kids(catch_type, "TypeAlternatives")
                    .map(ty)
                    .collect::<Vec<_>>()
            } else {
                vec![ty(catch_type)]
            };
            let local = self.local(param)?;
            let body = self.stmt(self.required(catch, "Block")?, None)?;
            let accepts = types
                .iter()
                .map(|ty| format!("h.is_instance(ex,{ty:?})"))
                .collect::<Vec<_>>()
                .join(" || ");
            // Nest all of the handlers under the *original* error. Exceptions
            // thrown by one handler never enter a later handler of the same try.
            if !result.contains("match previous") {
                result.push_str("let previous = match previous {\n");
            }
            add(
                &mut result,
                format_args!(
                    "Err(Thrown(ex)) if {accepts} => {{ let mut {local} = ex; {body} }},\n"
                ),
            );
        }
        if n.child("Catches").is_some() {
            result.push_str("other=>other, };\n");
        }
        if let Some(finally) = n.child("FinallyBlock") {
            let body = self.stmt(finally, None)?;
            add(
                &mut result,
                format_args!("match {body} {{ Ok(Flow::Next)=>previous, result=>result }}"),
            );
        } else {
            result.push_str("previous");
        }
        Ok(scope(&result))
    }
}
