//! Parses arbitrary bytes (as UTF-8) as a SpEL expression; parsing must never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(expr) = ultrafast_expression::parse(text) {
        // Rendering the AST walks every node; it must not panic either.
        let _ = expr.to_string_ast();
    }
});
