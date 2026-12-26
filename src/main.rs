//! `qvc`, the Questive compiler.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use questive::agi::OutputFile;
use questive::config::{self, Owner, RunSettings};
use questive::diagnostic::escape;
use questive::library::{self, SourceError};
use questive::load::Main;
use questive::output::{OutputError, write_files};
use questive::run::{self, RunError, Runner, RunnerName};
use questive::{FsHost, Library};

/// The Questive compiler. Compiles a game to AGI 2 files.
#[derive(Parser)]
#[command(name = "qvc", bin_name = "qvc", version)]
#[command(override_usage = "\
qvc [OPTIONS] <INPUT>
       qvc [--std-dir <DIR>] --list-std
       qvc [--std-dir <DIR>] --print-std <MODULE>
       qvc [--force] --export-std <DIR>")]
struct Cli {
    /// Check the program for errors without generating output
    #[arg(short, long, conflicts_with = "output")]
    check: bool,

    /// Directory for the generated game files, created if needed
    #[arg(short, long, value_name = "DIR", required_unless_present_any = ["check", "run", "list_std", "print_std", "export_std"])]
    output: Option<PathBuf>,

    /// Replace files that already exist in the output directory
    #[arg(short, long, conflicts_with = "check")]
    force: bool,

    /// Use the standard library in a directory instead of the built-in one
    #[arg(long, value_name = "DIR")]
    std_dir: Option<PathBuf>,

    /// List the modules of the standard library
    #[arg(long, conflicts_with_all = NOT_WITH_LIBRARY, conflicts_with_all = ["force", "print_std", "export_std"])]
    list_std: bool,

    /// Print the source of a module of the standard library, such as std::verbs::look
    #[arg(long, value_name = "MODULE", conflicts_with_all = NOT_WITH_LIBRARY, conflicts_with_all = ["force", "export_std"])]
    print_std: Option<String>,

    /// Write the built-in standard library to a directory, for use with --std-dir
    #[arg(long, value_name = "DIR", conflicts_with_all = NOT_WITH_LIBRARY, conflicts_with = "std_dir")]
    export_std: Option<PathBuf>,

    /// Play the game from a temporary directory, deleted afterwards
    #[arg(short, long, conflicts_with_all = ["check", "output", "force"])]
    run: bool,

    // clap ignores `requires` when an option that is present excludes what is
    // required, so these name what excludes `--run` too.
    /// With --run, play in a window instead of full screen
    #[arg(long, requires = "run", conflicts_with_all = ["check", "output", "force"])]
    windowed: bool,

    /// With --run, play full screen, as is usual, whatever qv.toml says
    #[arg(
        long,
        requires = "run",
        conflicts_with_all = ["check", "output", "force", "windowed"]
    )]
    fullscreen: bool,

    /// With --run, what plays the game: scummvm, unless qv.toml says otherwise
    #[arg(
        long,
        value_enum,
        requires = "run",
        conflicts_with_all = ["check", "output", "force"]
    )]
    runner: Option<RunnerName>,

    /// The interpreter: a directory for --runner sierra, or agi16.exe for agi16
    #[arg(
        long,
        value_name = "PATH",
        requires = "run",
        conflicts_with_all = ["check", "output", "force"]
    )]
    interpreter: Option<PathBuf>,

    /// With --run, the emulator to use instead of the one on the PATH
    #[arg(long, value_name = "PATH", requires = "run", conflicts_with_all = ["check", "output", "force"])]
    runner_path: Option<PathBuf>,

    /// Questive source file
    #[arg(required_unless_present_any = ["list_std", "print_std", "export_std"])]
    input: Option<PathBuf>,
}

/// What compiles or plays a game, which the options that only show or write
/// the standard library do not.
const NOT_WITH_LIBRARY: [&str; 9] = [
    "input",
    "check",
    "output",
    "run",
    "windowed",
    "fullscreen",
    "runner",
    "interpreter",
    "runner_path",
];

/// The stack for compiling. The compiler's passes recurse over the
/// program's tree, which the parser keeps shallow enough for this; running
/// them on their own thread gives them the same stack on every platform,
/// where the main thread's may be as small as 1 MiB.
const STACK_SIZE: usize = 32 * 1024 * 1024;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let library = cli
        .std_dir
        .clone()
        .map_or(Library::BuiltIn, Library::Directory);
    if cli.list_std {
        return list_library(&library);
    }
    if let Some(module) = &cli.print_std {
        return print_module(&library, module);
    }
    if let Some(dir) = &cli.export_std {
        return match library::export(dir, cli.force) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                report_output_error(dir, "library", error);
                ExitCode::FAILURE
            }
        };
    }
    let input = cli.input.as_ref().expect("clap requires it");
    let name = input.display().to_string();
    let cannot_read = |error: std::io::Error| {
        eprintln!("error: cannot read `{}`: {error}", escape(&name));
        ExitCode::FAILURE
    };
    let (mut host, identity) = match FsHost::new(input) {
        Ok(host) => host,
        Err(error) => return cannot_read(error),
    };
    // Whether or not the program imports from it, it has to be there.
    if let Some(dir) = &cli.std_dir
        && let Err(error) = std::fs::read_dir(dir)
    {
        report_unreadable_library(dir, &error);
        return ExitCode::FAILURE;
    }
    host.library = library;
    let bytes = match std::fs::read(&identity) {
        Ok(bytes) => bytes,
        Err(error) => return cannot_read(error),
    };
    let options = if cli.run {
        match run_options(&cli, &identity) {
            Some(options) => Some(options),
            None => return ExitCode::FAILURE,
        }
    } else {
        None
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
    let Some(files) = files.filter(|_| !cli.check) else {
        return if report.has_errors() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    };
    if let Some(options) = options {
        return play(&files, &options);
    }
    if let Some(dir) = cli.output {
        return match write_files(&dir, &files, cli.force) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                report_output_error(&dir, "game", error);
                ExitCode::FAILURE
            }
        };
    }
    ExitCode::SUCCESS
}

fn report_unreadable_library(path: &Path, error: &std::io::Error) {
    let shown = escape(&path.display().to_string());
    eprintln!("error: cannot read the standard library in `{shown}`: {error}");
}

/// Prints the names of the library's modules, for `--list-std`.
fn list_library(library: &Library) -> ExitCode {
    match library.modules() {
        Ok(modules) => {
            let lines: String = modules.iter().map(|name| format!("{name}\n")).collect();
            print(lines.as_bytes())
        }
        Err((path, error)) => {
            report_unreadable_library(&path, &error);
            ExitCode::FAILURE
        }
    }
}

/// Prints the source of a module of the library, for `--print-std`.
fn print_module(library: &Library, module: &str) -> ExitCode {
    match library.source(module) {
        Ok(source) => return print(&source),
        Err(SourceError::NotAModule) => eprintln!(
            "error: the standard library has no module `{}`\n  \
             = note: `--list-std` lists its modules, such as `std::verbs::look`",
            escape(module)
        ),
        Err(SourceError::Io { path, error }) => eprintln!(
            "error: cannot read `{}`: {error}",
            escape(&path.display().to_string())
        ),
    }
    ExitCode::FAILURE
}

/// Writes to standard output. It is no error if what reads it, such as
/// `head`, has had enough.
fn print(bytes: &[u8]) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => {
            eprintln!("error: cannot write to standard output: {error}");
            ExitCode::FAILURE
        }
        _ => ExitCode::SUCCESS,
    }
}

/// How to play the game in the file `identity`: as the command line says, or
/// else the project's `qv.toml`, or else the user's. `None` if one of those has
/// errors, which have been reported.
fn run_options(cli: &Cli, identity: &Path) -> Option<run::Options> {
    let user_file = config::user_file();
    let shown_user_file = match &user_file {
        Some(path) => path.display().to_string(),
        None => "questive/qv.toml in your settings directory".to_string(),
    };
    let home = config::home_dir();
    let user = user_file.as_deref().map_or(Ok(None), |path| {
        let owner = Owner::User {
            home: home.as_deref(),
        };
        read_settings(path, owner)
    });
    let project = match config::find(identity.parent().unwrap_or(Path::new("/"))) {
        // A game kept beside the user's settings.
        Ok(Some(path)) if is_same_file(&path, user_file.as_deref()) => Ok(None),
        Ok(Some(path)) => {
            let owner = Owner::Project {
                user_file: &shown_user_file,
            };
            read_settings(&path, owner).map(|settings| settings.map(|it| (path, it)))
        }
        Ok(None) => Ok(None),
        Err((path, error)) => Err(report_unreadable(&path, &error)),
    };
    // Both are read first, to report the errors of both.
    let (user, project) = (user.ok()?.unwrap_or_default(), project.ok()?);
    let (project_file, project) = project.unzip();
    let project = project.unwrap_or_default();

    let (runner, from) = if let Some(runner) = cli.runner {
        (runner, None)
    } else if let Some(runner) = project.runner {
        (runner, project_file)
    } else if let Some(runner) = user.runner {
        (runner, user_file)
    } else {
        (RunnerName::Scummvm, None)
    };
    let paths = user.paths(runner);
    let interpreter = cli.interpreter.clone().or(paths.interpreter);
    let from = from.map_or(String::new(), |path| {
        format!(", set in `{}`,", escape(&config::shown_path(&path)))
    });
    let name = runner.name();
    let wrong = |kind, message: String| Cli::command().error(kind, message).exit();
    let runner = match (runner, interpreter) {
        (RunnerName::Sierra, Some(interpreter)) => Runner::Sierra { interpreter },
        (RunnerName::Agi16, Some(interpreter)) => Runner::Agi16 { interpreter },
        (RunnerName::Scummvm, None) => Runner::ScummVm,
        (RunnerName::Scummvm, Some(_)) => wrong(
            ErrorKind::ArgumentConflict,
            format!(
                "`--interpreter` is only for `--runner sierra` and `--runner agi16`: \
                 the runner `{name}`{from} has its own interpreter"
            ),
        ),
        (_, None) => wrong(
            ErrorKind::MissingRequiredArgument,
            format!(
                "the runner `{name}`{from} needs an interpreter: give `--interpreter <PATH>`, \
                 or set `interpreter` in the section `[run.{name}]` of `{}`",
                escape(&shown_user_file)
            ),
        ),
    };
    Some(run::Options {
        runner,
        windowed: !cli.fullscreen
            && (cli.windowed || project.windowed.or(user.windowed).unwrap_or(false)),
        runner_path: cli.runner_path.clone().or(paths.runner_path),
    })
}

/// An error that has been reported.
struct Reported;

fn report_unreadable(path: &Path, error: &std::io::Error) -> Reported {
    let shown = config::shown_path(path);
    eprintln!("error: cannot read `{}`: {error}", escape(&shown));
    Reported
}

/// The settings for `--run` in the `qv.toml` at `path`, if there is one.
fn read_settings(path: &Path, owner: Owner) -> Result<Option<RunSettings>, Reported> {
    match config::is_file(path) {
        Ok(true) => {}
        Ok(false) => return Ok(None),
        Err(error) => return Err(report_unreadable(path, &error)),
    }
    let bytes = std::fs::read(path).map_err(|error| report_unreadable(path, &error))?;
    match config::run_settings(&config::shown_path(path), &bytes, owner) {
        Ok(settings) => Ok(Some(settings)),
        Err(report) => {
            eprint!("{}", report.render());
            Err(Reported)
        }
    }
}

/// Whether both paths lead to one file.
fn is_same_file(path: &Path, other: Option<&Path>) -> bool {
    let whole = |path: &Path| std::fs::canonicalize(path).ok();
    whole(path).is_some_and(|path| other.and_then(whole) == Some(path))
}

/// Plays the game for `--run`, and returns the status to exit with.
fn play(files: &[OutputFile], options: &run::Options) -> ExitCode {
    let shown = |path: &Path| escape(&path.display().to_string());
    let ended = run::run(files, options);
    let status = match ended.result {
        Ok(played) => {
            if let Some(failure) = played.failure {
                eprint!("{}", failure.log);
                let program = escape(&failure.program);
                eprintln!("error: `{program}` failed: {}", failure.reason);
            }
            ExitCode::from(played.status)
        }
        Err(error) => {
            report_run_error(error, options.runner.name());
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

/// Explains why the game could not be played with the emulator `name`.
fn report_run_error(error: RunError, name: &str) {
    let shown = |path: &Path| escape(&path.display().to_string());
    match error {
        RunError::Handler(error) => {
            eprintln!("error: cannot prepare to be interrupted: {error}");
        }
        RunError::Directory(error) => {
            eprintln!("error: cannot make a temporary directory for the game: {error}");
        }
        RunError::Output(error) => report_output_error(&std::env::temp_dir(), "game", error),
        RunError::Interpreter { path, error } => {
            eprintln!("error: cannot read `{}`: {error}", shown(&path));
        }
        RunError::NotAProgram { path, is } => {
            eprintln!(
                "error: `{}` is {is}\n  \
                 = note: for `--runner agi16`, `--interpreter` is the file `agi16.exe`",
                shown(&path)
            );
        }
        RunError::AmbiguousInterpreter { path, names } => {
            let names: Vec<_> = names
                .iter()
                .map(|name| format!("`{}`", escape(name)))
                .collect();
            eprintln!(
                "error: `{}` has files whose names differ only in case: {}\n  \
                 = note: they are one file to DOS; keep the one that belongs to the \
                 interpreter",
                shown(&path),
                names.join(", ")
            );
        }
        RunError::NotAnInterpreter { path, missing } => {
            let missing: Vec<_> = missing.iter().map(|name| format!("`{name}`")).collect();
            eprintln!(
                "error: `{}` has no AGI 2 interpreter: {} not found\n  \
                 = note: `--interpreter` is a directory with the files of Sierra's \
                 interpreter, such as an AGI 2 game's",
                shown(&path),
                missing.join(", ")
            );
        }
        RunError::Runner { program, error } if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "error: cannot find `{}` to play the game with\n  \
                 = note: install {name}, or give the path of its program with \
                 `--runner-path`",
                shown(&program)
            );
        }
        RunError::Runner { program, error } => {
            eprintln!("error: cannot run `{}`: {error}", shown(&program));
        }
    }
}

/// Explains why the files of `what`, a game or a library, could not be
/// written in `dir`.
fn report_output_error(dir: &Path, what: &str, error: OutputError) {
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
            "error: `{shown}` contains directories named like {what} files: {}\n  \
             = note: nothing was written; directories are never replaced",
            list(&names)
        ),
        OutputError::NotDirectories(names) => eprintln!(
            "error: `{shown}` contains files or links where the {what} needs directories: {}\n  \
             = note: nothing was written; links in `{shown}` are not followed",
            list(&names)
        ),
        OutputError::Io { path, error } => eprintln!(
            "error: cannot write `{}`: {error}",
            escape(&path.display().to_string())
        ),
    }
}
