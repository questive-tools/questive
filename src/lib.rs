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

use std::io;
use std::path::{Path, PathBuf};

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
/// at `source`, as the design requires. Paths use `/` as the separator on
/// every platform; the checker has already rejected paths that are not
/// plain relative paths.
pub fn read_relative_to(source: &Path) -> impl FnMut(&str) -> io::Result<Vec<u8>> + use<> {
    let dir = source.parent().map(Path::to_path_buf).unwrap_or_default();
    move |path: &str| {
        let full: PathBuf = path
            .split('/')
            .fold(dir.clone(), |full, part| full.join(part));
        std::fs::read(full)
    }
}
