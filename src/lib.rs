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

pub use diagnostic::{Diagnostic, Report};
pub use game::Game;
pub use source::{SourceFile, Span};

/// Decodes, parses and checks one source file.
pub fn check_source(name: &str, bytes: &[u8]) -> Result<Game, Report> {
    let file = SourceFile::decode(name, bytes)?;
    let tokens = match lexer::lex(&file) {
        Ok(tokens) => tokens,
        Err(diagnostic) => return Err(Report::new(file, vec![diagnostic])),
    };
    let program = match parser::parse(&file, &tokens) {
        Ok(program) => program,
        Err(diagnostic) => return Err(Report::new(file, vec![diagnostic])),
    };
    check::check(&program).map_err(|diagnostics| Report::new(file, diagnostics))
}
