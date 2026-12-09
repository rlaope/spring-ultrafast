use super::{Emitter, Lower, add, id, kids, stmt::scope, ty};
use ultrafast_javac::hir::Node;

impl Emitter<'_, '_> {
    /// javac has already checked the flow-sensitive scope of each use. Reserve
    /// one Rust slot per attributed variable so bindings survive joins/negation.
    pub(super) fn pattern_slots(&mut self, node: &Node, output: &mut String) -> Lower<()> {
        if matches!(
            node.kind.as_str(),
            "CLASS" | "INTERFACE" | "ENUM" | "RECORD" | "LAMBDA_EXPRESSION"
        ) {
            return Ok(());
        }
        if node.kind == "BINDING_PATTERN" {
            let variable = self.required(node, "Variable")?;
            if !id(variable).is_some_and(|key| self.locals.contains_key(key)) {
                let local = self.local(variable)?;
                add(output, format_args!("let mut {local} = Value::Null;\n"));
            }
        }
        for child in &node.children {
            self.pattern_slots(&child.node, output)?;
        }
        Ok(())
    }

    fn binding_match(&mut self, node: &Node, value: &str) -> Lower {
        if node.kind != "BINDING_PATTERN" {
            return Err(self.unsupported(node, format!("{} pattern", node.kind)));
        }
        let var = self.required(node, "Variable")?;
        let local = id(var)
            .and_then(|key| self.locals.get(key))
            .ok_or_else(|| self.unsupported(node, "pattern binding outside a supported scope"))?;
        Ok(format!(
            "if h.is_instance({value},{:?}) {{ {local} = {value}; true }} else {{ false }}",
            ty(var)
        ))
    }

    pub(super) fn instance_pattern(&mut self, node: &Node, pattern: &Node) -> Lower {
        let expression = self.expr(self.required(node, "Expression")?)?;
        let matches = self.binding_match(pattern, "probe")?;
        Ok(format!(
            "{{ let probe = {expression}; Value::Boolean({matches}) }}"
        ))
    }

    pub(super) fn switch(&mut self, node: &Node) -> Lower {
        let expression = node.kind == "SWITCH_EXPRESSION";
        let selector = self.required(node, "Expression")?;
        let switch_type = ty(selector);
        let selector_expr = self.expr(selector)?;
        let choices = kids(node, "Cases").collect::<Vec<_>>();
        let destination = format!("'switch_{}", self.fresh());
        let mut body = format!("let selected = {selector_expr};\nlet start = {destination}: {{\n");
        let mut cases = String::new();
        let mut locals = String::new();
        let mut default = None;
        let mut can_match_null = false;
        let yield_type = self.yield_type.replace(ty(node).into());
        if !expression {
            self.yield_type = yield_type.clone();
        }
        for (index, choice) in choices.iter().enumerate() {
            let guard = choice.child("Guard");
            for label in kids(choice, "Labels") {
                let tests = match label.kind.as_str() {
                    "DEFAULT_CASE_LABEL" => {
                        default = Some(index);
                        continue;
                    }
                    "PATTERN_CASE_LABEL" => {
                        let pattern = self.required(label, "Pattern")?;
                        self.binding_match(pattern, "selected")?
                    }
                    "CONSTANT_CASE_LABEL" => {
                        let constant = self.required(label, "ConstantExpression")?;
                        let value = self.expr(constant)?;
                        match ty(constant) {
                            "<nulltype>" => {
                                can_match_null = true;
                                "selected == Value::Null".into()
                            }
                            "java.lang.String" => format!(
                                "{{ let key = {value}; h.string_units(selected).is_some_and(|units| Some(units) == h.string_units(key)) }}"
                            ),
                            "int" | "short" | "byte" | "char" => {
                                if !matches!(
                                    switch_type,
                                    "int"
                                        | "short"
                                        | "byte"
                                        | "char"
                                        | "java.lang.Integer"
                                        | "java.lang.Short"
                                        | "java.lang.Byte"
                                        | "java.lang.Character"
                                ) {
                                    return Err(self.unsupported(
                                        label,
                                        "integer case with a non-integral selector",
                                    ));
                                }
                                format!(
                                    "{{ let key = {value}; let unboxed = convert(h, selected, \"int\")?; integer(h, unboxed)? == integer(h, key)? }}"
                                )
                            }
                            _ if constant
                                .symbol
                                .as_ref()
                                .is_some_and(|s| s.kind == "ENUM_CONSTANT") =>
                            {
                                format!("{{ let key = {value}; selected == key }}")
                            }
                            _ => return Err(self.unsupported(label, "switch constant type")),
                        }
                    }
                    _ => {
                        return Err(self.unsupported(label, format!("switch label {}", label.kind)));
                    }
                };
                let guard = guard.map_or_else(|| Ok("true".into()), |g| self.condition_expr(g))?;
                add(
                    &mut body,
                    format_args!(
                        "if ({{ {tests} }}) && {guard} {{ break {destination} {index}; }}\n"
                    ),
                );
            }
            let arrow = choice
                .properties
                .get("CaseKind")
                .is_some_and(|kind| kind == "RULE");
            let arm = if arrow {
                let arm = self.required(choice, "Body")?;
                if expression && !matches!(arm.kind.as_str(), "BLOCK" | "THROW") {
                    let value = self.value_as(arm, ty(node))?;
                    scope(&format!("Ok(Flow::Yield({value}))"))
                } else {
                    self.stmt(arm, None)?
                }
            } else {
                let mut statements = String::new();
                for statement in kids(choice, "Statements").filter(|s| s.kind == "VARIABLE") {
                    let local = self.local(statement)?;
                    add(
                        &mut locals,
                        format_args!(
                            "let mut {local} = Value::default_for({:?});\n",
                            ty(statement)
                        ),
                    );
                }
                self.sequence(kids(choice, "Statements"), &mut statements)?;
                scope(&statements)
            };
            let compare = if arrow { "==" } else { "<=" };
            let next = if arrow {
                if expression {
                    "return Err(h.throw(\"java.lang.VerifyError\"));"
                } else {
                    "return Ok(Flow::Next);"
                }
            } else {
                "()"
            };
            let flow = if expression {
                "Flow::Yield(v) => return Ok(v), other => { let _ = other; return Err(h.throw(\"java.lang.VerifyError\")); }"
            } else {
                "Flow::Break(None) => return Ok(Flow::Next), other => return Ok(other)"
            };
            add(
                &mut cases,
                format_args!(
                    "if start {compare} {index} {{ match {arm}? {{ Flow::Next => {{ {next} }}, {flow} }} }}\n"
                ),
            );
        }
        self.yield_type = yield_type;
        if !crate::runtime::is_primitive(switch_type) {
            let null_check = "if selected == Value::Null { return Err(h.throw(\"java.lang.NullPointerException\")); }\n";
            if can_match_null {
                body.push_str(null_check);
            } else {
                let position = body
                    .find("let start =")
                    .ok_or_else(|| self.unsupported(node, "switch selector setup"))?;
                body.insert_str(position, null_check);
            }
        }
        let default = default.unwrap_or(choices.len());
        add(&mut body, format_args!("{default}\n}};\n{locals}{cases}"));
        if expression {
            Ok(format!(
                "((|h: &mut Heap| -> JavaResult {{ {body} Err(h.throw(\"java.lang.MatchException\")) }})(h)?)"
            ))
        } else {
            body.push_str("Ok(Flow::Next)");
            Ok(scope(&body))
        }
    }
}
