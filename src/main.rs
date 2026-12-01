//! `qvc`, the Questive compiler.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

/// The Questive compiler.
#[derive(Parser)]
#[command(name = "qvc", version)]
struct Cli {
    /// Check the program for errors without generating output
    #[arg(long)]
    check: bool,

    /// Questive source file
    input: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let name = cli.input.display().to_string();
    let shown = questive::diagnostic::escape(&name);
    let bytes = match std::fs::read(&cli.input) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot read `{shown}`: {error}");
            return ExitCode::FAILURE;
        }
    };
    let (game, report) = questive::check_source(&name, &bytes);
    if !report.diagnostics.is_empty() {
        eprint!("{}", report.render());
    }
    match game {
        None => ExitCode::FAILURE,
        Some(_) if cli.check => ExitCode::SUCCESS,
        Some(_) => {
            eprintln!(
                "error: code generation is not implemented yet; \
                 use `--check` to check `{shown}` without generating output"
            );
            ExitCode::FAILURE
        }
    }
}
