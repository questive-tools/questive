//! The Questive compiler library used by `qvc`.
//!
//! The frontend decodes a source file ([`source`]), tokenizes it ([`lexer`]),
//! parses it ([`parser`]) and checks it ([`check`]), reading the resource
//! files it declares, and produces an engine-independent [`game::Game`]. The
//! [`agi`] backend compiles that to AGI 2 game files.

pub mod agi;
pub mod ast;
pub mod check;
pub mod diagnostic;
pub mod fold;
pub mod game;
pub mod lexer;
pub mod load;
pub mod output;
pub mod parser;
pub mod source;

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub use check::ReadFile;
pub use diagnostic::{Diagnostic, Report, Severity};
pub use game::Game;
pub use source::{SourceFile, SourceMap, Span};

/// Loads a program from its main source file and the files it imports,
/// read through `host`, and checks it, reading the resource files it
/// declares with `read`.
///
/// Returns the checked game, which is `None` if the report contains errors,
/// and the report of all diagnostics, which may contain warnings either way.
pub fn check_program(
    main: load::Main,
    host: &mut dyn load::Host,
    read: &mut ReadFile,
) -> (Option<Game>, Report) {
    let (program, mut report) = load::load(main, host);
    let Some(program) = program else {
        return (None, report);
    };
    let (game, diagnostics) = check::check(&program, read);
    report.diagnostics.extend(diagnostics);
    (game, report)
}

/// Loads, checks and compiles a program to AGI 2 game files, as
/// [`check_program`] does.
///
/// Returns the files, which are `None` if the report contains errors, and
/// the report of all diagnostics.
pub fn compile_program(
    main: load::Main,
    host: &mut dyn load::Host,
    read: &mut ReadFile,
) -> (Option<Vec<agi::OutputFile>>, Report) {
    let (game, mut report) = check_program(main, host, read);
    let Some(game) = game else {
        return (None, report);
    };
    let (files, diagnostics) = agi::compile_v2(&game);
    report.diagnostics.extend(diagnostics);
    (files, report)
}

/// Decodes, parses and checks a program of one source file, which cannot
/// import others, reading the resource files it declares with `read`.
pub fn check_source(name: &str, bytes: &[u8], read: &mut ReadFile) -> (Option<Game>, Report) {
    let main = load::Main {
        name,
        identity: PathBuf::from(name),
        bytes,
    };
    check_program(main, &mut NoImports, read)
}

/// A host for a program of one source file.
struct NoImports;

impl load::Host for NoImports {
    fn read_source(&mut self, _: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this program cannot import files",
        ))
    }
}

/// Reads a program's source files from the filesystem.
pub struct FsHost {
    /// The directory of the main source file's canonical path.
    dir: PathBuf,
}

impl FsHost {
    /// A host for the main source file at `main`, and the main file's
    /// identity, its canonical path.
    pub fn new(main: &Path) -> io::Result<(FsHost, PathBuf)> {
        let identity = std::fs::canonicalize(main)?;
        let dir = identity.parent().map(Path::to_path_buf).unwrap_or_default();
        Ok((FsHost { dir }, identity))
    }
}

impl load::Host for FsHost {
    /// Reads a file relative to the main file's directory. Every name in a
    /// `use` path is an identifier, so the path cannot leave it, and `/`
    /// is a separator on every supported host.
    fn read_source(&mut self, path: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        let identity = std::fs::canonicalize(self.dir.join(path))?;
        let bytes = std::fs::read(&identity)?;
        Ok((identity, bytes))
    }
}

/// Reads resource files relative to the directory containing the source file
/// at `source`, as the design requires.
///
/// Paths use `/` as the separator, which every supported host accepts. The
/// checker has already rejected paths that are not plain relative paths,
/// including any component that starts like a Windows drive prefix, so
/// joining the path as a whole cannot leave the source's directory prefix.
///
/// At most `limit + 1` bytes are read, so a target can report a file that
/// is too large without reading all of it.
pub fn read_relative_to(
    source: &Path,
    limit: usize,
) -> impl FnMut(&str) -> io::Result<Vec<u8>> + use<> {
    let dir = source.parent().map(Path::to_path_buf).unwrap_or_default();
    move |path: &str| {
        let mut data = Vec::new();
        File::open(dir.join(path))?
            .take(limit as u64 + 1)
            .read_to_end(&mut data)?;
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reads_relative_to_the_source_and_bounded() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/read-tests");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game")).unwrap();
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::write(dir.join("art/p.agp"), b"0123456789").unwrap();
        let mut read = read_relative_to(&dir.join("game/game.qv"), 4);
        assert_eq!(read("../art/p.agp").unwrap(), b"01234");
        let mut read = read_relative_to(&dir.join("game.qv"), 100);
        assert_eq!(read("art/p.agp").unwrap(), b"0123456789");
        assert!(read("game/p.agp").is_err());
    }
}
