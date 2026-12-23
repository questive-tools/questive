//! `qvc`, the Questive compiler.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use questive::FsHost;
use questive::agi::OutputFile;
use questive::diagnostic::escape;
use questive::load::Main;
use questive::output::{OutputError, write_files};
use questive::run::{self, RunError};

/// The Questive compiler. Compiles a game to AGI 2 files.
#[derive(Parser)]
#[command(name = "qvc", bin_name = "qvc", version)]
struct Cli {
    /// Check the program for errors without generating output
    #[arg(short, long, conflicts_with = "output")]
    check: bool,

    /// Directory for the generated game files, created if needed
    #[arg(short, long, value_name = "DIR", required_unless_present_any = ["check", "run"])]
    output: Option<PathBuf>,

    /// Replace game files that already exist in the output directory
    #[arg(short, long, conflicts_with = "check")]
    force: bool,

    /// Play the game in ScummVM from a temporary directory, deleted afterwards
    #[arg(short, long, conflicts_with_all = ["check", "output", "force"])]
    run: bool,

    // clap ignores `requires` when an option that is present excludes what is
    // required, so these name what excludes `--run` too.
    /// With --run, play in a window instead of full screen
    #[arg(long, requires = "run", conflicts_with_all = ["check", "output", "force"])]
    windowed: bool,

    /// With --run, the ScummVM program to use instead of the one on the PATH
    #[arg(long, value_name = "PATH", requires = "run", conflicts_with_all = ["check", "output", "force"])]
    runner_path: Option<PathBuf>,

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
    // Resource files and frames are read up to just past the largest the
    // AGI target accepts.
    let mut read = questive::FsResources::new(
        questive::agi::MAX_RESOURCE_LEN,
        questive::agi::view::frames::MAX_FRAME_LEN,
    );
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
    let Some(files) = files.filter(|_| cli.run || cli.output.is_some()) else {
        return if report.has_errors() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    };
    if let Some(dir) = cli.output {
        return match write_files(&dir, &files, cli.force) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                report_output_error(&dir, error);
                ExitCode::FAILURE
            }
        };
    }
    play(
        &files,
        &run::Options {
            windowed: cli.windowed,
            runner_path: cli.runner_path,
        },
    )
}

/// Plays the game for `--run`, and returns the status to exit with.
fn play(files: &[OutputFile], options: &run::Options) -> ExitCode {
    let shown = |path: &Path| escape(&path.display().to_string());
    let ended = run::run(files, options);
    let status = match ended.result {
        Ok(played) => {
            if let Some(failure) = played.failure {
                let program = shown(run::program(options));
                eprintln!("error: `{program}` failed: {failure}");
            }
            ExitCode::from(played.status)
        }
        Err(error) => {
            report_run_error(error);
            ExitCode::FAILURE
        }
    };
    if let Some((path, error)) = ended.left {
        eprintln!(
            "warning: cannot delete the temporary directory `{}`: {error}",
            shown(&path)
        );
    }
    status
}

/// Explains why the game could not be played.
fn report_run_error(error: RunError) {
    let shown = |path: &Path| escape(&path.display().to_string());
    match error {
        RunError::Handler(error) => {
            eprintln!("error: cannot prepare to be interrupted: {error}");
        }
        RunError::Directory(error) => {
            eprintln!("error: cannot make a temporary directory for the game: {error}");
        }
        RunError::Output(error) => report_output_error(&std::env::temp_dir(), error),
        RunError::Runner { program, error } if error.kind() == ErrorKind::NotFound => {
            eprintln!(
                "error: cannot find `{}` to play the game with\n  \
                 = note: install ScummVM, or give the path of its program with \
                 `--runner-path`",
                shown(&program)
            );
        }
        RunError::Runner { program, error } => {
            eprintln!("error: cannot run `{}`: {error}", shown(&program));
        }
    }
}

/// Explains why the game could not be written in `dir`.
fn report_output_error(dir: &Path, error: OutputError) {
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
}
