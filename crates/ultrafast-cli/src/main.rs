//! Command-line entry point.
#![forbid(unsafe_code)]

use std::{
    io::{self, Write},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use ultrafast_cli::migrate;

mod build;
mod new;

#[derive(Parser)]
#[command(name = "ultrafast", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Translate attributed Java into native Rust and optionally build it.
    Build(build::Args),
    /// Migrate a Java source tree into a standalone Rust starter project.
    Migrate(migrate::Args),
    /// Generate a standalone Ultrafast starter project.
    New(new::Args),
}

fn run(command: Command) -> Result<String, Box<dyn std::error::Error>> {
    match command {
        Command::Build(args) => build::run(args),
        Command::Migrate(args) => Ok(migrate::run(args)?.to_string()),
        Command::New(args) => new::run(args, std::path::Path::new(".")).map_err(Into::into),
    }
}

fn main() -> ExitCode {
    let result = run(Cli::parse().command).and_then(|summary| {
        match writeln!(io::stdout().lock(), "{summary}") {
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.into()),
            _ => Ok(()),
        }
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "error: {error}");
            ExitCode::FAILURE
        }
    }
}
