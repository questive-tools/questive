//! `qvfmt`, the Questive source formatter (see `docs/qvfmt.md`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use questive::config;
use questive::diagnostic::escape;
use questive::formatter::{DEFAULT_MAX_WIDTH, format_source};

/// The Questive source formatter. Rewrites source files in the canonical
/// style; with no files, formats standard input to standard output.
#[derive(Parser)]
#[command(name = "qvfmt", bin_name = "qvfmt", version)]
struct Cli {
    /// Report files that are not formatted, without changing anything
    #[arg(long)]
    check: bool,

    /// The width to wrap lines to, instead of the one in `qv.toml`
    #[arg(
        long,
        value_name = "COLUMNS",
        value_parser = clap::value_parser!(u16)
            .range(config::MIN_MAX_WIDTH as i64..=config::MAX_MAX_WIDTH as i64),
    )]
    max_width: Option<u16>,

    /// The path standard input is shown as in messages, and from which
    /// `qv.toml` is looked for
    #[arg(long, value_name = "PATH", conflicts_with = "files")]
    stdin_path: Option<PathBuf>,

    /// Questive source files to format in place, and directories to search
    /// for them
    files: Vec<PathBuf>,
}

/// The stack for formatting, as for `qvc`: the parser recurses over the
/// program's tree, so it runs on a thread with the same stack on every
/// platform.
const STACK_SIZE: usize = 32 * 1024 * 1024;

/// What happened to one input, in increasing order of severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    /// Formatted, or with `--check`, already canonical.
    Done,
    /// With `--check`, not canonical.
    NotFormatted,
    /// An error.
    Failed,
}

impl Outcome {
    fn exit_code(self) -> ExitCode {
        match self {
            Outcome::Done => ExitCode::SUCCESS,
            Outcome::NotFormatted => ExitCode::from(1),
            Outcome::Failed => ExitCode::from(2),
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || run(&cli))
        .expect("start the formatter thread")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        .exit_code()
}

fn run(cli: &Cli) -> Outcome {
    let mut widths = Widths {
        given: cli.max_width.map(usize::from),
        files: HashMap::new(),
    };
    if cli.files.is_empty() {
        return format_stdin(cli, &mut widths);
    }
    let mut seen = HashSet::new();
    let mut worst = Outcome::Done;
    for path in &cli.files {
        let outcome = if fs::metadata(path).is_ok_and(|m| m.is_dir()) {
            let mut outcome = Outcome::Done;
            for found in search(path) {
                outcome = outcome.max(match found {
                    Ok(file) => format_path(cli, &file, &mut seen, &mut widths),
                    Err(error) => {
                        eprintln!("error: {}", escape(&error.to_string()));
                        Outcome::Failed
                    }
                });
            }
            outcome
        } else {
            format_path(cli, path, &mut seen, &mut widths)
        };
        worst = worst.max(outcome);
    }
    worst
}

/// The Questive source files in the directory `dir` and all its
/// subdirectories, in order of their names, and an error for each entry or
/// ignore file that cannot be read. What git ignores, inside a git
/// repository, hidden entries and symbolic links are skipped; `dir` itself
/// is searched even if it is one of them.
fn search(dir: &Path) -> impl Iterator<Item = Result<PathBuf, ignore::Error>> {
    ignore::WalkBuilder::new(dir)
        .hidden(true)
        .parents(true)
        // Only git's ignore rules, never `.ignore` files.
        .ignore(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(true)
        .require_git(true)
        .follow_links(false)
        .sort_by_file_name(|a, b| a.cmp(b))
        .build()
        .filter_map(|entry| {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => return Some(Err(error)),
            };
            if let Some(error) = entry.error() {
                return Some(Err(error.clone()));
            }
            let file_type = entry.file_type()?;
            let source = entry.depth() > 0
                && file_type.is_file()
                && entry.path().extension().is_some_and(|e| e == "qv");
            // Files found from `.` are shown as `world/caves.qv`, not
            // `./world/caves.qv`.
            let path = entry.into_path();
            let path = match path.strip_prefix(".") {
                Ok(rest) => rest.to_path_buf(),
                Err(_) => path,
            };
            source.then_some(Ok(path))
        })
}

/// The width each input is formatted to.
struct Widths {
    /// The width given with `--max-width`, which wins over `qv.toml`.
    given: Option<usize>,
    /// The width each `qv.toml` read so far gives, by its path, or `None`
    /// if it has errors, which have been reported.
    files: HashMap<PathBuf, Option<usize>>,
}

impl Widths {
    /// The width for an input named `name` whose `qv.toml` is looked for
    /// from the directory `dir`, which must be canonical, or `None` if that
    /// `qv.toml` cannot be read or has errors. The errors in a `qv.toml`
    /// are reported once, however many inputs use it.
    fn for_input(&mut self, name: &str, dir: &Path) -> Option<usize> {
        if let Some(width) = self.given {
            return Some(width);
        }
        let path = match config::find(dir) {
            Ok(Some(path)) => path,
            Ok(None) => return Some(DEFAULT_MAX_WIDTH),
            Err((path, error)) => {
                // Reported once, like a `qv.toml` with errors.
                self.files.entry(path.clone()).or_insert_with(|| {
                    eprintln!(
                        "error: cannot read `{}`: {error}",
                        escape(&shown_path(&path))
                    );
                    None
                });
                path
            }
        };
        let width = *self.files.entry(path.clone()).or_insert_with(|| {
            let shown = shown_path(&path);
            match fs::read(&path) {
                Ok(bytes) => match config::fmt_max_width(&shown, &bytes) {
                    Ok(width) => Some(width.unwrap_or(DEFAULT_MAX_WIDTH)),
                    Err(report) => {
                        eprint!("{}", report.render());
                        None
                    }
                },
                Err(error) => {
                    eprintln!("error: cannot read `{}`: {error}", escape(&shown));
                    None
                }
            }
        });
        if width.is_none() {
            eprintln!(
                "error: `{}` is left unchanged, as `{}` has errors",
                escape(name),
                escape(&shown_path(&path))
            );
        }
        width
    }
}

/// A path as messages show it: relative to the current directory if it is
/// in it, and otherwise whole.
fn shown_path(path: &Path) -> String {
    let relative = std::env::current_dir()
        .and_then(fs::canonicalize)
        .ok()
        .and_then(|cwd| path.strip_prefix(cwd).ok().map(Path::to_path_buf));
    relative
        .unwrap_or_else(|| path.to_path_buf())
        .display()
        .to_string()
}

/// The canonical directory from which standard input's `qv.toml` is looked
/// for: with `--stdin-path`, that of the file if it exists, following
/// symbolic links, and otherwise its nearest ancestor that exists, so that
/// a file in directories not yet made finds its project's `qv.toml`;
/// without it, the current directory. An error, as a message, if a
/// directory on the way cannot be looked at.
fn stdin_dir(path: Option<&Path>) -> Result<PathBuf, String> {
    let cwd = std::env::current_dir()
        .and_then(fs::canonicalize)
        .map_err(|error| format!("cannot find the current directory: {error}"))?;
    let Some(path) = path else {
        return Ok(cwd);
    };
    let path = cwd.join(path);
    let cannot = |at: &Path, error: io::Error| {
        format!(
            "cannot look for `qv.toml` from `{}`: {error}",
            escape(&at.display().to_string())
        )
    };
    match fs::canonicalize(&path) {
        Ok(file) => return Ok(file.parent().map_or(cwd, Path::to_path_buf)),
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(cannot(&path, error));
        }
        Err(_) => {}
    }
    for dir in path.ancestors().skip(1) {
        match fs::canonicalize(dir) {
            Ok(found) if found.is_dir() => return Ok(found),
            Ok(found) => {
                let error = io::Error::new(io::ErrorKind::NotADirectory, "not a directory");
                return Err(cannot(&found, error));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(cannot(dir, error)),
        }
    }
    Ok(cwd)
}

/// Formats the bytes of an input named `name` to `width` columns,
/// reporting its diagnostics. Returns the formatted text, if any, and
/// whether it is canonical: the same as the input, with no tab in a string
/// literal.
fn format(name: &str, bytes: &[u8], width: usize) -> (Option<String>, bool) {
    let (text, report) = format_source(name, bytes, width);
    if !report.diagnostics.is_empty() {
        eprint!("{}", report.render());
    }
    let canonical = text
        .as_ref()
        .is_some_and(|text| text.as_bytes() == bytes && report.diagnostics.is_empty());
    (text, canonical)
}

fn format_stdin(cli: &Cli, widths: &mut Widths) -> Outcome {
    let name = cli
        .stdin_path
        .as_ref()
        .map_or("<stdin>".to_string(), |path| path.display().to_string());
    let mut bytes = Vec::new();
    if let Err(error) = io::stdin().read_to_end(&mut bytes) {
        eprintln!("error: cannot read standard input: {error}");
        return Outcome::Failed;
    }
    let dir = match stdin_dir(cli.stdin_path.as_deref()) {
        Ok(dir) => dir,
        Err(message) => {
            eprintln!("error: {message}");
            return Outcome::Failed;
        }
    };
    let Some(width) = widths.for_input(&name, &dir) else {
        return Outcome::Failed;
    };
    let (Some(text), canonical) = format(&name, &bytes, width) else {
        return Outcome::Failed;
    };
    if cli.check {
        if canonical {
            return Outcome::Done;
        }
        eprintln!("`{}` is not formatted", escape(&name));
        return Outcome::NotFormatted;
    }
    let mut stdout = io::stdout().lock();
    if let Err(error) = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        eprintln!("error: cannot write standard output: {error}");
        return Outcome::Failed;
    }
    Outcome::Done
}

/// Formats the file at `path`, as it was named on the command line, unless
/// its canonical path is in `seen`.
fn format_path(
    cli: &Cli,
    path: &Path,
    seen: &mut HashSet<PathBuf>,
    widths: &mut Widths,
) -> Outcome {
    let name = path.display().to_string();
    let shown = escape(&name);
    let error = |what: &str, error: io::Error| {
        eprintln!("error: cannot {what} `{shown}`: {error}");
        Outcome::Failed
    };
    // A file named through symbolic links is the file they lead to, which
    // is the one rewritten, so the links are kept.
    let file = match fs::canonicalize(path) {
        Ok(file) => file,
        Err(e) => return error("read", e),
    };
    if !seen.insert(file.clone()) {
        return Outcome::Done;
    }
    let metadata = match fs::metadata(&file) {
        Ok(metadata) => metadata,
        Err(e) => return error("read", e),
    };
    if !metadata.is_file() {
        eprintln!("error: `{shown}` is not a regular file");
        return Outcome::Failed;
    }
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) => return error("read", e),
    };
    // The canonical file's directory decides which `qv.toml` applies.
    let dir = file.parent().unwrap_or(Path::new("/"));
    let Some(width) = widths.for_input(&name, dir) else {
        return Outcome::Failed;
    };
    let (Some(text), canonical) = format(&name, &bytes, width) else {
        return Outcome::Failed;
    };

    if cli.check {
        if canonical {
            return Outcome::Done;
        }
        eprintln!("`{shown}` is not formatted");
        return Outcome::NotFormatted;
    }
    if text.as_bytes() == bytes.as_slice() {
        return Outcome::Done;
    }
    let links = match hard_links(&file, &metadata) {
        Ok(links) => links,
        Err(e) => return error("read", e),
    };
    if links > 1 {
        eprintln!(
            "error: cannot rewrite `{shown}`, which has {links} hard links\n  \
             = note: replacing it would leave its other names with the old source; \
             format it through standard input and output instead"
        );
        return Outcome::Failed;
    }
    match replace(&file, text.as_bytes(), metadata.permissions()) {
        Ok(()) => Outcome::Done,
        Err(e) => error("write", e),
    }
}

/// How many names, or hard links, the file at `file` has.
#[cfg(unix)]
fn hard_links(_: &Path, metadata: &fs::Metadata) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(metadata.nlink())
}

/// How many names, or hard links, the file at `file` has. Stable Rust does
/// not give the count on Windows, so it is read from the file's handle, as
/// `GetFileInformationByHandle` gives it.
#[cfg(windows)]
fn hard_links(file: &Path, _: &fs::Metadata) -> io::Result<u64> {
    let handle = fs::File::open(file)?;
    Ok(winapi_util::file::information(&handle)?.number_of_links())
}

/// Replaces the file at `file` with `contents`, given `permissions`, by
/// writing a new file beside it and renaming it over the old, so the file
/// is either the old or the new, never part of each.
fn replace(file: &Path, contents: &[u8], permissions: fs::Permissions) -> io::Result<()> {
    let (temp, mut out) = create_temporary(file)?;
    let written = out
        .write_all(contents)
        .and_then(|()| out.set_permissions(permissions))
        .and_then(|()| out.sync_all());
    drop(out);
    let result = written.and_then(|()| fs::rename(&temp, file));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Creates a new, empty file beside `file`, for its replacement. On Unix,
/// only its owner may read or write it, whatever the umask, so that the
/// source written to it is never readable by anyone the original file
/// does not allow; its permissions become the original's only once the
/// source is written.
fn create_temporary(file: &Path) -> io::Result<(PathBuf, fs::File)> {
    let dir = file.parent().unwrap_or(Path::new("."));
    let base = file.file_name().unwrap_or_default().to_string_lossy();
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut attempt = 0;
    loop {
        let temp = dir.join(format!(".{base}.qvfmt-{}-{attempt}", std::process::id()));
        match options.open(&temp) {
            Ok(out) => return Ok((temp, out)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempt < 100 => attempt += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn temporary_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/qvfmt-temporary");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (temp, out) = create_temporary(&dir.join("game.qv")).unwrap();
        // A umask can only take permissions away, so whatever it is, no one
        // but the owner may read the file.
        let mode = out.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
        assert_eq!(temp.parent(), Some(dir.as_path()));
        fs::remove_file(temp).unwrap();
    }
}
