use ultrafast_generated::{
    new_host,
    runtime::{Heap, JavaResult, MemberId, Proceed, Value},
};

fn id<'a>(class: &'a str, name: &'a str, descriptor: &'a str) -> MemberId<'a> {
    MemberId {
        class,
        name,
        descriptor,
    }
}

fn repository(
    heap: &mut Heap,
    method: MemberId<'static>,
    receiver: Value,
    args: &[Value],
) -> JavaResult {
    assert_eq!(method, id("Store", "find", "(I)I"));
    assert_eq!(heap.class(receiver), Some("AdapterStore"));
    let [Value::Int(key)] = args else {
        panic!("invalid repository invocation")
    };
    Ok(Value::Int(key * 3))
}

fn repository_advice(
    heap: &mut Heap,
    method: MemberId<'static>,
    receiver: Value,
    args: &[Value],
    proceed: &mut Proceed<'_>,
) -> JavaResult {
    assert_eq!(method, id("Store", "find", "(I)I"));
    *heap.native_mut::<usize>(receiver)? += 1;
    proceed(heap, receiver, args)
}

fn transaction(
    heap: &mut Heap,
    method: MemberId<'static>,
    bean: Value,
    args: &[Value],
    proceed: &mut Proceed<'_>,
) -> JavaResult {
    assert_eq!(method, id("Bean", "tx", "(I)V"));
    assert_eq!(args, [Value::Int(8)]);
    assert_eq!(
        heap.app_read_field(id("Bean", "observed", "I"), Some(bean)),
        Ok(Value::Int(0))
    );
    let saved = heap
        .app_read_field(
            id("Bean", "failure", "Ljava/lang/RuntimeException;"),
            Some(bean),
        )
        .unwrap();
    let result = proceed(heap, bean, args);
    assert_eq!(result.unwrap_err().0, saved);
    assert_eq!(
        heap.app_read_field(id("Bean", "observed", "I"), Some(bean)),
        Ok(Value::Int(8))
    );
    result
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
    use ultrafast_generated::runtime::{AnnotationValue, Retention};
    let metadata = host.metadata();
    let bean = metadata.classes.iter().find(|c| c.name == "Bean").unwrap();
    let component = bean
        .annotations
        .iter()
        .find(|a| a.name == "Component")
        .unwrap();
    let [("value", AnnotationValue::Constant("STRING", value))] = component.arguments else {
        panic!("missing default")
    };
    println!("{value}");
    let component_class = metadata
        .classes
        .iter()
        .find(|c| c.name == "Component")
        .unwrap();
    println!(
        "{}",
        component_class
            .annotations
            .iter()
            .any(|a| a.name == "Marker" && a.retention == Retention::Runtime)
    );
    assert!(
        bean.annotations
            .iter()
            .any(|a| a.name == "ClassOnly" && a.retention == Retention::Class)
    );
    assert!(!bean.annotations.iter().any(|a| a.name == "SourceOnly"));
    let field = bean
        .fields
        .iter()
        .find(|f| f.id.name == "dependency")
        .unwrap();
    println!("{}", field.modifiers & 0x10 != 0);
    let method = bean
        .methods
        .iter()
        .find(|m| m.id.name == "passthrough")
        .unwrap();
    assert_eq!(method.id.descriptor, "(LDependency;)LDependency;");
    let [parameter] = method.parameters else {
        panic!("missing parameter")
    };
    println!("{}", parameter.name.unwrap());
    let inject = parameter
        .annotations
        .iter()
        .find(|a| a.name == "Inject")
        .unwrap();
    let [("key", AnnotationValue::Constant("STRING", key))] = inject.arguments else {
        panic!("missing default")
    };
    println!("{key}");
    println!("{}", parameter.modifiers & 0x10 != 0);
    let signature = method.generic_signature.unwrap();
    assert_eq!(signature, "<T:LDependency;>(TT;)TT;");
    println!(
        "{}",
        signature
            .strip_prefix("<T:L")
            .unwrap()
            .split_once(';')
            .unwrap()
            .0
    );
    let library = metadata
        .classes
        .iter()
        .find(|c| c.name == "oracle.Library")
        .unwrap();
    let entry = std::env::var("METADATA_JAR").unwrap();
    assert!(
        matches!(library.origin, ultrafast_generated::runtime::Origin::Classpath { entry: actual } if actual == entry)
    );
    assert!(
        metadata
            .classpath
            .iter()
            .any(|class| class.binary_name == "oracle.Library")
    );
    assert_eq!(
        library.generic_signature,
        Some("<T:Ljava/lang/Number;>Ljava/lang/Object;")
    );
    let echo = library
        .methods
        .iter()
        .find(|method| method.id.name == "echo")
        .unwrap();
    println!("{}", echo.parameters[0].name.unwrap());
    let external = echo
        .annotations
        .iter()
        .find(|a| a.name == "oracle.Library.External")
        .unwrap();
    let [
        ("numbers", AnnotationValue::Array(numbers)),
        ("type", AnnotationValue::Class(ty)),
    ] = external.arguments
    else {
        panic!("missing external defaults")
    };
    let AnnotationValue::Constant("INT", number) = numbers[1] else {
        panic!("missing array entry")
    };
    println!("{number}");
    println!("{ty}");
    let heap = host.heap();
    heap.set_parents("AdapterStore", &["Store"]);
    let store = heap.object("AdapterStore", &[]);
    let call = id("HostProbe", "storeResult", "(LStore;)I");
    let missing = heap.app_invoke(call, None, &[store]).unwrap_err();
    assert_eq!(heap.class(missing.0), Some("java.lang.AbstractMethodError"));
    heap.register_abstract_handler("Store", repository);
    heap.set_native(store, 0_usize).unwrap();
    let missing_advice = heap.app_invoke(call, None, &[store]).unwrap_err();
    assert_eq!(
        heap.class(missing_advice.0),
        Some("java.lang.IllegalStateException")
    );
    heap.register_interceptor("RepoTx", repository_advice);
    let Value::Int(result) = heap.app_invoke(call, None, &[store]).unwrap() else {
        panic!("not int")
    };
    println!("{result}");
    let Value::Int(result) = heap
        .invoke_virtual(store, "find(int)", &[Value::Int(17)])
        .unwrap()
    else {
        panic!("not int")
    };
    println!("{result}");
    assert_eq!(*heap.native_mut::<usize>(store).unwrap(), 2);
    let original = heap.app_construct("ConcreteStore", "()V", &[]).unwrap();
    assert_eq!(heap.app_invoke(call, None, &[original]), Ok(Value::Int(35)));
    let bean = heap
        .app_construct("Bean", "(LDependency;)V", &[dependency])
        .unwrap();
    let tx = id("Bean", "tx", "(I)V");
    let rejected = heap
        .app_invoke(tx, Some(bean), &[Value::Int(8)])
        .unwrap_err();
    assert_eq!(
        heap.class(rejected.0),
        Some("java.lang.IllegalStateException")
    );
    heap.register_interceptor("Tx", transaction);
    let error = heap
        .app_invoke(tx, Some(bean), &[Value::Int(8)])
        .unwrap_err();
    let Value::Int(observed) = heap
        .app_read_field(id("Bean", "observed", "I"), Some(bean))
        .unwrap()
    else {
        panic!("not int")
    };
    let saved = heap
        .app_read_field(
            id("Bean", "failure", "Ljava/lang/RuntimeException;"),
            Some(bean),
        )
        .unwrap();
    println!("{observed}");
    println!("{}", error.0 == saved);
    let metadata = heap.app_metadata().unwrap();
    let [resource] = metadata.resources else {
        panic!("missing packed resource")
    };
    assert_eq!(resource.path, "templates/view.html");
    assert_eq!(resource.origin, "src/main/resources/templates/view.html");
    assert_eq!(resource.bytes, b"<p>unchanged</p>\r\n");
    let bean = metadata.classes.iter().find(|c| c.name == "Bean").unwrap();
    assert_eq!(
        bean.methods
            .iter()
            .find(|m| m.id == tx)
            .unwrap()
            .interceptors,
        ["Tx"]
    );
    let constructor = bean.methods.iter().find(|m| m.id.name == "<init>").unwrap();
    assert_eq!(
        constructor.parameters[0].injection,
        ultrafast_generated::runtime::Injection::Constructor
    );
}
