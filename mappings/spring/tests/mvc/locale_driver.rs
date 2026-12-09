use ultrafast_generated::{
    new_host,
    runtime::{AppHost, MemberId, Value},
};
use ultrafast_spring_adapters::mvc_locale::{LocaleInterceptors, configurer_callback};

fn request(
    host: &mut dyn AppHost,
    interceptors: &LocaleInterceptors,
    session: &mut Option<Value>,
    locale: Option<&str>,
    lang: Option<&str>,
) {
    match interceptors.before_handler(host.heap(), session, Some("ja-JP"), |name| match name {
        "locale" => locale,
        "lang" => lang,
        _ => None,
    }) {
        Ok(result) => println!("{}:{}", result.tag, session.is_some()),
        Err(thrown) => {
            let heap = host.heap();
            assert_eq!(
                heap.class(thrown.0),
                Some("java.lang.IllegalArgumentException")
            );
            let message = heap.throwable_message(thrown.0).unwrap();
            println!(
                "{}",
                String::from_utf16(heap.string_units(message).unwrap()).unwrap()
            );
        }
    }
}

fn main() {
    let mut host = new_host().unwrap();
    let configurer = host
        .metadata()
        .classes
        .iter()
        .find(|class| class.name == "LocaleProbe")
        .unwrap();
    let callback = configurer_callback(configurer).unwrap().unwrap();
    let bean = host.construct("LocaleProbe", "()V", &[]).unwrap();
    let resolver = MemberId {
        class: "LocaleProbe",
        name: "resolver",
        descriptor: "(Z)Lorg/springframework/web/servlet/LocaleResolver;",
    };
    let with_default = host
        .invoke(resolver, Some(bean), &[Value::Boolean(true)])
        .unwrap();
    let interceptors =
        LocaleInterceptors::configure(host.heap(), Some(with_default), &[(bean, callback)])
            .unwrap();
    let mut session = None;
    request(host.as_mut(), &interceptors, &mut session, None, None);
    request(host.as_mut(), &interceptors, &mut session, None, Some("de"));
    request(host.as_mut(), &interceptors, &mut None, None, None);
    request(host.as_mut(), &interceptors, &mut session, None, None);
    request(
        host.as_mut(),
        &interceptors,
        &mut session,
        Some("it"),
        Some("fr-CA"),
    );
    request(host.as_mut(), &interceptors, &mut session, None, None);
    request(
        host.as_mut(),
        &interceptors,
        &mut session,
        Some("pt br"),
        None,
    );
    request(
        host.as_mut(),
        &interceptors,
        &mut session,
        None,
        Some("fr_CA"),
    );
    request(
        host.as_mut(),
        &interceptors,
        &mut session,
        None,
        Some("bad!"),
    );
    request(host.as_mut(), &interceptors, &mut session, None, None);
    request(host.as_mut(), &interceptors, &mut session, None, Some(""));
    request(host.as_mut(), &interceptors, &mut session, None, None);
    let without_default = host
        .invoke(resolver, Some(bean), &[Value::Boolean(false)])
        .unwrap();
    let interceptors =
        LocaleInterceptors::configure(host.heap(), Some(without_default), &[(bean, callback)])
            .unwrap();
    request(host.as_mut(), &interceptors, &mut None, None, None);
}
