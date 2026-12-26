//! The standard library, which `use std::...;` imports.
//!
//! It is Questive source: the files in the repository's `std` directory,
//! which are built into the compiler. Another library can be used instead,
//! from a directory (`qvc --std-dir`). It replaces the whole library, so a
//! module that it does not have is never taken from the built-in one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::output::{OutputError, create};
use crate::parser::is_name;

/// The built-in modules, sorted by path: the path of each in the `std`
/// directory, without `.qv`, and its source.
const MODULES: &[(&str, &str)] = &[
    (
        "traits/described",
        include_str!("../std/traits/described.qv"),
    ),
    ("traits/door", include_str!("../std/traits/door.qv")),
    ("traits/lockable", include_str!("../std/traits/lockable.qv")),
    (
        "traits/locked_door",
        include_str!("../std/traits/locked_door.qv"),
    ),
    ("traits/openable", include_str!("../std/traits/openable.qv")),
    ("verbs/close", include_str!("../std/verbs/close.qv")),
    ("verbs/examine", include_str!("../std/verbs/examine.qv")),
    ("verbs/lock", include_str!("../std/verbs/lock.qv")),
    ("verbs/look", include_str!("../std/verbs/look.qv")),
    ("verbs/open", include_str!("../std/verbs/open.qv")),
    ("verbs/traverse", include_str!("../std/verbs/traverse.qv")),
    ("verbs/unlock", include_str!("../std/verbs/unlock.qv")),
];

/// How deep a library's directories can be nested, to be listed. There is no
/// such limit on what a `use` can import.
const MAX_LISTED_DEPTH: usize = 32;

/// How many directories of a library are listed. Links can lead to one
/// directory by many paths, each of which gives its modules other names, so
/// a few links can make more names than could ever be listed.
const MAX_LISTED_DIRECTORIES: usize = 10_000;

/// The library that a program imports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Library {
    /// The one built into the compiler.
    #[default]
    BuiltIn,
    /// The one in a directory, which diagnostics show as it is given here.
    Directory(PathBuf),
}

impl Library {
    /// The name that diagnostics show for the file of a module, which is
    /// given by its path in the library, without `.qv`.
    pub(crate) fn file_name(&self, module: &str) -> String {
        match self {
            Library::BuiltIn => format!("std/{module}.qv"),
            Library::Directory(_) => self.path(module).display().to_string(),
        }
    }

    /// Reads the file of a module. Returns its identity, as
    /// [`Host::read_source`](crate::load::Host::read_source) does, and its
    /// contents. The identity of a built-in file is only its own among the
    /// built-in files.
    pub(crate) fn read(&self, module: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        match self {
            Library::BuiltIn => MODULES
                .iter()
                .find(|(path, _)| *path == module)
                .map(|(_, text)| (self.path(module), text.as_bytes().to_vec()))
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "there is no such module")),
            Library::Directory(_) => {
                let identity = fs::canonicalize(self.path(module))?;
                let bytes = fs::read(&identity)?;
                Ok((identity, bytes))
            }
        }
    }

    /// The names of the modules, as a `use` gives them, sorted. For a
    /// directory they are the files that a `use` can reach, and an error has
    /// the path that could not be read.
    pub fn modules(&self) -> Result<Vec<String>, (PathBuf, io::Error)> {
        let mut modules = match self {
            Library::BuiltIn => built_in_modules().collect(),
            Library::Directory(dir) => {
                let mut listing = Listing::default();
                listing.add(dir, "std")?;
                listing.modules
            }
        };
        modules.sort();
        Ok(modules)
    }

    /// The source of the module that a `use` calls `name`.
    pub fn source(&self, name: &str) -> Result<Vec<u8>, SourceError> {
        let path = name
            .strip_prefix("std::")
            .filter(|path| path.split("::").all(is_name))
            .ok_or(SourceError::NotAModule)?;
        let module = path.replace("::", "/");
        self.read(&module)
            .map(|(_, bytes)| bytes)
            .map_err(|error| match self {
                Library::BuiltIn => SourceError::NotAModule,
                Library::Directory(_) => SourceError::Io {
                    path: self.path(&module),
                    error,
                },
            })
    }

    /// Where the file of a module is. Every name in a `use` path is an
    /// identifier, so it cannot leave the library's directory.
    fn path(&self, module: &str) -> PathBuf {
        let mut path = match self {
            Library::BuiltIn => PathBuf::from("std"),
            Library::Directory(dir) => dir.clone(),
        };
        path.extend(module.split('/'));
        path.set_extension("qv");
        path
    }
}

/// Why there is no source for a module.
#[derive(Debug)]
pub enum SourceError {
    /// No module can have that name, or none that is built in has it.
    NotAModule,
    /// The module's file cannot be read.
    Io { path: PathBuf, error: io::Error },
}

/// The modules found in a library's directory.
#[derive(Default)]
struct Listing {
    modules: Vec<String>,
    /// The directories that lead to the current one, as a symbolic link can
    /// lead back to one of them.
    above: Vec<PathBuf>,
    /// How many directories have been listed.
    directories: usize,
}

impl Listing {
    /// Adds the modules in `dir`, whose own name in a `use` is `name`.
    fn add(&mut self, dir: &Path, name: &str) -> Result<(), (PathBuf, io::Error)> {
        let failed = |path: &Path| {
            let path = path.to_path_buf();
            move |error| (path, error)
        };
        let identity = fs::canonicalize(dir).map_err(failed(dir))?;
        if self.above.contains(&identity) {
            return Ok(());
        }
        // The library's own directory is not nested.
        if self.above.len() > MAX_LISTED_DEPTH {
            let message = format!("its directories are nested more than {MAX_LISTED_DEPTH} deep");
            return Err(failed(dir)(io::Error::other(message)));
        }
        self.directories += 1;
        if self.directories > MAX_LISTED_DIRECTORIES {
            let message = format!(
                "it has more than {MAX_LISTED_DIRECTORIES} directories, \
                 counting one again for each link to it"
            );
            return Err(failed(dir)(io::Error::other(message)));
        }
        self.above.push(identity);
        for entry in fs::read_dir(dir).map_err(failed(dir))? {
            let path = entry.map_err(failed(dir))?.path();
            let Some(file) = path.file_name().and_then(|file| file.to_str()) else {
                continue;
            };
            let module = file.strip_suffix(".qv");
            let word = module.unwrap_or(file);
            if !is_name(word) {
                continue;
            }
            // Follows symbolic links, as reading a module does.
            let metadata = match fs::metadata(&path) {
                Ok(metadata) => metadata,
                // A link that leads nowhere is no module.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(failed(&path)(error)),
            };
            if module.is_some() && metadata.is_file() {
                self.modules.push(format!("{name}::{word}"));
            } else if module.is_none() && metadata.is_dir() {
                self.add(&path, &format!("{name}::{word}"))?;
            }
        }
        self.above.pop();
        Ok(())
    }
}

/// Writes the built-in library into `dir`, creating it if needed, so that it
/// can be used from there.
///
/// Nothing is written if a file is in the way, unless `overwrite`, or if a
/// directory is. A symbolic link in a file's place is replaced rather than
/// followed, and one in the place of a directory in `dir` is an error, so
/// nothing outside `dir` is changed. `dir` itself can be a link. Other files
/// are left alone.
pub fn export(dir: &Path, overwrite: bool) -> Result<(), OutputError> {
    write_modules(MODULES, dir, overwrite)
}

/// Writes `modules`, which are like [`MODULES`], as [`export`] does.
fn write_modules(modules: &[(&str, &str)], dir: &Path, overwrite: bool) -> Result<(), OutputError> {
    let io_error = |path: &Path| {
        let path = path.to_path_buf();
        move |error| OutputError::Io { path, error }
    };
    let library = Library::Directory(dir.to_path_buf());
    // The directories in `dir` that the files go in, each after the one it
    // is in.
    let mut parents = Vec::new();
    for (module, _) in modules {
        for (end, _) in module.match_indices('/') {
            if !parents.contains(&&module[..end]) {
                parents.push(&module[..end]);
            }
        }
    }
    let mut blocked = Vec::new();
    for parent in parents {
        let path = dir.join(parent);
        match fs::symlink_metadata(&path) {
            // Not for a link to a directory, or a junction on Windows.
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => blocked.push(parent.to_string()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => return Err(io_error(&path)(error)),
        }
    }
    if !blocked.is_empty() {
        return Err(OutputError::NotDirectories(blocked));
    }
    let files: Vec<_> = modules
        .iter()
        .map(|(module, text)| (format!("{module}.qv"), library.path(module), text))
        .collect();
    let mut conflicts = Vec::new();
    let mut directories = Vec::new();
    for (name, path, _) in &files {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => directories.push(name.clone()),
            Ok(_) => conflicts.push((name.clone(), path)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(path)(error)),
        }
    }
    if !directories.is_empty() {
        return Err(OutputError::Directories(directories));
    }
    if !conflicts.is_empty() && !overwrite {
        let names = conflicts.into_iter().map(|(name, _)| name).collect();
        return Err(OutputError::Conflicts(names));
    }
    for (_, path, _) in &files {
        let parent = path.parent().expect("a file in the directory");
        fs::create_dir_all(parent).map_err(io_error(parent))?;
    }
    for (_, path) in conflicts {
        fs::remove_file(path).map_err(io_error(path))?;
    }
    for (_, path, text) in &files {
        create(path, text.as_bytes()).map_err(io_error(path))?;
    }
    Ok(())
}

/// The names of the built-in modules, as a `use` gives them.
pub(crate) fn built_in_modules() -> impl Iterator<Item = String> {
    MODULES
        .iter()
        .map(|(path, _)| format!("std::{}", path.replace('/', "::")))
}

#[cfg(test)]
mod play;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Item;
    use crate::source::{SourceFile, SourceMap};

    /// The paths of the `.qv` files in `dir` and below it, from there,
    /// without `.qv`.
    fn files(dir: &Path, prefix: &str, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if entry.file_type().unwrap().is_dir() {
                files(&entry.path(), &format!("{prefix}{name}/"), found);
            } else {
                let name = name.strip_suffix(".qv").expect("only source files");
                found.push(format!("{prefix}{name}"));
            }
        }
    }

    #[test]
    fn every_file_is_built_in() {
        let mut found = Vec::new();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("std");
        files(&dir, "", &mut found);
        found.sort();
        let modules: Vec<_> = MODULES.iter().map(|(path, _)| *path).collect();
        assert_eq!(modules, found);
        for module in modules {
            let (_, built_in) = Library::BuiltIn.read(module).unwrap();
            let (_, file) = Library::Directory(dir.clone()).read(module).unwrap();
            assert_eq!(built_in, file, "{module}");
        }
    }

    /// An empty directory for a test.
    fn dir(test: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/library-tests")
            .join(test);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const THREE: &[(&str, &str)] = &[("a/b/one", "1"), ("a/two", "2"), ("three", "3")];

    /// The contents of each file in [`THREE`], if it is there.
    fn three(dir: &Path) -> [Option<String>; 3] {
        ["a/b/one.qv", "a/two.qv", "three.qv"].map(|name| fs::read_to_string(dir.join(name)).ok())
    }

    #[test]
    fn a_conflict_stops_every_file_from_being_written() {
        let new = ["1", "2", "3"].map(|text| Some(text.to_string()));
        for (conflict, (module, _)) in THREE.iter().enumerate() {
            let dir = dir("conflict").join("library");
            write_modules(THREE, &dir, false).unwrap();
            assert_eq!(three(&dir), new);
            // Leave only one of them, changed.
            let mut old = [None, None, None];
            for (i, name) in ["a/b/one.qv", "a/two.qv", "three.qv"].iter().enumerate() {
                if i == conflict {
                    fs::write(dir.join(name), "mine").unwrap();
                    old[i] = Some("mine".to_string());
                } else {
                    fs::remove_file(dir.join(name)).unwrap();
                }
            }
            match write_modules(THREE, &dir, false) {
                Err(OutputError::Conflicts(names)) => {
                    assert_eq!(names, [format!("{module}.qv")]);
                }
                other => panic!("{other:?}"),
            }
            assert_eq!(three(&dir), old);
            write_modules(THREE, &dir, true).unwrap();
            assert_eq!(three(&dir), new);
        }
    }

    #[test]
    fn a_directory_in_the_way_stops_every_file_from_being_written() {
        let dir = dir("directory");
        fs::create_dir(dir.join("three.qv")).unwrap();
        fs::create_dir(dir.join("a")).unwrap();
        fs::write(dir.join("a/two.qv"), "mine").unwrap();
        match write_modules(THREE, &dir, true) {
            Err(OutputError::Directories(names)) => assert_eq!(names, ["three.qv"]),
            other => panic!("{other:?}"),
        }
        assert_eq!(three(&dir), [None, Some("mine".to_string()), None]);
        assert!(!dir.join("a/b").exists());
    }

    /// Checks that nothing is written in `dir`, where `a` is not a directory,
    /// or in `outside`, which has a file of its own.
    fn refuses(dir: &Path, outside: &Path) {
        for overwrite in [false, true] {
            match write_modules(THREE, dir, overwrite) {
                Err(OutputError::NotDirectories(names)) => assert_eq!(names, ["a"]),
                other => panic!("{other:?}"),
            }
            assert!(!dir.join("three.qv").exists());
            assert_eq!(fs::read_dir(outside).unwrap().count(), 1);
            let file = fs::read_to_string(outside.join("two.qv")).unwrap();
            assert_eq!(file, "precious");
        }
    }

    #[test]
    fn a_file_in_place_of_a_directory_is_kept() {
        let dir = dir("file");
        let outside = dir.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("two.qv"), "precious").unwrap();
        fs::write(dir.join("a"), "mine").unwrap();
        refuses(&dir, &outside);
        assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "mine");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn links_to_directories_are_not_followed() {
        let dir = dir("link");
        let (library, outside) = (dir.join("library"), dir.join("outside"));
        fs::create_dir(&library).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("two.qv"), "precious").unwrap();
        #[cfg(unix)]
        let link = |to: &Path, at: &Path| std::os::unix::fs::symlink(to, at).unwrap();
        // A junction, as making a symbolic link can need more rights.
        #[cfg(windows)]
        let link = |to: &Path, at: &Path| {
            // `cmd` takes `/` for the start of an option.
            let shown = |path: &Path| path.display().to_string().replace('/', "\\");
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J", &shown(at), &shown(to)])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        };
        link(&outside, &library.join("a"));
        refuses(&library, &outside);

        // The directory given can be a link.
        let (real, given) = (dir.join("real"), dir.join("given"));
        fs::create_dir(&real).unwrap();
        link(&real, &given);
        write_modules(THREE, &given, false).unwrap();
        assert_eq!(three(&real)[1].as_deref(), Some("2"));
    }

    /// Lists the library in `dir`, which has an error, and returns the path
    /// it is at, from `dir`, and its message.
    fn listing_error(dir: &Path) -> (PathBuf, String) {
        let (path, error) = Library::Directory(dir.to_path_buf()).modules().unwrap_err();
        let path = path.strip_prefix(dir).unwrap().to_path_buf();
        (path, error.to_string())
    }

    #[test]
    fn directories_are_listed_to_a_maximum_depth() {
        let dir = dir("deep");
        let deepest = dir.join(["d"; MAX_LISTED_DEPTH].join("/"));
        fs::create_dir_all(&deepest).unwrap();
        fs::write(deepest.join("m.qv"), "").unwrap();
        let modules = Library::Directory(dir.clone()).modules().unwrap();
        assert_eq!(
            modules,
            [format!("std::{}m", "d::".repeat(MAX_LISTED_DEPTH))]
        );
        fs::create_dir(deepest.join("d")).unwrap();
        let (path, message) = listing_error(&dir);
        assert_eq!(path.components().count(), MAX_LISTED_DEPTH + 1);
        assert_eq!(message, "its directories are nested more than 32 deep");
    }

    #[cfg(unix)]
    #[test]
    fn links_give_modules_other_names() {
        use std::os::unix::fs::symlink;
        let dir = dir("aliases");
        fs::create_dir(dir.join("real")).unwrap();
        fs::write(dir.join("real/m.qv"), "").unwrap();
        symlink("real", dir.join("alias")).unwrap();
        // One that leads back up, and one that leads nowhere, add nothing.
        symlink("..", dir.join("real/up")).unwrap();
        symlink("nowhere", dir.join("dangling")).unwrap();
        let modules = Library::Directory(dir.clone()).modules().unwrap();
        assert_eq!(modules, ["std::alias::m", "std::real::m"]);
        // Any other link that cannot be followed is an error.
        symlink("itself.qv", dir.join("itself.qv")).unwrap();
        assert_eq!(listing_error(&dir).0, Path::new("itself.qv"));
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_make_endless_names() {
        let dir = dir("endless");
        // Each has two links to the next, so the paths double each time.
        for level in 0..20 {
            let here = dir.join(format!("d{level}"));
            fs::create_dir(&here).unwrap();
            for name in ["a", "b"] {
                let next = format!("../d{}", level + 1);
                std::os::unix::fs::symlink(next, here.join(name)).unwrap();
            }
        }
        let (_, message) = listing_error(&dir);
        assert!(message.starts_with("it has more than 10000 directories"));
    }

    #[test]
    fn the_reference_describes_every_module() {
        let page = include_str!("../docs/library.md");
        for (path, text) in MODULES {
            let name = format!("`std::{}`", path.replace('/', "::"));
            assert!(page.contains(&name), "{name}");
            // A verb has a row with its sentences and its answer.
            let Some(verb) = path.strip_prefix("verbs/") else {
                // A trait has a row for each property, with its value, and
                // for each method, below its module's name.
                let (_, section) = page.split_once(&format!("\n{name}")).unwrap();
                let section = section.split("\n### ").next().unwrap();
                for line in text.lines().map(str::trim) {
                    if let Some(property) = line.strip_prefix("property ") {
                        let (property, value) = property.split_once(" : ").unwrap();
                        let value = value.split('"').nth(1).unwrap_or("");
                        let row = section
                            .lines()
                            .find(|line| line.contains(&format!("| `{property}` |")));
                        assert!(row.is_some_and(|row| row.contains(value)), "{property}");
                    }
                    if let Some(method) = line.strip_prefix("method ") {
                        let method = method.split('{').next().unwrap().trim();
                        assert!(section.contains(&format!("| `{method}` |")), "{method}");
                    }
                }
                continue;
            };
            let row = page
                .lines()
                .find(|line| line.starts_with(&format!("| {name} |")));
            let row = row.unwrap_or_else(|| panic!("no row for {verb}"));
            let code = text.lines().filter(|line| !line.starts_with("//"));
            let strings: Vec<_> = code
                .flat_map(|line| line.split('"').skip(1).step_by(2))
                .collect();
            let (answer, sentences) = strings.split_last().unwrap();
            let sentences: Vec<_> = sentences.iter().map(|s| format!("`{s}`")).collect();
            assert_eq!(
                row,
                format!("| {name} | {} | {answer} |", sentences.join(", "))
            );
        }
    }

    #[test]
    fn the_library_has_only_verbs_and_traits() {
        for (path, text) in MODULES {
            let files = SourceMap::from(SourceFile::new(*path, *text));
            let tokens = crate::lexer::lex(files.file(files.main_id())).unwrap();
            let tokens = crate::lexer::place(&tokens, &files, files.main_id());
            let program = crate::parser::parse(&files, &tokens).unwrap();
            for item in program.items {
                assert!(
                    matches!(item, Item::Use(_) | Item::Verb(_) | Item::Trait(_)),
                    "{path}: {item:?}"
                );
            }
        }
    }
}
