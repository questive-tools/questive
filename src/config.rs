//! Reads `qv.toml`, the project file shared by Questive's tools (see
//! `docs/qvfmt.md`). Each tool reads its own section and ignores the
//! others; `qvfmt` reads `[fmt]`, whose only setting is `max_width`.

use std::io;
use std::path::{Path, PathBuf};

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::diagnostic::{Diagnostic, Report};
use crate::source::{DecodeError, Local, SourceFile, SourceMap};

/// The name of the project file.
pub const FILE_NAME: &str = "qv.toml";

/// The narrowest `max_width` allowed.
pub const MIN_MAX_WIDTH: usize = 40;

/// The widest `max_width` allowed.
pub const MAX_MAX_WIDTH: usize = 1000;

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
        match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => return Ok(Some(path)),
            Ok(_) => {}
            // Nothing there, unless it is a link that leads nowhere.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if std::fs::symlink_metadata(&path).is_ok() {
                    return Err((path, error));
                }
            }
            Err(error) => return Err((path, error)),
        }
    }
    Ok(None)
}

/// The `max_width` that the `qv.toml` named `name`, with contents `bytes`,
/// sets in its `[fmt]` section, or `None` if it sets none. A file that is
/// not valid TOML, or whose `[fmt]` is not as `qvfmt` expects, gives a
/// report of every problem, at its place in the file.
pub fn fmt_max_width(name: &str, bytes: &[u8]) -> Result<Option<usize>, Report> {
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

    let mut diagnostics = Vec::new();
    let mut max_width = None;
    let fmt = document
        .get_ref()
        .iter()
        .find(|(key, _)| key.get_ref().as_ref() == "fmt");
    if let Some((_, fmt)) = fmt {
        match fmt.get_ref() {
            DeValue::Table(table) => {
                for (key, value) in table {
                    match key.get_ref().as_ref() {
                        "max_width" => match width(value) {
                            Ok(width) => max_width = Some(width),
                            Err(diagnostic) => {
                                diagnostics.push(diagnostic.with_span(at(value.span())))
                            }
                        },
                        other => diagnostics.push(
                            Diagnostic::error(format!("unknown setting `{other}` in `[fmt]`"))
                                .with_span(at(key.span()))
                                .with_note("`[fmt]` has one setting, `max_width`"),
                        ),
                    }
                }
            }
            _ => diagnostics.push(
                Diagnostic::error("`fmt` must be a table")
                    .with_span(at(fmt.span()))
                    .with_note("write a `[fmt]` section, with `max_width = N` in it"),
            ),
        }
    }
    if diagnostics.is_empty() {
        Ok(max_width)
    } else {
        Err(Report::new(files, diagnostics))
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
