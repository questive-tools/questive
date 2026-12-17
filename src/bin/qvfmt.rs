//! `qvfmt`, the Questive source formatter (see `docs/qvfmt.md`).

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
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

    /// The path standard input is shown as in messages
    #[arg(long, value_name = "PATH", conflicts_with = "files")]
    stdin_path: Option<PathBuf>,

    /// Questive source files to format in place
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
    if cli.files.is_empty() {
        return format_stdin(cli);
    }
    let mut seen = HashSet::new();
    let mut worst = Outcome::Done;
    for path in &cli.files {
        worst = worst.max(format_path(cli, path, &mut seen));
    }
    worst
}

/// Formats the bytes of an input named `name`, reporting its diagnostics.
/// Returns the formatted text, if any, and whether it is canonical: the
/// same as the input, with no tab in a string literal.
fn format(name: &str, bytes: &[u8]) -> (Option<String>, bool) {
    let (text, report) = format_source(name, bytes, DEFAULT_MAX_WIDTH);
    if !report.diagnostics.is_empty() {
        eprint!("{}", report.render());
    }
    let canonical = text
        .as_ref()
        .is_some_and(|text| text.as_bytes() == bytes && report.diagnostics.is_empty());
    (text, canonical)
}

fn format_stdin(cli: &Cli) -> Outcome {
    let name = cli
        .stdin_path
        .as_ref()
        .map_or("<stdin>".to_string(), |path| path.display().to_string());
    let mut bytes = Vec::new();
    if let Err(error) = io::stdin().read_to_end(&mut bytes) {
        eprintln!("error: cannot read standard input: {error}");
        return Outcome::Failed;
    }
    let (Some(text), canonical) = format(&name, &bytes) else {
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
fn format_path(cli: &Cli, path: &Path, seen: &mut HashSet<PathBuf>) -> Outcome {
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
    if metadata.is_dir() {
        eprintln!(
            "error: `{shown}` is a directory\n  \
             = note: name the source files in it; formatting whole directories is not \
             supported yet"
        );
        return Outcome::Failed;
    }
    if !metadata.is_file() {
        eprintln!("error: `{shown}` is not a regular file");
        return Outcome::Failed;
    }
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) => return error("read", e),
    };
    let (Some(text), canonical) = format(&name, &bytes) else {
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
