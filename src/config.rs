//! Reads `qv.toml`, the project file shared by Questive's tools (see
//! `docs/qvfmt.md`). Each tool reads its own section and ignores the
//! others; `qvfmt` reads `[fmt]`, whose only setting is `max_width`, and
//! `qvc --run` reads `[run]`, also from a file of the user's own.

use std::borrow::Cow;
use std::io;
use std::path::{Component, Path, PathBuf};

use clap::ValueEnum;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::diagnostic::{Diagnostic, Report};
use crate::run::RunnerName;
use crate::source::{DecodeError, Local, SourceFile, SourceMap};

/// The name of the project file.
pub const FILE_NAME: &str = "qv.toml";

/// The narrowest `max_width` allowed.
pub const MIN_MAX_WIDTH: usize = 40;

/// The widest `max_width` allowed.
pub const MAX_MAX_WIDTH: usize = 1000;

/// Whether `path` is a file, or a link to one. A link that leads nowhere is an
/// error, unlike a path with nothing there.
pub fn is_file(path: &Path) -> io::Result<bool> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if std::fs::symlink_metadata(path).is_ok() {
                Err(error)
            } else {
                Ok(false)
            }
        }
        Err(error) => Err(error),
    }
}

/// The nearest `qv.toml`: in `dir`, or else in its nearest ancestor that
/// has one, or `None` if there is none. Only a file, or a symbolic link to
/// one, counts; a directory or anything else named `qv.toml` is passed
/// over.
///
/// A `qv.toml` that cannot be looked at, such as a link to a file that
/// cannot be reached, or a broken link, is an error, with its path, rather
/// than passed over for one further up that might give other settings.
pub fn find(dir: &Path) -> Result<Option<PathBuf>, (PathBuf, io::Error)> {
    for dir in dir.ancestors() {
        let path = dir.join(FILE_NAME);
        match is_file(&path) {
            Ok(true) => return Ok(Some(path)),
            Ok(false) => {}
            Err(error) => return Err((path, error)),
        }
    }
    Ok(None)
}

/// The user's home directory, or `None` if the environment does not tell. One
/// that is not absolute does not count, as it would depend on the current
/// directory.
pub fn home_dir() -> Option<PathBuf> {
    std::env::home_dir().filter(|home| home.is_absolute())
}

/// Where the user's own `qv.toml` would be, or `None` if the environment does
/// not tell. It has what belongs to one person or computer, not to a project.
pub fn user_file() -> Option<PathBuf> {
    // One that is not absolute is to be ignored, by the XDG specification, and
    // would depend on the current directory.
    let variable = |name| {
        let path = PathBuf::from(std::env::var_os(name)?);
        path.is_absolute().then_some(path)
    };
    let settings = if cfg!(windows) {
        variable("APPDATA")
    } else if cfg!(target_os = "macos") {
        home_dir().map(|home| home.join("Library/Application Support"))
    } else {
        variable("XDG_CONFIG_HOME").or_else(|| home_dir().map(|home| home.join(".config")))
    };
    Some(settings?.join("questive").join(FILE_NAME))
}

/// A path as messages show it: relative to the current directory if it is
/// in it, and otherwise whole.
pub fn shown_path(path: &Path) -> String {
    let relative = std::env::current_dir()
        .and_then(std::fs::canonicalize)
        .ok()
        .and_then(|cwd| path.strip_prefix(cwd).ok().map(Path::to_path_buf));
    relative
        .unwrap_or_else(|| path.to_path_buf())
        .display()
        .to_string()
}

/// A problem, with its place in the file.
type Problem = (std::ops::Range<usize>, Diagnostic);

/// Reads the section `section` of the `qv.toml` named `name`, with contents
/// `bytes`, giving each of its settings to `setting`, which adds any problem
/// to the list. `example` is what to write in the section. A file that is not
/// valid TOML, or that has problems, gives a report of them all.
fn read_section(
    name: &str,
    bytes: &[u8],
    section: &str,
    example: &str,
    mut setting: impl FnMut(&Spanned<Cow<str>>, &Spanned<DeValue>, &mut Vec<Problem>),
) -> Result<(), Report> {
    let file = SourceFile::decode(name, bytes).map_err(DecodeError::into_report)?;
    let files = SourceMap::from(file);
    let text = files.main().text();
    let at = |range: std::ops::Range<usize>| {
        files.span(files.main_id(), Local::new(range.start, range.end))
    };
    let document = match DeTable::parse(text) {
        Ok(document) => document,
        Err(error) => {
            let mut diagnostic = Diagnostic::error(format!(
                "`{name}` is not valid TOML: {}",
                error.message().trim_end()
            ));
            if let Some(range) = error.span() {
                diagnostic = diagnostic.with_span(at(range));
            }
            return Err(Report::new(files, vec![diagnostic]));
        }
    };

    let mut problems = Vec::new();
    let found = document
        .get_ref()
        .iter()
        .find(|(key, _)| key.get_ref().as_ref() == section);
    if let Some((_, found)) = found {
        match found.get_ref() {
            DeValue::Table(table) => {
                for (key, value) in table {
                    setting(key, value, &mut problems);
                }
            }
            _ => problems.push((
                found.span(),
                Diagnostic::error(format!("`{section}` must be a table")).with_note(format!(
                    "write a `[{section}]` section, with `{example}` in it"
                )),
            )),
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    let diagnostics = problems
        .into_iter()
        .map(|(range, diagnostic)| diagnostic.with_span(at(range)))
        .collect();
    Err(Report::new(files, diagnostics))
}

/// The `max_width` that the `qv.toml` named `name`, with contents `bytes`,
/// sets in its `[fmt]` section, or `None` if it sets none. A file that is
/// not valid TOML, or whose `[fmt]` is not as `qvfmt` expects, gives a
/// report of every problem, at its place in the file.
pub fn fmt_max_width(name: &str, bytes: &[u8]) -> Result<Option<usize>, Report> {
    let mut max_width = None;
    let example = "max_width = N";
    read_section(
        name,
        bytes,
        "fmt",
        example,
        |key, value, problems| match key.get_ref().as_ref() {
            "max_width" => match width(value) {
                Ok(width) => max_width = Some(width),
                Err(diagnostic) => problems.push((value.span(), diagnostic)),
            },
            other => problems.push((
                key.span(),
                Diagnostic::error(format!("unknown setting `{other}` in `[fmt]`"))
                    .with_note("`[fmt]` has one setting, `max_width`"),
            )),
        },
    )?;
    Ok(max_width)
}

/// What a `qv.toml` sets for `qvc --run`, in its `[run]` section.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RunSettings {
    pub runner: Option<RunnerName>,
    pub windowed: Option<bool>,
    paths: Vec<(RunnerName, RunnerPaths)>,
}

/// Where a runner's programs are, on the user's computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunnerPaths {
    pub interpreter: Option<PathBuf>,
    pub runner_path: Option<PathBuf>,
}

impl RunSettings {
    /// The paths set for `runner`.
    pub fn paths(&self, runner: RunnerName) -> RunnerPaths {
        let found = self.paths.iter().find(|(name, _)| *name == runner);
        found.map(|(_, paths)| paths.clone()).unwrap_or_default()
    }
}

/// Whose `qv.toml` is read, which decides what it may set.
///
/// A project's comes with the project, which can be someone else's. It must
/// not choose what is run on the user's computer, so it cannot give paths.
#[derive(Clone, Copy, Debug)]
pub enum Owner<'a> {
    /// The project. `user_file` names the user's own file, for messages.
    Project { user_file: &'a str },
    /// The user, whose home directory is `home`.
    User { home: Option<&'a Path> },
}

/// What the `qv.toml` named `name`, with contents `bytes`, sets for
/// `qvc --run`. Problems are reported as by [`fmt_max_width`].
pub fn run_settings(name: &str, bytes: &[u8], owner: Owner) -> Result<RunSettings, Report> {
    let mut settings = RunSettings::default();
    let example = "runner = \"scummvm\"";
    read_section(name, bytes, "run", example, |key, value, problems| {
        let name = key.get_ref().as_ref();
        let runner = RunnerName::from_str(name, false).ok();
        match (name, owner) {
            ("runner", _) => match runner_name(value) {
                Ok(runner) => settings.runner = Some(runner),
                Err(diagnostic) => problems.push((value.span(), diagnostic)),
            },
            ("windowed", _) => match value.get_ref() {
                DeValue::Boolean(windowed) => settings.windowed = Some(*windowed),
                _ => problems.push((
                    value.span(),
                    Diagnostic::error("`windowed` must be `true` or `false`"),
                )),
            },
            (_, Owner::Project { user_file })
                if runner.is_some() || ["interpreter", "runner_path"].contains(&name) =>
            {
                problems.push((
                    key.span(),
                    Diagnostic::error(format!("a project's `qv.toml` cannot set `{name}`"))
                        .with_note(format!(
                            "paths to programs are for your own settings, in `{user_file}`, \
                             so that a project cannot choose what runs on your computer"
                        )),
                ));
            }
            (_, Owner::User { home }) if runner.is_some() => {
                let runner = runner.expect("just checked");
                let paths = runner_paths(runner, name, value, home, problems);
                settings.paths.push((runner, paths));
            }
            ("interpreter" | "runner_path", _) => problems.push((
                key.span(),
                Diagnostic::error(format!("`{name}` must be set for one runner"))
                    .with_note("write it in that runner's section, such as `[run.sierra]`"),
            )),
            _ => problems.push((
                key.span(),
                Diagnostic::error(format!("unknown setting `{name}` in `[run]`"))
                    .with_note("`[run]` has the settings `runner` and `windowed`"),
            )),
        }
    })?;
    Ok(settings)
}

/// A `runner` setting's value, or an error to place at it.
fn runner_name(value: &Spanned<DeValue>) -> Result<RunnerName, Diagnostic> {
    if let DeValue::String(name) = value.get_ref()
        && let Ok(runner) = RunnerName::from_str(name, false)
    {
        return Ok(runner);
    }
    let names: Vec<_> = RunnerName::value_variants()
        .iter()
        .map(|runner| format!("`\"{}\"`", runner.name()))
        .collect();
    Err(Diagnostic::error(format!(
        "`runner` must be one of {}",
        names.join(", ")
    )))
}

/// The paths in the section of `runner`, which is called `name`.
fn runner_paths(
    runner: RunnerName,
    name: &str,
    value: &Spanned<DeValue>,
    home: Option<&Path>,
    problems: &mut Vec<Problem>,
) -> RunnerPaths {
    let mut paths = RunnerPaths::default();
    let DeValue::Table(table) = value.get_ref() else {
        problems.push((
            value.span(),
            Diagnostic::error(format!("`{name}` must be a table"))
                .with_note(format!("write a `[run.{name}]` section")),
        ));
        return paths;
    };
    for (key, value) in table {
        let setting = key.get_ref().as_ref();
        let place = match setting {
            "interpreter" if runner != RunnerName::Scummvm => &mut paths.interpreter,
            "runner_path" => &mut paths.runner_path,
            _ => {
                let has = match runner {
                    RunnerName::Scummvm => "one setting, `runner_path`",
                    _ => "the settings `interpreter` and `runner_path`",
                };
                problems.push((
                    key.span(),
                    Diagnostic::error(format!("unknown setting `{setting}` in `[run.{name}]`"))
                        .with_note(format!("`[run.{name}]` has {has}")),
                ));
                continue;
            }
        };
        match full_path(setting, value, home) {
            Ok(path) => *place = Some(path),
            Err(diagnostic) => problems.push((value.span(), diagnostic)),
        }
    }
    paths
}

/// The value of `setting`, a path that does not depend on the current
/// directory, or an error to place at it. `~` is the user's home directory.
fn full_path(
    setting: &str,
    value: &Spanned<DeValue>,
    home: Option<&Path>,
) -> Result<PathBuf, Diagnostic> {
    let DeValue::String(text) = value.get_ref() else {
        return Err(Diagnostic::error(format!("`{setting}` must be a string")));
    };
    let mut parts = Path::new(text.as_ref()).components();
    if parts.next() == Some(Component::Normal("~".as_ref())) {
        let home = home.ok_or_else(|| Diagnostic::error("your home directory is not known"))?;
        let path = home.join(parts.as_path());
        // On Windows, what follows can name a drive, which replaces the home
        // directory, and need not be a full path.
        if path.is_absolute() && path.starts_with(home) {
            return Ok(path);
        }
        return Err(Diagnostic::error(format!(
            "`{setting}` is not a full path in your home directory"
        )));
    }
    let path = PathBuf::from(text.as_ref());
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(
            Diagnostic::error(format!("`{setting}` must be a full path"))
                .with_note("it can start with `~/`, for your home directory"),
        )
    }
}

/// A `max_width` setting's value, or an error to place at it.
fn width(value: &Spanned<DeValue>) -> Result<usize, Diagnostic> {
    let range = format!("from {MIN_MAX_WIDTH} to {MAX_MAX_WIDTH}");
    let DeValue::Integer(integer) = value.get_ref() else {
        return Err(Diagnostic::error("`max_width` must be an integer")
            .with_note(format!("give a number of columns {range}")));
    };
    let parsed = i64::from_str_radix(integer.as_str(), integer.radix()).ok();
    match parsed.and_then(|n| usize::try_from(n).ok()) {
        Some(n) if (MIN_MAX_WIDTH..=MAX_MAX_WIDTH).contains(&n) => Ok(n),
        _ => Err(Diagnostic::error(format!("`max_width` must be {range}"))
            .with_label(format!("this is {integer}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width_of(text: &str) -> Result<Option<usize>, String> {
        fmt_max_width("qv.toml", text.as_bytes()).map_err(|report| report.render())
    }

    #[test]
    fn settings() {
        assert_eq!(width_of(""), Ok(None));
        assert_eq!(width_of("[fmt]\nmax_width = 120\n"), Ok(Some(120)));
        assert_eq!(width_of("[fmt]\nmax_width = 40"), Ok(Some(40)));
        assert_eq!(width_of("[fmt]\nmax_width = 1_000"), Ok(Some(1000)));
        assert_eq!(width_of("fmt.max_width = 0x50"), Ok(Some(80)));
        assert_eq!(width_of("fmt = { max_width = 90 }"), Ok(Some(90)));
        // A `[fmt]` with no settings, and other sections, change nothing.
        assert_eq!(width_of("[fmt]\n"), Ok(None));
        assert_eq!(
            width_of("title = \"x\"\n[lint]\nstrict = true\nmax_width = 7\n[build.agi]\nv = 2\n"),
            Ok(None)
        );
        // A byte-order mark is ignored.
        assert_eq!(
            fmt_max_width("qv.toml", b"\xEF\xBB\xBF[fmt]\nmax_width = 80").unwrap(),
            Some(80)
        );
    }

    #[test]
    fn errors_are_located() {
        let cases = [
            ("[fmt\nmax_width = 80", "is not valid TOML", "qv.toml:1:"),
            (
                "[fmt]\nmax_width = 80\nmax_width = 90",
                "is not valid TOML",
                "qv.toml:3:",
            ),
            ("fmt = 3", "`fmt` must be a table", "qv.toml:1:7"),
            (
                "[fmt]\nmax_width = \"80\"",
                "`max_width` must be an integer",
                "qv.toml:2:13",
            ),
            (
                "[fmt]\nmax_width = 80.0",
                "`max_width` must be an integer",
                "qv.toml:2:13",
            ),
            (
                "[fmt]\nmax_width = 39",
                "`max_width` must be from 40 to 1000",
                "qv.toml:2:13",
            ),
            (
                "[fmt]\nmax_width = 1001",
                "`max_width` must be from 40 to 1000",
                "qv.toml:2:13",
            ),
            (
                "[fmt]\nmax_width = -80",
                "`max_width` must be from 40 to 1000",
                "qv.toml:2:13",
            ),
            (
                "[fmt]\nmax_width = 99999999999999999999",
                "`max_width` must be from 40 to 1000",
                "qv.toml:2:13",
            ),
            (
                "[fmt]\nindent = 2",
                "unknown setting `indent` in `[fmt]`",
                "qv.toml:2:1",
            ),
        ];
        for (text, message, place) in cases {
            let rendered = width_of(text).unwrap_err();
            assert!(rendered.contains(message), "{text}: {rendered}");
            assert!(rendered.contains(place), "{text}: {rendered}");
        }
        // Every problem is reported.
        let report =
            fmt_max_width("qv.toml", b"[fmt]\nindent = 2\nmax_width = 7\ntabs = 1").unwrap_err();
        assert_eq!(report.diagnostics.len(), 3);
        // Invalid UTF-8 is an error at its first invalid byte.
        let rendered = fmt_max_width("qv.toml", b"[fmt]\n\xFF")
            .unwrap_err()
            .render();
        assert!(rendered.contains("not valid UTF-8"), "{rendered}");
    }

    fn project(text: &str) -> Result<RunSettings, String> {
        let owner = Owner::Project {
            user_file: "my/qv.toml",
        };
        run_settings("qv.toml", text.as_bytes(), owner).map_err(|report| report.render())
    }

    fn user(text: &str) -> Result<RunSettings, String> {
        // A full path on Windows too.
        let home = std::env::temp_dir();
        let owner = Owner::User { home: Some(&home) };
        run_settings("qv.toml", text.as_bytes(), owner).map_err(|report| report.render())
    }

    #[test]
    fn run_settings_of_a_project_and_a_user() {
        for read in [project, user] {
            assert_eq!(read(""), Ok(RunSettings::default()));
            assert_eq!(read("[fmt]\nmax_width = 7"), Ok(RunSettings::default()));
            let settings = read("[run]\nrunner = \"sierra\"\nwindowed = false").unwrap();
            assert_eq!(settings.runner, Some(RunnerName::Sierra));
            assert_eq!(settings.windowed, Some(false));
        }
        let full = std::env::temp_dir().join("dosbox-x");
        let settings = user(&format!(
            "[run.sierra]\ninterpreter = \"~/games/sq2\"\nrunner_path = '{}'\n\
             [run.scummvm]\nrunner_path = \"~/scummvm\"",
            full.display()
        ))
        .unwrap();
        let sierra = settings.paths(RunnerName::Sierra);
        let home = std::env::temp_dir();
        assert_eq!(sierra.interpreter, Some(home.join("games/sq2")));
        assert_eq!(sierra.runner_path, Some(full));
        let scummvm = settings.paths(RunnerName::Scummvm);
        assert_eq!(scummvm.runner_path, Some(home.join("scummvm")));
        assert_eq!(settings.paths(RunnerName::Agi16), RunnerPaths::default());
    }

    /// Whatever a path starts with, it must not depend on the current
    /// directory.
    #[test]
    fn paths_in_a_home_directory_are_full() {
        let text = |path: &str| format!("[run.scummvm]\nrunner_path = '{path}'");
        let read = |home: Option<&Path>, path: &str| {
            run_settings("qv.toml", text(path).as_bytes(), Owner::User { home })
                .map(|settings| settings.paths(RunnerName::Scummvm).runner_path.unwrap())
                .map_err(|report| report.render())
        };
        let message = "`runner_path` is not a full path in your home directory";
        let relative = read(Some(Path::new("home")), "~/scummvm").unwrap_err();
        assert!(relative.contains(message), "{relative}");
        let unknown = read(None, "~/scummvm").unwrap_err();
        assert!(unknown.contains("home directory is not known"), "{unknown}");
        let home = std::env::temp_dir();
        assert_eq!(read(Some(&home), "~//bin/x"), Ok(home.join("bin/x")));
        if cfg!(windows) {
            for path in ["~/Z:x", "~/Z:/x", "~\\Z:x"] {
                let drive = read(Some(&home), path).unwrap_err();
                assert!(drive.contains(message), "{path}: {drive}");
            }
            for path in ["Z:x", "/x"] {
                let drive = read(Some(&home), path).unwrap_err();
                assert!(drive.contains("must be a full path"), "{path}: {drive}");
            }
        }
    }

    #[test]
    fn run_errors_are_located() {
        let either = [
            ("run = 3", "`run` must be a table", "qv.toml:1:7"),
            (
                "[run]\nrunner = \"dosbox\"",
                "`runner` must be one of `\"scummvm\"`, `\"sierra\"`, `\"agi16\"`",
                "qv.toml:2:10",
            ),
            (
                "[run]\nrunner = 1",
                "`runner` must be one of",
                "qv.toml:2:10",
            ),
            (
                "[run]\nwindowed = \"yes\"",
                "`windowed` must be `true` or `false`",
                "qv.toml:2:12",
            ),
            (
                "[run]\nfullscreen = true",
                "unknown setting `fullscreen` in `[run]`",
                "qv.toml:2:1",
            ),
        ];
        let check = |rendered: String, message: &str, place: &str| {
            assert!(rendered.contains(message), "{rendered}");
            assert!(rendered.contains(place), "{rendered}");
        };
        for (text, message, place) in either {
            check(project(text).unwrap_err(), message, place);
            check(user(text).unwrap_err(), message, place);
        }
        // Whatever it is, a project cannot say which program to run.
        for (text, name, place) in [
            ("[run]\ninterpreter = \"/x\"", "interpreter", "qv.toml:2:1"),
            ("[run]\nrunner_path = \"/x\"", "runner_path", "qv.toml:2:1"),
            (
                "[run.scummvm]\nrunner_path = \"/x\"",
                "scummvm",
                "qv.toml:1:6",
            ),
            ("run.sierra.interpreter = \"/x\"", "sierra", "qv.toml:1:5"),
            ("[run]\nagi16 = 1", "agi16", "qv.toml:2:1"),
        ] {
            let rendered = project(text).unwrap_err();
            assert!(rendered.contains("my/qv.toml"), "{rendered}");
            let message = format!("a project's `qv.toml` cannot set `{name}`");
            check(rendered, &message, place);
        }
        for (text, message, place) in [
            (
                "[run]\ninterpreter = \"~/sq2\"",
                "`interpreter` must be set for one runner",
                "qv.toml:2:1",
            ),
            (
                "[run]\nsierra = 1",
                "`sierra` must be a table",
                "qv.toml:2:10",
            ),
            (
                "[run.sierra]\ninterpreter = \"sq2\"",
                "`interpreter` must be a full path",
                "qv.toml:2:15",
            ),
            (
                "[run.agi16]\nrunner_path = \"~me/x\"",
                "`runner_path` must be a full path",
                "qv.toml:2:15",
            ),
            (
                "[run.agi16]\ninterpreter = 1",
                "`interpreter` must be a string",
                "qv.toml:2:15",
            ),
            (
                "[run.scummvm]\ninterpreter = \"~/sq2\"",
                "unknown setting `interpreter` in `[run.scummvm]`",
                "qv.toml:2:1",
            ),
        ] {
            check(user(text).unwrap_err(), message, place);
        }
    }

    #[test]
    fn the_nearest_file_is_found() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/config-tests");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/world/caves")).unwrap();
        std::fs::write(root.join(FILE_NAME), "").unwrap();
        std::fs::write(root.join("game").join(FILE_NAME), "").unwrap();
        // A directory named `qv.toml` is passed over.
        std::fs::create_dir(root.join("game/world").join(FILE_NAME)).unwrap();
        let found = |dir: &Path| find(dir).map_err(|(path, error)| (path, error.kind()));
        assert_eq!(
            found(&root.join("game/world/caves")),
            Ok(Some(root.join("game").join(FILE_NAME)))
        );
        assert_eq!(
            found(&root.join("game")),
            Ok(Some(root.join("game").join(FILE_NAME)))
        );
        assert_eq!(found(&root), Ok(Some(root.join(FILE_NAME))));
    }

    #[cfg(unix)]
    #[test]
    fn a_qv_toml_that_cannot_be_looked_at_is_an_error() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/config-errors");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/locked")).unwrap();
        std::fs::write(root.join(FILE_NAME), "").unwrap();
        // A broken link is not passed over for the `qv.toml` above it.
        symlink("nowhere.toml", root.join("game").join(FILE_NAME)).unwrap();
        let local = root.join("game").join(FILE_NAME);
        assert!(matches!(find(&root.join("game")), Err((path, _)) if path == local));
        // Nor is a link into a directory that cannot be searched.
        std::fs::remove_file(&local).unwrap();
        std::fs::write(root.join("game/locked/real.toml"), "").unwrap();
        symlink("locked/real.toml", &local).unwrap();
        let locked = root.join("game/locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Someone who can read anything, such as root, is not stopped.
        let reachable = std::fs::metadata(&local).is_ok();
        let result = find(&root.join("game"));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        if !reachable {
            let (path, error) = result.unwrap_err();
            assert_eq!(path, local);
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        }
    }
}
