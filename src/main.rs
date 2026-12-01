//! `qvc`, the Questive compiler.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use questive::diagnostic::escape;
use questive::output::{OutputError, write_files};

/// The Questive compiler. Compiles a game to AGI 2 files.
#[derive(Parser)]
#[command(name = "qvc", bin_name = "qvc", version)]
struct Cli {
    /// Check the program for errors without generating output
    #[arg(short, long, conflicts_with = "output")]
    check: bool,

    /// Directory for the generated game files, created if needed
    #[arg(short, long, value_name = "DIR", required_unless_present = "check")]
    output: Option<PathBuf>,

    /// Replace game files that already exist in the output directory
    #[arg(short, long, conflicts_with = "check")]
    force: bool,

    /// Questive source file
    input: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let name = cli.input.display().to_string();
    let bytes = match std::fs::read(&cli.input) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot read `{}`: {error}", escape(&name));
            return ExitCode::FAILURE;
        }
    };
    let mut read = questive::read_relative_to(&cli.input, questive::agi::MAX_RESOURCE_LEN);
    let (files, report) = questive::compile_source(&name, &bytes, &mut read);
    if !report.diagnostics.is_empty() {
        eprint!("{}", report.render());
    }
    let (Some(files), Some(dir)) = (files, cli.output) else {
        return if report.has_errors() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    };

    let Err(error) = write_files(&dir, &files, cli.force) else {
        return ExitCode::SUCCESS;
    };
    let shown = escape(&dir.display().to_string());
    let list = |names: &[String]| {
        names
            .iter()
            .map(|name| format!("`{}`", escape(name)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match error {
        OutputError::Conflicts(names) => eprintln!(
            "error: `{shown}` already contains files that would be replaced: {}\n  \
             = note: nothing was written; use `--force` to replace them \
             (other files in `{shown}` are kept)",
            list(&names)
        ),
        OutputError::Directories(names) => eprintln!(
            "error: `{shown}` contains directories named like game files: {}\n  \
             = note: nothing was written; directories are never replaced",
            list(&names)
        ),
        OutputError::Io { path, error } => eprintln!(
            "error: cannot write `{}`: {error}",
            escape(&path.display().to_string())
        ),
    }
    ExitCode::FAILURE
}
