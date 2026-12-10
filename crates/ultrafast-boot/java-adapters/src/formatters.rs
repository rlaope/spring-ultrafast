//! One servlet conversion service over the original translated Formatter beans.
use std::collections::{BTreeMap, BTreeSet};
use ultrafast_spring_adapters::format::{FormatterPlan, Formatters};
use ultrafast_translate::runtime::{
    AppMetadata, ClassMetadata, Heap, JavaResult, Value, ViewFormat,
};

const STATE: &str = "ultrafast.mvc.Formatters#conversionService";

pub(super) struct Plan(Vec<(String, FormatterPlan)>);

impl Plan {
    pub fn new<'a>(
        metadata: &AppMetadata,
        classes: impl Iterator<Item = (&'a str, &'static ClassMetadata)>,
    ) -> Result<Self, String> {
        let mut targets = BTreeSet::new();
        let mut plans = Vec::new();
        for (name, class) in classes {
            let plan = FormatterPlan::from_class(class)?;
            if plan.is_none()
                && super::locale::inherits(metadata, class, "org.springframework.format.Formatter")
            {
                let ultrafast_translate::runtime::Origin::Source { file, line } = class.origin
                else {
                    continue;
                };
                return Err(ultrafast_boot::unsupported(
                    "UF0100",
                    "inherited translated Formatter shape",
                    file,
                    line,
                ));
            }
            if let Some(plan) = plan {
                if !targets.insert(plan.target) {
                    let ultrafast_translate::runtime::Origin::Source { file, line } = class.origin
                    else {
                        continue;
                    };
                    return Err(ultrafast_boot::unsupported(
                        "UF0100",
                        "duplicate translated Formatter target",
                        file,
                        line,
                    ));
                }
                plans.push((name.to_owned(), plan));
            }
        }
        Ok(Self(plans))
    }

    pub fn has(&self, descriptor: &str) -> bool {
        self.0.iter().any(|(_, p)| p.target == descriptor)
    }

    pub fn install(
        self,
        heap: &mut Heap,
        beans: &BTreeMap<String, Value>,
    ) -> JavaResult<Option<Value>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let mut formatters = Formatters::default();
        for (name, plan) in self.0 {
            formatters.register(heap, plan, beans[&name])?;
        }
        let reference = heap.object("ultrafast.mvc.Formatters", &[]);
        heap.set_native_traced(
            reference,
            State {
                formatters,
                locale: Value::Null,
            },
            |state, visit| {
                visit(state.locale);
                state.formatters.roots().for_each(visit);
            },
        )?;
        heap.set_static(STATE, reference);
        heap.set_view_format(ViewFormat { matches, print });
        Ok(Some(reference))
    }
}

struct State {
    formatters: Formatters,
    locale: Value,
}

fn state(heap: &mut Heap) -> JavaResult<&mut State> {
    let state = heap.get_static(STATE)?;
    heap.native_mut(state)
}

fn matches(heap: &mut Heap, descriptor: &str) -> bool {
    state(heap).is_ok_and(|state| state.formatters.has(descriptor))
}

fn print(heap: &mut Heap, descriptor: &str, value: Value) -> JavaResult {
    let State { formatters, locale } = state(heap)?;
    let (formatters, locale) = (formatters.clone(), *locale);
    formatters
        .print(heap, descriptor, value, locale)
        .unwrap_or_else(|| Err(heap.throw("java.lang.VerifyError")))
}

pub(super) fn parse(heap: &mut Heap, descriptor: &str, value: Value) -> JavaResult {
    let State { formatters, locale } = state(heap)?;
    let (formatters, locale) = (formatters.clone(), *locale);
    formatters
        .parse(heap, descriptor, value, locale)
        .unwrap_or_else(|| Err(heap.throw("java.lang.VerifyError")))
}

pub(super) fn set_locale(heap: &mut Heap, reference: Value, locale: Value) -> JavaResult<()> {
    heap.native_mut::<State>(reference)?.locale = locale;
    Ok(())
}
