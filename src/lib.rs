//! The Questive compiler library used by `qvc`.
//!
//! The frontend decodes a source file ([`source`]), tokenizes it ([`lexer`]),
//! parses it ([`parser`]) and checks it ([`check`]), producing an
//! engine-independent [`game::Game`]. The [`agi`] backend compiles that to
//! AGI 2 game files.

pub mod agi;
pub mod ast;
pub mod check;
pub mod diagnostic;
pub mod game;
pub mod lexer;
pub mod output;
pub mod parser;
pub mod source;

pub use diagnostic::{Diagnostic, Report, Severity};
pub use game::Game;
pub use source::{SourceFile, Span};

/// Decodes, parses and checks one source file.
///
/// Returns the checked game, which is `None` if the report contains errors,
/// and the report of all diagnostics, which may contain warnings either way.
pub fn check_source(name: &str, bytes: &[u8]) -> (Option<Game>, Report) {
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
    let (game, diagnostics) = check::check(&program);
    (game, Report::new(file, diagnostics))
}

/// Decodes, checks and compiles one source file to AGI 2 game files.
///
/// Returns the files, which are `None` if the report contains errors, and
/// the report of all diagnostics.
pub fn compile_source(name: &str, bytes: &[u8]) -> (Option<Vec<agi::OutputFile>>, Report) {
    let (game, mut report) = check_source(name, bytes);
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
