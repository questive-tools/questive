//! The Questive compiler library used by `qvc`.
//!
//! The frontend decodes a source file ([`source`]), tokenizes it ([`lexer`]),
//! parses it ([`parser`]) and checks it ([`check`]), producing an
//! engine-independent [`game::Game`].

pub mod ast;
pub mod check;
pub mod diagnostic;
pub mod game;
pub mod lexer;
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
