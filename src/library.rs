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
const MODULES: &[(&str, &str)] = &[("verbs/look", include_str!("../std/verbs/look.qv"))];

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
                let mut found = Vec::new();
                find_modules(dir, "std", &mut Vec::new(), &mut found)?;
                found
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

/// Adds the modules in `dir`, whose own name in a `use` is `name`. `above`
/// has the directories that lead to it, as a symbolic link can lead back to
/// one of them.
fn find_modules(
    dir: &Path,
    name: &str,
    above: &mut Vec<PathBuf>,
    found: &mut Vec<String>,
) -> Result<(), (PathBuf, io::Error)> {
    let failed = |path: &Path| {
        let path = path.to_path_buf();
        move |error| (path, error)
    };
    let identity = fs::canonicalize(dir).map_err(failed(dir))?;
    if above.contains(&identity) {
        return Ok(());
    }
    above.push(identity);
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
        // Follows symbolic links, as reading a module does. One that leads
        // nowhere is no module.
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if module.is_some() && metadata.is_file() {
            found.push(format!("{name}::{word}"));
        } else if module.is_none() && metadata.is_dir() {
            find_modules(&path, &format!("{name}::{word}"), above, found)?;
        }
    }
    above.pop();
    Ok(())
}

/// Writes the built-in library into `dir`, creating it if needed, so that it
/// can be used from there.
///
/// Nothing is written if a file is in the way, unless `overwrite`, or if a
/// directory is. A symbolic link in a file's place is replaced rather than
/// followed. Other files are left alone.
pub fn export(dir: &Path, overwrite: bool) -> Result<(), OutputError> {
    let io_error = |path: &Path| {
        let path = path.to_path_buf();
        move |error| OutputError::Io { path, error }
    };
    let library = Library::Directory(dir.to_path_buf());
    let files: Vec<_> = MODULES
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
