//! `qvc`, the Questive compiler.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use questive::FsHost;
use questive::diagnostic::escape;
use questive::load::Main;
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

/// The stack for compiling. The compiler's passes recurse over the
/// program's tree, which the parser keeps shallow enough for this; running
/// them on their own thread gives them the same stack on every platform,
/// where the main thread's may be as small as 1 MiB.
const STACK_SIZE: usize = 32 * 1024 * 1024;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let name = cli.input.display().to_string();
    let cannot_read = |error: std::io::Error| {
        eprintln!("error: cannot read `{}`: {error}", escape(&name));
        ExitCode::FAILURE
    };
    let (mut host, identity) = match FsHost::new(&cli.input) {
        Ok(host) => host,
        Err(error) => return cannot_read(error),
    };
    let bytes = match std::fs::read(&identity) {
        Ok(bytes) => bytes,
        Err(error) => return cannot_read(error),
    };
    // Resource files are read up to just past the largest the AGI target
    // accepts, which is a PNG frame's limit.
    let limit = questive::agi::MAX_RESOURCE_LEN.max(questive::agi::view::frames::MAX_FRAME_LEN);
    let mut read = questive::read_bounded(limit);
    let (files, report) = std::thread::scope(|scope| {
        let compiler = std::thread::Builder::new()
            .stack_size(STACK_SIZE)
            .spawn_scoped(scope, || {
                let main = Main {
                    name: &name,
                    identity: identity.clone(),
                    bytes: &bytes,
                };
                questive::compile_program(main, &mut host, &mut read)
            })
            .expect("start the compiler thread");
        compiler
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    });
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
