use ultrafast_boot_host::validation;
use ultrafast_translate::runtime::{AppMetadata, Heap, JavaResult, Value};

pub fn setup(heap: &mut Heap) {
    heap.set_parents("oracle.ValidationOracle", &["java.lang.Object"]);
}

pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    ultrafast_boot_host::validation::preflight(metadata)
}

pub fn report(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [bean, groups] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let Value::Int(length) = heap.array_length(groups)? else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let mut types = Vec::new();
    for i in 0..length {
        let group = heap.array_get(groups, i)?;
        let Some(class) = heap.represented_class(group) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        types.push(class.to_owned());
    }
    let groups: Vec<_> = types.iter().map(String::as_str).collect();
    let mut violations: Vec<_> = validation::validate(heap, bean, &groups, &|_| None)?
        .into_iter()
        .map(|violation| format!("{}={}", violation.path, violation.message))
        .collect();
    violations.sort();
    Ok(heap.string(
        format!("[{}]", violations.join("|"))
            .encode_utf16()
            .collect(),
    ))
}
