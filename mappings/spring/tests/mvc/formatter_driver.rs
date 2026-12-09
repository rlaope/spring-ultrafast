use ultrafast_generated::{
    new_host,
    runtime::{Heap, MemberId, Value},
};
use ultrafast_spring_adapters::format::{FormatterPlan, Formatters};

const PICK: &str = "LPick;";

fn string(heap: &mut Heap, text: &str) -> Value {
    heap.string(text.encode_utf16().collect())
}

fn output(heap: &Heap, value: Value) -> String {
    heap.string_units(value)
        .map_or_else(|| "null".into(), String::from_utf16_lossy)
}

fn main() {
    let mut host = new_host().unwrap();
    let formatter = host
        .metadata()
        .classes
        .iter()
        .find(|class| class.name == "FormatterProbe")
        .unwrap();
    let plan = FormatterPlan::from_class(formatter).unwrap().unwrap();
    assert_eq!(plan.target, PICK);
    let name = string(host.heap(), "cat");
    let stored = host
        .construct("Pick", "(Ljava/lang/String;)V", &[name])
        .unwrap();
    let bean = host
        .construct("FormatterProbe", "(LPick;)V", &[stored])
        .unwrap();
    let mut formatters = Formatters::default();
    formatters.register(host.heap(), plan, bean).unwrap();
    let alternate = host
        .invoke(
            MemberId {
                class: "FormatterProbe",
                name: "frenchCanadian",
                descriptor: "()Ljava/util/Locale;",
            },
            None,
            &[],
        )
        .unwrap();
    let english = ultrafast_jdk::locale::english(host.heap()).unwrap();
    for locale in [english, alternate] {
        for input in ["cat", "", "\u{2003}", "dog", " cat "] {
            let form = host.construct("ChoiceForm", "()V", &[]).unwrap();
            let text = string(host.heap(), input);
            match formatters.parse(host.heap(), PICK, text, locale).unwrap() {
                Ok(value) => {
                    host.invoke(
                        MemberId {
                            class: "ChoiceForm",
                            name: "setChoice",
                            descriptor: "(LPick;)V",
                        },
                        Some(form),
                        &[value],
                    )
                    .unwrap();
                    let choice = host
                        .invoke(
                            MemberId {
                                class: "ChoiceForm",
                                name: "getChoice",
                                descriptor: "()LPick;",
                            },
                            Some(form),
                            &[],
                        )
                        .unwrap();
                    let rendered = formatters
                        .print(host.heap(), PICK, choice, locale)
                        .unwrap()
                        .unwrap();
                    println!("{}:{}", stored == choice, output(host.heap(), rendered));
                }
                Err(thrown) => {
                    assert_eq!(
                        host.heap().class(thrown.0),
                        Some("java.text.ParseException")
                    );
                    let message = host.heap().throwable_message(thrown.0).unwrap();
                    println!("typeMismatch:{input}:{}", output(host.heap(), message));
                }
            }
        }
    }
}
