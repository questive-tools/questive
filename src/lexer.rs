//! Converts source text into tokens.
//!
//! The M1 token set covers identifiers, string literals, `//` line comments
//! and the punctuation used by object and room declarations. Identifiers are
//! ASCII letters, digits and underscores, not starting with a digit. String
//! literals are delimited by double quotes, must end on the same line and may
//! not contain a backslash, which is reserved for future escape syntax.

use crate::diagnostic::Diagnostic;
use crate::source::{SourceFile, Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Ident,
    Str,
    LBrace,
    RBrace,
    LParen,
    RParen,
    Semi,
    Eq,
    Colon,
    Comma,
    Eof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Tokenizes a source file, stopping at the first lexical error. The token
/// list always ends with an [`TokenKind::Eof`] token.
pub fn lex(file: &SourceFile) -> Result<Vec<Token>, Diagnostic> {
    let text = file.text();
    let mut chars = text.char_indices().peekable();
    let mut tokens = Vec::new();

    while let Some((start, c)) = chars.next() {
        let next_char = chars.peek().map(|&(_, c)| c);
        let punct = |kind| Token {
            kind,
            span: Span::new(start, start + 1),
        };
        match c {
            ' ' | '\t' | '\n' => {}
            '\r' => {
                if next_char != Some('\n') {
                    return Err(
                        Diagnostic::error("carriage return not followed by a line feed")
                            .with_span(Span::new(start, start + 1))
                            .with_note("line endings must be LF or CRLF"),
                    );
                }
            }
            '/' if next_char == Some('/') => {
                // A line comment ends before the line ending, which is then
                // checked like any other.
                while let Some(&(_, c)) = chars.peek() {
                    if c == '\n' || c == '\r' {
                        break;
                    }
                    chars.next();
                }
            }
            '{' => tokens.push(punct(TokenKind::LBrace)),
            '}' => tokens.push(punct(TokenKind::RBrace)),
            '(' => tokens.push(punct(TokenKind::LParen)),
            ')' => tokens.push(punct(TokenKind::RParen)),
            ';' => tokens.push(punct(TokenKind::Semi)),
            '=' => tokens.push(punct(TokenKind::Eq)),
            ':' => tokens.push(punct(TokenKind::Colon)),
            ',' => tokens.push(punct(TokenKind::Comma)),
            '"' => {
                let end = string_end(start, &mut chars)?;
                tokens.push(Token {
                    kind: TokenKind::Str,
                    span: Span::new(start, end),
                });
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let mut end = start + 1;
                while let Some(&(i, c)) = chars.peek() {
                    if !(c.is_ascii_alphanumeric() || c == '_') {
                        break;
                    }
                    end = i + 1;
                    chars.next();
                }
                tokens.push(Token {
                    kind: TokenKind::Ident,
                    span: Span::new(start, end),
                });
            }
            c => return Err(unexpected_character(c, start)),
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(text.len(), text.len()),
    });
    Ok(tokens)
}

/// Consumes the rest of a string literal that starts at `start` and returns
/// the byte offset just past its closing quote.
fn string_end(
    start: usize,
    chars: &mut impl Iterator<Item = (usize, char)>,
) -> Result<usize, Diagnostic> {
    for (i, c) in chars {
        match c {
            '"' => return Ok(i + 1),
            '\\' => {
                return Err(Diagnostic::error("backslash in string literal")
                    .with_span(Span::new(i, i + 1))
                    .with_label("reserved for future escape syntax"));
            }
            '\n' | '\r' => break,
            _ => {}
        }
    }
    Err(Diagnostic::error("unterminated string literal")
        .with_span(Span::new(start, start + 1))
        .with_label("string literal starts here")
        .with_note("string literals must end on the line where they start"))
}

fn unexpected_character(c: char, start: usize) -> Diagnostic {
    let shown = if c.is_ascii_graphic() {
        format!("`{c}`")
    } else {
        format!("U+{:04X}", c as u32)
    };
    let diagnostic = Diagnostic::error(format!("unexpected character {shown}"))
        .with_span(Span::new(start, start + c.len_utf8()));
    if c == '$' {
        diagnostic.with_note("variables are not supported yet")
    } else if c.is_ascii_digit() {
        diagnostic.with_note("numbers are not supported yet")
    } else if !c.is_ascii() && c.is_alphabetic() {
        diagnostic.with_note("identifiers may only contain ASCII letters, digits and underscores")
    } else {
        diagnostic
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(text: &str) -> Vec<TokenKind> {
        let file = SourceFile::new("t.qv", text);
        lex(&file).unwrap().iter().map(|t| t.kind).collect()
    }

    fn error(text: &str) -> Diagnostic {
        lex(&SourceFile::new("t.qv", text)).unwrap_err()
    }

    #[test]
    fn tokens() {
        assert_eq!(
            kinds("room hello { on enter { print(\"Hi\"); } }"),
            [
                Ident, Ident, LBrace, Ident, Ident, LBrace, Ident, LParen, Str, RParen, Semi,
                RBrace, RBrace, Eof
            ]
        );
        assert_eq!(kinds("ego:x=,"), [Ident, Colon, Ident, Eq, Comma, Eof]);
    }

    #[test]
    fn identifier_and_string_spans() {
        let file = SourceFile::new("t.qv", "_ab1 \"x y\"");
        let tokens = lex(&file).unwrap();
        assert_eq!(file.slice(tokens[0].span), "_ab1");
        assert_eq!(file.slice(tokens[1].span), "\"x y\"");
    }

    #[test]
    fn comments_and_line_endings() {
        assert_eq!(kinds("// héllo \"\\ $\r\nroom\t// end"), [Ident, Eof]);
        assert_eq!(kinds(""), [Eof]);
    }

    #[test]
    fn string_may_contain_unicode() {
        assert_eq!(kinds("\"héllo %v1\""), [Str, Eof]);
    }

    #[test]
    fn lone_carriage_return_is_an_error() {
        let diagnostic = error("room\rhello");
        assert_eq!(
            diagnostic.message,
            "carriage return not followed by a line feed"
        );
        assert_eq!(diagnostic.span, Some(Span::new(4, 5)));
    }

    #[test]
    fn backslash_in_string_is_an_error() {
        let diagnostic = error("\"a\\n\"");
        assert_eq!(diagnostic.message, "backslash in string literal");
        assert_eq!(diagnostic.span, Some(Span::new(2, 3)));
    }

    #[test]
    fn unterminated_string() {
        for text in ["\"abc", "\"abc\nx\"", "\"abc\r\n\""] {
            let diagnostic = error(text);
            assert_eq!(diagnostic.message, "unterminated string literal");
            assert_eq!(diagnostic.span, Some(Span::new(0, 1)));
        }
    }

    #[test]
    fn unexpected_characters() {
        assert_eq!(error("$x").message, "unexpected character `$`");
        assert_eq!(error("1").notes[0].message, "numbers are not supported yet");
        let diagnostic = error("rööm");
        assert_eq!(diagnostic.message, "unexpected character U+00F6");
        assert_eq!(diagnostic.span, Some(Span::new(1, 3)));
        assert_eq!(error("/x").message, "unexpected character `/`");
    }
}
