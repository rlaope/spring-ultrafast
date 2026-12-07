use std::path::PathBuf;
use std::process::ExitCode;

use xtask::{compat_command, totals_command};

const USAGE: &str = "usage:
  cargo xtask compat [--check] [--root <dir>]
  cargo xtask compat totals --spring-src <path> [--root <dir>]";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    if let Some(i) = args.iter().position(|a| a == "--root") {
        if i + 1 >= args.len() {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
        root = PathBuf::from(args.remove(i + 1));
        args.remove(i);
    }
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["compat"] => compat_command(&root, false),
        ["compat", "--check"] => compat_command(&root, true),
        ["compat", "totals", "--spring-src", src] => totals_command(&root, &PathBuf::from(src)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
