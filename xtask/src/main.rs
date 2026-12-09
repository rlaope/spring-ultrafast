use std::path::PathBuf;
use std::process::ExitCode;

use xtask::{compat_command, totals_command};

mod corpus;

const USAGE: &str = "usage:
  cargo xtask corpus [--app <id>] [--root <dir>]
  cargo xtask compat [--check] [--root <dir>]
  cargo xtask compat totals [--spring-src <path>] [--project <name>=<path>]... [--root <dir>]";

fn parse_projects(options: &[&str]) -> xtask::Result<Vec<(String, PathBuf)>> {
    if options.is_empty() {
        return Err("totals needs --spring-src or at least one --project".into());
    }
    let mut projects = Vec::new();
    for pair in options.chunks(2) {
        let (name, path) = match pair {
            ["--spring-src", path] => ("spring-framework", *path),
            ["--project", spec] => spec
                .split_once('=')
                .ok_or_else(|| format!("invalid project `{spec}`; expected <name>=<path>"))?,
            _ => return Err(format!("invalid totals arguments: {pair:?}\n{USAGE}")),
        };
        if name.is_empty() || path.is_empty() || path.starts_with("--") {
            return Err(format!(
                "invalid project `{name}={path}`; expected <name>=<path>"
            ));
        }
        projects.push((name.to_owned(), PathBuf::from(path)));
    }
    Ok(projects)
}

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
        ["corpus"] => corpus::run(&root, None).map_err(|error| error.to_string()),
        ["corpus", "--app", id] => corpus::run(&root, Some(id)).map_err(|error| error.to_string()),
        ["compat"] => compat_command(&root, false),
        ["compat", "--check"] => compat_command(&root, true),
        ["compat", "totals", options @ ..] => {
            parse_projects(options).and_then(|projects| totals_command(&root, &projects))
        }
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
