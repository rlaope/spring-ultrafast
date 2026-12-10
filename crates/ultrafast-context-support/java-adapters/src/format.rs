//! MVC conversion for concrete translated Spring `Formatter<T>` beans.

use std::collections::BTreeMap;

use ultrafast_translate::runtime::{
    AppMetadata, ClassMetadata, Heap, JavaResult, MemberId, Origin, Value,
};
use ultrafast_translate::{Diagnostic, Kind};

const FORMATTER: &str = "org.springframework.format.Formatter";
const LOCALE: &str = "Ljava/util/Locale;";
const STRING: &str = "Ljava/lang/String;";

pub fn formatter_type(heap: &mut Heap) {
    heap.set_parents(
        FORMATTER,
        &[
            "org.springframework.format.Printer",
            "org.springframework.format.Parser",
        ],
    );
}

#[derive(Clone, Copy)]
pub struct FormatterPlan {
    pub target: &'static str,
    implementation: &'static str,
    parse: MemberId<'static>,
    print: MemberId<'static>,
}

impl FormatterPlan {
    /// Boot calls this for actual bean definitions, not for arbitrary application classes.
    /// Match the specialized methods, excluding compiler bridges and unrelated overloads.
    pub fn from_class(class: &ClassMetadata) -> Result<Option<Self>, String> {
        if !class.interfaces.contains(&FORMATTER) {
            return Ok(None);
        }
        let eligible = |modifiers| modifiers & (0x0001 | 0x0008 | 0x0040 | 0x0400) == 0x0001;
        let prefix = format!("({STRING}{LOCALE})");
        let mut plans = class.methods.iter().filter_map(|parse| {
            if parse.id.name != "parse" || !eligible(parse.modifiers) {
                return None;
            }
            let target = parse.id.descriptor.strip_prefix(&prefix)?;
            if !target.starts_with('L') || !target.ends_with(';') || target == "Ljava/lang/Object;"
            {
                return None;
            }
            let descriptor = format!("({target}{LOCALE}){STRING}");
            let print = class.methods.iter().find(|method| {
                method.id.name == "print"
                    && method.id.descriptor == descriptor
                    && eligible(method.modifiers)
            })?;
            Some(Self {
                target,
                implementation: class.name,
                parse: parse.id,
                print: print.id,
            })
        });
        let plan = plans
            .next()
            .filter(|_| plans.next().is_none())
            .ok_or_else(|| {
                located(
                    class.origin,
                    FORMATTER,
                    "requires one concrete matching print/parse pair declared on the bean",
                )
            })?;
        Ok(Some(plan))
    }
}

pub(crate) fn located(origin: Origin, symbol: &str, message: &str) -> String {
    let (file, line) = match origin {
        Origin::Source { file, line } => (file, line),
        Origin::Classpath { entry } => (entry, 1),
        Origin::Platform => ("<platform>", 1),
    };
    let diagnostic = Diagnostic {
        what: symbol.to_owned(),
        file: file.to_owned(),
        line,
        column: 1,
        kind: Some(Kind::Type),
        descriptor: None,
    };
    format!("{diagnostic}\n{message}")
}

/// Do not emit a Boot app that would silently ignore a servlet formatter.
pub fn require_mount(metadata: &AppMetadata) -> Result<(), String> {
    if metadata.boot_calls.is_empty()
        || metadata
            .classpath
            .iter()
            .any(|class| class.binary_name == "jakarta.servlet.Servlet")
    {
        return Ok(());
    }
    if let Some(class) = metadata.classes.iter().find(|class| {
        matches!(class.origin, Origin::Source { .. }) && class.interfaces.contains(&FORMATTER)
    }) {
        FormatterPlan::from_class(class)?;
        return Err(located(
            class.origin,
            FORMATTER,
            "translated Formatter bean without MVC conversion mount",
        ));
    }
    Ok(())
}

#[derive(Clone, Default)]
pub struct Formatters(BTreeMap<&'static str, (FormatterPlan, Value)>);

impl Formatters {
    pub fn roots(&self) -> impl Iterator<Item = Value> + '_ {
        self.0.values().map(|(_, bean)| *bean)
    }

    /// Bind the already-instantiated bean, preserving injected dependencies and identity.
    pub fn register(
        &mut self,
        heap: &mut Heap,
        plan: FormatterPlan,
        bean: Value,
    ) -> JavaResult<()> {
        if !heap.is_instance(bean, plan.implementation) || self.0.contains_key(plan.target) {
            return Err(heap.throw_with_message(
                "java.lang.IllegalArgumentException",
                "invalid or duplicate Formatter bean",
            ));
        }
        self.0.insert(plan.target, (plan, bean));
        Ok(())
    }

    pub fn has(&self, target: &str) -> bool {
        self.0.contains_key(target)
    }

    /// Returns `None` when no formatter exists. The original Java exception is
    /// returned for the binder to record as a type mismatch on the submitted field.
    pub fn parse(
        &self,
        heap: &mut Heap,
        target: &str,
        text: Value,
        locale: Value,
    ) -> Option<JavaResult> {
        let (plan, bean) = self.0.get(target)?;
        if text == Value::Null {
            return Some(Ok(Value::Null));
        }
        match super::has_text(heap, &[text]) {
            Ok(Value::Boolean(false)) => Some(Ok(Value::Null)),
            Ok(Value::Boolean(true)) => {
                Some(heap.app_invoke(plan.parse, Some(*bean), &[text, locale]))
            }
            Err(thrown) => Some(Err(thrown)),
            Ok(_) => Some(Err(heap.throw("java.lang.VerifyError"))),
        }
    }

    /// A typed null form field renders as empty text without invoking the printer.
    pub fn print(
        &self,
        heap: &mut Heap,
        target: &str,
        value: Value,
        locale: Value,
    ) -> Option<JavaResult> {
        let (plan, bean) = self.0.get(target)?;
        if value == Value::Null {
            return Some(Ok(heap.string(Vec::new())));
        }
        Some(heap.app_invoke(plan.print, Some(*bean), &[value, locale]))
    }
}

#[cfg(test)]
mod tests {
    use super::{FORMATTER, Origin, located};

    #[test]
    fn preflight_error_includes_the_symbol_and_prefilled_issue() {
        let diagnostic = located(
            Origin::Source {
                file: "app/ChoiceFormatter.java",
                line: 19,
            },
            FORMATTER,
            "requires the MVC conversion mount",
        );
        let mut lines = diagnostic.lines();
        assert_eq!(
            lines.next(),
            Some(
                "UF0001 unsupported org.springframework.format.Formatter at app/ChoiceFormatter.java:19"
            ),
        );
        let url = lines.next().unwrap();
        assert!(url.starts_with(
            "https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&"
        ));
        assert!(url.ends_with("&fqn=org.springframework.format.Formatter&uf-code=UF0001"));
        assert_eq!(lines.next(), Some("requires the MVC conversion mount"));
    }
}
