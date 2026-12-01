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
pub mod game;
pub mod lexer;
pub mod output;
pub mod parser;
pub mod source;

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

pub use check::ReadFile;
pub use diagnostic::{Diagnostic, Report, Severity};
pub use game::Game;
pub use source::{SourceFile, Span};

/// Decodes, parses and checks one source file, reading the resource files
/// it declares with `read`.
///
/// Returns the checked game, which is `None` if the report contains errors,
/// and the report of all diagnostics, which may contain warnings either way.
pub fn check_source(name: &str, bytes: &[u8], read: &mut ReadFile) -> (Option<Game>, Report) {
    let file = match SourceFile::decode(name, bytes) {
        Ok(file) => file,
        Err(report) => return (None, report),
    };
    let tokens = match lexer::lex(&file) {
        Ok(tokens) => tokens,
        Err(diagnostic) => return (None, Report::new(file, vec![diagnostic])),
    };
    let program = match parser::parse(&file, &tokens) {
        Ok(program) => program,
        Err(diagnostic) => return (None, Report::new(file, vec![diagnostic])),
    };
    let (game, diagnostics) = check::check(&program, read);
    (game, Report::new(file, diagnostics))
}

/// Decodes, checks and compiles one source file to AGI 2 game files,
/// reading the resource files it declares with `read`.
///
/// Returns the files, which are `None` if the report contains errors, and
/// the report of all diagnostics.
pub fn compile_source(
    name: &str,
    bytes: &[u8],
    read: &mut ReadFile,
) -> (Option<Vec<agi::OutputFile>>, Report) {
    let (game, mut report) = check_source(name, bytes, read);
    let Some(game) = game else {
        return (None, report);
    };
    match agi::compile_v2(&game) {
        Ok(files) => (Some(files), report),
        Err(diagnostics) => {
            report.diagnostics.extend(diagnostics);
            (None, report)
        }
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
