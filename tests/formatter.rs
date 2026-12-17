//! Formats every Questive source in the repository, and checks that
//! formatting is idempotent and that each game compiles to the same files
//! from its formatted source.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use questive::agi::OutputFile;
use questive::config;
use questive::formatter::{DEFAULT_MAX_WIDTH, format_source};
use questive::load::{Host, Main};
use questive::{FsHost, FsResources, Report};

/// Every `.qv` file under `dir`, in a fixed order.
fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "qv") {
            found.push(path);
        }
    }
}

/// The width the file at `file` is formatted to, from its `qv.toml` as
/// `qvfmt` finds it, such as the tutorial's 80 columns.
fn width(file: &Path) -> usize {
    let dir = fs::canonicalize(file)
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let Some(path) = config::find(&dir)
        .unwrap_or_else(|(path, error)| panic!("cannot read `{}`: {error}", path.display()))
    else {
        return DEFAULT_MAX_WIDTH;
    };
    let name = path.display().to_string();
    config::fmt_max_width(&name, &fs::read(&path).unwrap())
        .unwrap_or_else(|report| panic!("{}", report.render()))
        .unwrap_or(DEFAULT_MAX_WIDTH)
}

/// Formats the source text of the file at `file`, which must succeed.
fn format(file: &Path, name: &str, text: &str) -> String {
    let (formatted, report) = format_source(name, text.as_bytes(), width(file));
    formatted.unwrap_or_else(|| panic!("{}", report.render()))
}

/// Reads source files from disk, formatted if `formatted` is set.
struct Sources {
    disk: FsHost,
    formatted: bool,
}

impl Host for Sources {
    fn read_source(&mut self, path: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        let (identity, bytes) = self.disk.read_source(path)?;
        if !self.formatted {
            return Ok((identity, bytes));
        }
        let text = String::from_utf8(bytes).unwrap();
        let formatted = format(&identity, path, &text);
        Ok((identity, formatted.into_bytes()))
    }
}

/// Compiles the game whose main file is `path`, from its source as it is
/// or formatted.
fn compile(path: &Path, formatted: bool) -> (Option<Vec<OutputFile>>, Report) {
    let (disk, identity) = FsHost::new(path).unwrap();
    let text = fs::read_to_string(&identity).unwrap();
    let name = path.display().to_string();
    let bytes = if formatted {
        format(&identity, &name, &text)
    } else {
        text
    };
    let main = Main {
        name: &name,
        identity,
        bytes: bytes.as_bytes(),
    };
    let mut read = FsResources::new(
        questive::agi::MAX_RESOURCE_LEN,
        questive::agi::view::frames::MAX_FRAME_LEN,
    );
    questive::compile_program(main, &mut Sources { disk, formatted }, &mut read)
}

#[test]
fn repository_sources_format_to_the_same_games() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    let mut found = Vec::new();
    sources(&docs, &mut found);
    assert!(found.len() > 20, "found only {} sources", found.len());
    let mut games = 0;
    for path in &found {
        let text = fs::read_to_string(path).unwrap();
        let name = path.display().to_string();
        let once = format(path, &name, &text);
        assert_eq!(format(path, &name, &once), once, "{name} is not idempotent");

        // A file that compiles on its own is a game's main file: imported
        // files are compiled through it.
        let (Some(before), _) = compile(path, false) else {
            continue;
        };
        games += 1;
        let (after, report) = compile(path, true);
        let after = after.unwrap_or_else(|| panic!("{name}: {}", report.render()));
        assert_eq!(before, after, "{name} compiles differently once formatted");
    }
    assert!(games >= 14, "only {games} games compiled");
}
