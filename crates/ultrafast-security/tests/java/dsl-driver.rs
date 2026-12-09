use ultrafast_generated::{
    new_host,
    runtime::{Heap, JavaResult, MemberId, Value},
};
use ultrafast_security_host::{dsl, servlet};

fn terminal(heap: &mut Heap, _: Value, response: Value, _: Value) -> JavaResult<()> {
    servlet::response_set_status(heap, response, 204)
}

fn main() -> JavaResult<()> {
    let mut host = new_host()?;
    let http = dsl::new_http(host.heap())?;
    let customizer = host.invoke(MemberId {
        class: "DslHostProbe", name: "customizer",
        descriptor: "()Lorg/springframework/security/config/annotation/web/configuration/WebSecurityCustomizer;",
    }, None, &[])?;
    let chain = host.invoke(MemberId {
        class: "DslHostProbe", name: "chain",
        descriptor: "(Lorg/springframework/security/config/annotation/web/builders/HttpSecurity;)Lorg/springframework/security/web/SecurityFilterChain;",
    }, None, &[http])?;
    let web = dsl::new_web(host.heap(), customizer)?;
    let cases = [
        "POST /users",
        "POST /users/login",
        "GET /users",
        "GET /profiles/a",
        "GET /profiles/a/b",
        "GET /articles",
        "GET /articles/a/b",
        "POST /articles/a",
        "GET /denied",
        "GET /private +",
        "GET /private",
    ];
    for case in cases {
        let mut parts = case.split(' ');
        let method = parts.next().expect("fixture method");
        let path = parts.next().expect("fixture path");
        let signed = parts.next().is_some() || case == "GET /denied";
        let headers = signed.then(|| ("X-Fixture".into(), "fixture-ok".into()));
        let status = dsl::dispatch(
            host.heap(),
            web,
            chain,
            (method, path),
            headers,
            Value::Null,
            terminal,
        )?;
        println!("{case}={status}");
    }
    Ok(())
}
