use ultrafast_boot::{
    AutoConfiguration, BootEnvironment, Condition, Plan, SpringApplication, unsupported,
};
use ultrafast_context::DefaultListableBeanFactory;
use ultrafast_translate::runtime::{AppMetadata, Heap, JavaResult, Value};

pub fn setup(_: &mut Heap) {}

pub fn preflight(input: &AppMetadata) -> Result<(), String> {
    let resource = input
        .resources
        .iter()
        .find(|r| r.path == "application.properties")
        .ok_or("missing application.properties")?;
    let text = std::str::from_utf8(resource.bytes).map_err(|e| e.to_string())?;
    let line = text
        .lines()
        .position(|line| line.starts_with("spring.main.banner-mode="))
        .map_or(1, |i| i + 1);
    let env = BootEnvironment::new()
        .without_system_environment()
        .embedded(resource.path, text)
        .build()
        .map_err(|e| unsupported("UF0100", &e.to_string(), resource.origin, line))?;
    let config = AutoConfiguration::new("oracle.NativeBoot", Vec::new)
        .when(Condition::Classes(vec!["oracle.Hidden".into()]))
        .when(Condition::Resources(vec![
            "classpath:application.properties".into(),
        ]))
        .validate_at_build(|environment| {
            SpringApplication::new(Plan::new()).write_banner(environment, std::io::sink())
        })
        .origin(resource.origin, line);
    let plan = Plan::new()
        .classpath(input.classpath.iter().map(|c| c.binary_name))
        .resources(input.resources.iter().map(|r| r.path))
        .configuration(config);
    let selected = plan
        .evaluate_build(&env, &DefaultListableBeanFactory::new())
        .map_err(|e| e.to_string())?;
    if selected != ["oracle.NativeBoot"] {
        return Err("Boot plan inputs did not select the fixture configuration".into());
    }
    Ok(())
}

pub fn run(heap: &mut Heap, _: &[Value]) -> JavaResult {
    let Some(input) = heap.app_metadata() else {
        return Err(heap.throw("java.lang.IllegalStateException"));
    };
    let Some(asset) = input
        .resources
        .iter()
        .find(|r| r.path == "META-INF/resources/webjars/oracle/asset.bin")
    else {
        return Err(heap.throw("java.lang.IllegalStateException"));
    };
    let count = i32::try_from(asset.bytes.len())
        .map_err(|_| heap.throw("java.lang.ArithmeticException"))?;
    Ok(Value::Int(count))
}
