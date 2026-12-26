//! The standard library, which `use std::...;` imports.
//!
//! It is Questive source: the files in the repository's `std` directory,
//! which are built into the compiler. Another library can be used instead,
//! from a directory (`qvc --std-dir`). It replaces the whole library, so a
//! module that it does not have is never taken from the built-in one.

use std::io;
use std::path::PathBuf;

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
                let identity = std::fs::canonicalize(self.path(module))?;
                let bytes = std::fs::read(&identity)?;
                Ok((identity, bytes))
            }
        }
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
    use std::path::Path;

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
