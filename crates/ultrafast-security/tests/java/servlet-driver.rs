use ultrafast_generated::{
    new_host,
    runtime::{Heap, JavaResult, MemberId, Value},
};
use ultrafast_security_host::servlet::{dispatch_filters, response_set_status, response_status};

fn terminal(heap: &mut Heap, _: Value, response: Value, _: Value) -> JavaResult<()> {
    println!("terminal={}", response_status(heap, response)?);
    response_set_status(heap, response, 204)
}

fn main() -> JavaResult<()> {
    let mut host = new_host()?;
    let filter = host.construct("ServletHostProbe", "()V", &[])?;
    let sentinel = host.read_field(
        MemberId {
            class: "ServletHostProbe",
            name: "SENTINEL",
            descriptor: "Ljakarta/servlet/ServletException;",
        },
        None,
    )?;
    for mode in ["open", "blocked", "skip", "throw", "open"] {
        println!("{mode}");
        let reply = dispatch_filters(
            host.heap(),
            &[filter, filter],
            [
                ("X-Probe".into(), "first".into()),
                ("X-Probe".into(), "second".into()),
                ("X-Mode".into(), mode.into()),
            ],
            Value::Null,
            terminal,
        );
        match reply {
            Ok(status) => println!("status={status}"),
            Err(thrown) => {
                println!("{}", thrown.0 == sentinel);
                let message = host.heap().throwable_message(thrown.0)?;
                println!(
                    "{}",
                    String::from_utf16_lossy(host.heap().string_units(message).unwrap())
                );
            }
        }
    }
    Ok(())
}
