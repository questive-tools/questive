//! The Questive compiler for web pages, which compiles a project held in
//! memory. `qvc.js` is its JavaScript side.
//!
//! The two pass messages, each a list of byte strings, with the length of
//! each before it as a little-endian `u32`:
//!
//! - to compile: the path of the main source file, then the path and
//!   contents of each file in the project;
//! - the result: `ok` or `error`, the diagnostics as `qvc` prints them, then
//!   the name and contents of each game file.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use questive::load::{Host, Main};
use questive::{Entry, EntryKind, FileKind, ResourceHost};

/// A project's files, by path from its root, with `/` as the separator.
pub type Project = BTreeMap<String, Vec<u8>>;

/// What compiling a project gives.
pub struct Compiled {
    /// The game files, by name, or `None` if there are errors.
    pub files: Option<Vec<(&'static str, Vec<u8>)>>,
    /// Errors and warnings, as `qvc` prints them.
    pub diagnostics: String,
}

fn not_found() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "there is no such file")
}

/// What the paths of the files in the directory at `path` start with. The
/// project's root is the empty path.
fn prefix(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!("{path}/")
    }
}

/// The files in the directory at `path` and below it, by path from there.
/// There are none if there is no such directory, as directories are only
/// known from the files in them.
fn files_in<'a>(project: &'a Project, path: &str) -> impl Iterator<Item = &'a str> {
    let prefix = prefix(path);
    project
        .range(prefix.clone()..)
        .map_while(move |(path, _)| path.strip_prefix(&prefix))
}

/// The path from the project's root of `path`, which is relative to `dir`.
///
/// As on a filesystem, what a path goes through has to be a directory which
/// exists, even if `..` leaves it again.
fn resolve(project: &Project, dir: &str, path: &str) -> io::Result<String> {
    let mut resolved = String::new();
    for part in dir.split('/').chain(path.split('/')) {
        if files_in(project, &resolved).next().is_none() {
            return Err(not_found());
        }
        match part {
            "" | "." => {}
            ".." if resolved.is_empty() => return Err(not_found()),
            ".." => resolved.truncate(resolved.rfind('/').unwrap_or(0)),
            _ => resolved = prefix(&resolved) + part,
        }
    }
    Ok(resolved)
}

/// Splits a path into its directory and name.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

struct Sources<'a> {
    project: &'a Project,
    dir: &'a str,
}

impl Host for Sources<'_> {
    fn read_source(&mut self, path: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        let path = resolve(self.project, self.dir, path)?;
        let bytes = self.project.get(&path).ok_or_else(not_found)?.clone();
        Ok((path.into(), bytes))
    }
}

struct Resources<'a>(&'a Project);

impl Resources<'_> {
    fn path(&self, dir: &Path, path: &str) -> io::Result<String> {
        // `Sources` made it from a string.
        resolve(self.0, dir.to_str().ok_or_else(not_found)?, path)
    }
}

impl ResourceHost for Resources<'_> {
    fn read(&mut self, dir: &Path, path: &str, kind: FileKind) -> io::Result<Vec<u8>> {
        // Just past the largest the AGI target accepts, as `qvc` reads, so
        // that declaring a huge file many times cannot use up the memory.
        let limit = match kind {
            FileKind::Resource => questive::agi::MAX_RESOURCE_LEN,
            FileKind::Frame => questive::agi::view::frames::MAX_FRAME_LEN,
        };
        let path = self.path(dir, path)?;
        let data = self.0.get(&path).ok_or_else(not_found)?;
        Ok(data[..data.len().min(limit + 1)].to_vec())
    }

    fn list(&mut self, dir: &Path, path: &str) -> io::Result<Vec<Entry>> {
        let path = self.path(dir, path)?;
        let names: BTreeSet<_> = files_in(self.0, &path)
            .map(|file| match file.split_once('/') {
                Some((name, _)) => (name, true),
                None => (file, false),
            })
            .collect();
        if names.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "there is no such directory",
            ));
        }
        Ok(names
            .into_iter()
            .map(|(name, is_dir)| Entry {
                name: name.to_owned(),
                kind: if is_dir {
                    EntryKind::Directory
                } else {
                    EntryKind::File
                },
            })
            .collect())
    }
}

/// Compiles the program whose main source file is at `main`.
pub fn compile(main: &str, project: &Project) -> Compiled {
    let Some(bytes) = project.get(main) else {
        return Compiled {
            files: None,
            diagnostics: format!(
                "error: cannot read `{}`: {}\n",
                questive::diagnostic::escape(main),
                not_found()
            ),
        };
    };
    let (dir, name) = split(main);
    let (files, report) = questive::compile_program(
        Main {
            name,
            identity: PathBuf::from(main),
            bytes,
        },
        &mut Sources { project, dir },
        &mut Resources(project),
    );
    Compiled {
        files: files.map(|files| files.into_iter().map(|f| (f.name, f.data)).collect()),
        diagnostics: if report.diagnostics.is_empty() {
            String::new()
        } else {
            report.render()
        },
    }
}

/// The byte strings of a message, or `None` if it is cut short.
fn decode(mut message: &[u8]) -> Option<Vec<&[u8]>> {
    let mut items = Vec::new();
    while !message.is_empty() {
        let (len, rest) = message.split_first_chunk()?;
        let (item, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        items.push(item);
        message = rest;
    }
    Some(items)
}

fn encode<'a>(items: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut message = Vec::new();
    for item in items {
        let len = u32::try_from(item.len()).expect("a wasm32 length");
        message.extend(len.to_le_bytes());
        message.extend(item);
    }
    message
}

/// Answers a message to compile with one of the result.
///
/// # Panics
///
/// If the message is not one that `qvc.js` makes.
pub fn answer(message: &[u8]) -> Vec<u8> {
    let items = decode(message).expect("a whole message");
    let text = |bytes: &[u8]| str::from_utf8(bytes).expect("a UTF-8 path").to_owned();
    let (main, files) = items.split_first().expect("a main file");
    let (files, rest) = files.as_chunks::<2>();
    assert!(rest.is_empty(), "each path has contents");
    let project = files
        .iter()
        .map(|[path, data]| (text(path), data.to_vec()))
        .collect();
    let compiled = compile(&text(main), &project);
    let status: &[u8] = if compiled.files.is_some() {
        b"ok"
    } else {
        b"error"
    };
    encode(
        [status, compiled.diagnostics.as_bytes()].into_iter().chain(
            compiled
                .files
                .iter()
                .flatten()
                .flat_map(|(name, data)| [name.as_bytes(), data]),
        ),
    )
}

/// What `qvc.js` calls. An instance is used once, so nothing is freed.
#[cfg(target_family = "wasm")]
mod exports {
    /// Allocates `len` bytes for a message.
    #[unsafe(no_mangle)]
    extern "C" fn qvc_alloc(len: usize) -> *mut u8 {
        vec![0; len].leak().as_mut_ptr()
    }

    /// Answers the message of `len` bytes at `message`. Returns the address
    /// of the answer, after its length as a `u32`.
    ///
    /// # Safety
    ///
    /// `message` is from `qvc_alloc(len)`.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn qvc_compile(message: *const u8, len: usize) -> *const u8 {
        // SAFETY: the caller's.
        let message = unsafe { std::slice::from_raw_parts(message, len) };
        let answer = super::answer(message);
        super::encode([answer.as_slice()]).leak().as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = "object ego {\n    location = hello;\n}\n\nroom hello {\n    on enter {\n        print(\"Hello\");\n        quit();\n    }\n}\n";

    fn project(files: &[(&str, &str)]) -> Project {
        files
            .iter()
            .map(|(path, text)| (path.to_string(), text.as_bytes().to_vec()))
            .collect()
    }

    #[test]
    fn paths_stay_in_the_project() {
        let project = project(&[("a/b/x", ""), ("a/c/d.agp", ""), ("d.agp", "")]);
        let resolve = |dir, path| resolve(&project, dir, path);
        assert_eq!(resolve("a/b", "../c/./d.agp").unwrap(), "a/c/d.agp");
        assert_eq!(resolve("", "d.agp").unwrap(), "d.agp");
        assert_eq!(resolve("a", "..").unwrap(), "");
        assert_eq!(resolve("", ".").unwrap(), "");
        assert!(resolve("a", "../../d.agp").is_err());
    }

    #[test]
    fn paths_go_through_directories() {
        let project = project(&[("a/x", ""), ("d.agp", "")]);
        let resolve = |path| resolve(&project, "", path);
        assert_eq!(resolve("a/../d.agp").unwrap(), "d.agp");
        assert!(resolve("missing/../d.agp").is_err());
        assert!(resolve("a/x/../../d.agp").is_err());
        assert!(resolve("d.agp/").is_err());
    }

    #[test]
    fn reads_are_bounded() {
        let project = Project::from([("a".to_owned(), vec![0; 3 << 20])]);
        let read = |kind| {
            let data = Resources(&project).read(Path::new(""), "a", kind);
            data.unwrap().len()
        };
        assert_eq!(
            read(FileKind::Resource),
            questive::agi::MAX_RESOURCE_LEN + 1
        );
        assert_eq!(
            read(FileKind::Frame),
            questive::agi::view::frames::MAX_FRAME_LEN + 1
        );
    }

    #[test]
    fn directories_are_listed() {
        let project = project(&[("a/v/1.png", ""), ("a/v/w/2.png", ""), ("a/vv/3.png", "")]);
        let list = |path| Resources(&project).list(Path::new("a"), path);
        let found = list("v/").unwrap();
        let names: Vec<_> = found.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["1.png", "w"]);
        assert!(matches!(found[0].kind, EntryKind::File));
        assert!(matches!(found[1].kind, EntryKind::Directory));
        assert!(list("x").is_err());
        // The project's root.
        let found = list("..").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "a");
    }

    #[test]
    fn the_standard_library_is_built_in() {
        let text = format!("use std::verbs::look;\n{HELLO}");
        // The project's own files do not take its place.
        let files = [("main.qv", text.as_str()), ("std/verbs/look.qv", "?")];
        let compiled = compile("main.qv", &project(&files));
        assert_eq!(compiled.diagnostics, "");
        assert!(compiled.files.is_some());
    }

    #[test]
    fn missing_files_are_reported() {
        let compiled = compile("game/main.qv", &project(&[]));
        assert!(compiled.files.is_none());
        assert_eq!(
            compiled.diagnostics,
            "error: cannot read `game/main.qv`: there is no such file\n"
        );
        let text = format!("use other;\n{HELLO}");
        let compiled = compile("game/main.qv", &project(&[("game/main.qv", &text)]));
        assert!(compiled.files.is_none());
        assert!(
            compiled.diagnostics.contains("--> main.qv:1:1")
                && compiled.diagnostics.contains("there is no such file"),
            "{}",
            compiled.diagnostics
        );
    }

    #[test]
    fn messages_are_answered() {
        let message = encode([b"a/main.qv".as_slice(), b"a/main.qv", HELLO.as_bytes()]);
        let answer = answer(&message);
        let items = decode(&answer).unwrap();
        assert_eq!(items[0], b"ok");
        assert_eq!(items[1], b"");
        assert!(items[2..].chunks(2).any(|f| f[0] == b"VOL.0"));

        let message = encode([b"main.qv".as_slice(), b"main.qv", b"room"]);
        let answer = super::answer(&message);
        let items = decode(&answer).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], b"error");
        assert!(items[1].starts_with(b"error: "));
    }

    #[test]
    fn a_message_cut_short_is_refused() {
        let message = encode([b"main.qv".as_slice()]);
        assert!(decode(&message[..message.len() - 1]).is_none());
        assert!(decode(&message[..2]).is_none());
    }
}
