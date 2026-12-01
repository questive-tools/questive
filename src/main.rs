//! `qvc`, the Questive compiler.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use questive::diagnostic::escape;

/// The Questive compiler. Compiles a game to AGI 2 files.
#[derive(Parser)]
#[command(name = "qvc", version)]
struct Cli {
    /// Check the program for errors without generating output
    #[arg(long, conflicts_with = "output")]
    check: bool,

    /// Directory for the generated game files, created if needed
    #[arg(short, long, value_name = "DIR", required_unless_present = "check")]
    output: Option<PathBuf>,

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
    let (files, report) = questive::compile_source(&name, &bytes);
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

    let shown = escape(&dir.display().to_string());
    if let Err(error) = std::fs::create_dir_all(&dir) {
        eprintln!("error: cannot create `{shown}`: {error}");
        return ExitCode::FAILURE;
    }
    for file in files {
        if let Err(error) = std::fs::write(dir.join(file.name), &file.data) {
            eprintln!("error: cannot write `{}` in `{shown}`: {error}", file.name);
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
