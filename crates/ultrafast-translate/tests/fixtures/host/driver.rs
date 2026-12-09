use ultrafast_generated::{
    new_host,
    runtime::{MemberId, Value},
};

fn id<'a>(class: &'a str, name: &'a str, descriptor: &'a str) -> MemberId<'a> {
    MemberId {
        class,
        name,
        descriptor,
    }
}

fn main() {
    let mut host = new_host().unwrap();
    let dependency = host.construct("Dependency", "()V", &[]).unwrap();
    let bean = host
        .construct("OverridingBean", "(LDependency;)V", &[dependency])
        .unwrap();
    let field = id("Bean", "value", "I");
    assert_eq!(host.read_field(field, Some(bean)).unwrap(), Value::Int(3));
    host.write_field(field, Some(bean), Value::Int(5)).unwrap();
    let count = id("Bean", "count", "I");
    assert_eq!(host.read_field(count, None).unwrap(), Value::Int(7));
    let arg = [Value::Int(2)];
    let Value::Int(virtual_result) = host
        .invoke(id("Calculator", "calculate", "(I)I"), Some(bean), &arg)
        .unwrap()
    else {
        panic!("not int")
    };
    let Value::Int(private_result) = host
        .invoke(id("Bean", "result", "(I)I"), Some(bean), &arg)
        .unwrap()
    else {
        panic!("not int")
    };
    let measurement = host
        .construct("Measurement", "(I)V", &[Value::Int(4)])
        .unwrap();
    let Value::Int(measured) = host
        .invoke(id("Measurement", "value", "()I"), Some(measurement), &[])
        .unwrap()
    else {
        panic!("not int")
    };
    host.write_field(
        count,
        None,
        Value::Int(virtual_result + private_result + measured),
    )
    .unwrap();
    let label = host
        .heap()
        .app_invoke(id("Bean", "label", "()Ljava/lang/String;"), Some(bean), &[])
        .unwrap();
    println!(
        "{}",
        String::from_utf16(host.heap().string_units(label).unwrap()).unwrap()
    );
    let failure = host
        .read_field(
            id("Bean", "failure", "Ljava/lang/RuntimeException;"),
            Some(bean),
        )
        .unwrap();
    let thrown = host
        .invoke(id("Bean", "fail", "()V"), Some(bean), &[])
        .unwrap_err();
    println!("{}", thrown.0 == failure);
    let Value::Int(result) = host.read_field(count, None).unwrap() else {
        panic!("not int")
    };
    println!("{result}");
    let error = host
        .invoke(id("Bean", "calculate", "(I)I"), Some(bean), &[])
        .unwrap_err();
    assert_eq!(host.heap().class(error.0), Some("java.lang.VerifyError"));
    let error = host.read_field(field, Some(Value::Null)).unwrap_err();
    assert_eq!(
        host.heap().class(error.0),
        Some("java.lang.NullPointerException")
    );
    let error = host
        .write_field(
            id("Bean", "dependency", "LDependency;"),
            Some(bean),
            Value::Null,
        )
        .unwrap_err();
    assert_eq!(
        host.heap().class(error.0),
        Some("java.lang.IllegalAccessError")
    );
}
