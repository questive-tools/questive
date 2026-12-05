//! Converts source text into tokens.
//!
//! The token set covers identifiers, variables, string literals, integer
//! literals, `//` line comments, punctuation and operators. Identifiers are
//! ASCII letters, digits and underscores, not starting with a digit. A
//! variable is `$` immediately followed by an identifier. Integer
//! literals are decimal digits with no sign, and only `0` itself may start
//! with `0`; a literal may not run into a following identifier. String
//! literals are delimited by double quotes, must end on the same line and may
//! not contain a backslash, which is reserved for future escape syntax.

use crate::diagnostic::Diagnostic;
use crate::source::{SourceFile, Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Ident,
    /// `$` and a name, such as `$score`.
    Var,
    Str,
    Int,
    LBrace,
    RBrace,
    LParen,
    RParen,
    Semi,
    Eq,
    Colon,
    Comma,
    /// `.`, between an object and a method.
    Dot,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    EqEq,
    Bang,
    BangEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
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
            '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' => {
                // An operator, or the same operator followed by `=`.
                let (single, with_eq) = match c {
                    '+' => (TokenKind::Plus, TokenKind::PlusEq),
                    '-' => (TokenKind::Minus, TokenKind::MinusEq),
                    '*' => (TokenKind::Star, TokenKind::StarEq),
                    '/' => (TokenKind::Slash, TokenKind::SlashEq),
                    '%' => (TokenKind::Percent, TokenKind::PercentEq),
                    '=' => (TokenKind::Eq, TokenKind::EqEq),
                    '!' => (TokenKind::Bang, TokenKind::BangEq),
                    '<' => (TokenKind::Lt, TokenKind::Le),
                    _ => (TokenKind::Gt, TokenKind::Ge),
                };
                if next_char == Some('=') {
                    chars.next();
                    tokens.push(Token {
                        kind: with_eq,
                        span: Span::new(start, start + 2),
                    });
                } else {
                    tokens.push(punct(single));
                }
            }
            '&' | '|' => {
                if next_char != Some(c) {
                    return Err(Diagnostic::error(format!("unexpected character `{c}`"))
                        .with_span(Span::new(start, start + 1))
                        .with_note(format!("did you mean `{c}{c}`?")));
                }
                chars.next();
                tokens.push(Token {
                    kind: if c == '&' {
                        TokenKind::AndAnd
                    } else {
                        TokenKind::OrOr
                    },
                    span: Span::new(start, start + 2),
                });
            }
            '$' => {
                let mut end = start + 1;
                if next_char.is_some_and(|c| c.is_ascii_alphabetic() || c == '_') {
                    while let Some(&(i, c)) = chars.peek() {
                        if !(c.is_ascii_alphanumeric() || c == '_') {
                            break;
                        }
                        end = i + 1;
                        chars.next();
                    }
                }
                if end == start + 1 {
                    return Err(Diagnostic::error("expected a variable name after `$`")
                        .with_span(Span::new(start, start + 1))
                        .with_note(
                            "a variable is `$` followed by a name of ASCII letters, digits \
                             and underscores, not starting with a digit",
                        ));
                }
                tokens.push(Token {
                    kind: TokenKind::Var,
                    span: Span::new(start, end),
                });
            }
            '{' => tokens.push(punct(TokenKind::LBrace)),
            '}' => tokens.push(punct(TokenKind::RBrace)),
            '(' => tokens.push(punct(TokenKind::LParen)),
            ')' => tokens.push(punct(TokenKind::RParen)),
            ';' => tokens.push(punct(TokenKind::Semi)),
            ':' => tokens.push(punct(TokenKind::Colon)),
            ',' => tokens.push(punct(TokenKind::Comma)),
            '.' => tokens.push(punct(TokenKind::Dot)),
            '"' => {
                let end = string_end(start, &mut chars)?;
                tokens.push(Token {
                    kind: TokenKind::Str,
                    span: Span::new(start, end),
                });
            }
            c if c.is_ascii_digit() => {
                let mut end = start + 1;
                while let Some(&(i, c)) = chars.peek() {
                    if !(c.is_ascii_alphanumeric() || c == '_') {
                        break;
                    }
                    end = i + 1;
                    chars.next();
                }
                let span = Span::new(start, end);
                let literal = &text[start..end];
                if let Some(bad) = literal.find(|c: char| !c.is_ascii_digit()) {
                    return Err(Diagnostic::error("invalid integer literal")
                        .with_span(span)
                        .with_label(format!("`{}` is not a decimal digit", &literal[bad..=bad]))
                        .with_note(
                            "integer literals are decimal digits, and names may not start \
                             with a digit",
                        ));
                }
                if literal.len() > 1 && literal.starts_with('0') {
                    let trimmed = literal.trim_start_matches('0');
                    let value = if trimmed.is_empty() { "0" } else { trimmed };
                    return Err(Diagnostic::error("integer literal with a leading zero")
                        .with_span(span)
                        .with_note(format!(
                            "write `{value}`; leading zeros are reserved for other number bases"
                        )));
                }
                tokens.push(Token {
                    kind: TokenKind::Int,
                    span,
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
    if !c.is_ascii() && c.is_alphabetic() {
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
        assert_eq!(
            kinds("crab.show(1, 2);"),
            [
                Ident, Dot, Ident, LParen, Int, Comma, Int, RParen, Semi, Eof
            ]
        );
        assert_eq!(kinds("x = 80;"), [Ident, Eq, Int, Semi, Eof]);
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
    fn integer_literals() {
        let file = SourceFile::new("t.qv", "0 7 140 4294967296");
        let tokens = lex(&file).unwrap();
        let texts: Vec<&str> = tokens[..4].iter().map(|t| file.slice(t.span)).collect();
        assert_eq!(texts, ["0", "7", "140", "4294967296"]);
        assert!(tokens[..4].iter().all(|t| t.kind == Int));

        let diagnostic = error("x = 080;");
        assert_eq!(diagnostic.message, "integer literal with a leading zero");
        assert_eq!(diagnostic.span, Some(Span::new(4, 7)));
        assert_eq!(
            diagnostic.notes[0].message,
            "write `80`; leading zeros are reserved for other number bases"
        );
        assert!(error("00").notes[0].message.starts_with("write `0`;"));

        let diagnostic = error("12abc");
        assert_eq!(diagnostic.message, "invalid integer literal");
        assert_eq!(diagnostic.span, Some(Span::new(0, 5)));
        assert_eq!(error("0x1F").message, "invalid integer literal");
        assert_eq!(kinds("-1"), [Minus, Int, Eof]);
    }

    #[test]
    fn unexpected_characters() {
        let diagnostic = error("rööm");
        assert_eq!(diagnostic.message, "unexpected character U+00F6");
        assert_eq!(diagnostic.span, Some(Span::new(1, 3)));
        assert_eq!(error("#").message, "unexpected character `#`");
        let diagnostic = error("a & b");
        assert_eq!(diagnostic.message, "unexpected character `&`");
        assert_eq!(diagnostic.span, Some(Span::new(2, 3)));
        assert_eq!(diagnostic.notes[0].message, "did you mean `&&`?");
        assert_eq!(error("a | b").notes[0].message, "did you mean `||`?");
    }

    #[test]
    fn variables() {
        let file = SourceFile::new("t.qv", "$score $_a1+$b");
        let tokens = lex(&file).unwrap();
        let texts: Vec<&str> = tokens[..4].iter().map(|t| file.slice(t.span)).collect();
        assert_eq!(texts, ["$score", "$_a1", "+", "$b"]);
        assert_eq!(kinds("$a$b"), [Var, Var, Eof]);
        for text in ["$", "$ x", "$1", "$é"] {
            let diagnostic = error(text);
            assert_eq!(
                diagnostic.message, "expected a variable name after `$`",
                "{text}"
            );
            assert_eq!(diagnostic.span, Some(Span::new(0, 1)));
        }
    }

    #[test]
    fn operators() {
        assert_eq!(
            kinds("+ - * / % += -= *= /= %= = == ! != < <= > >= && ||"),
            [
                Plus, Minus, Star, Slash, Percent, PlusEq, MinusEq, StarEq, SlashEq, PercentEq, Eq,
                EqEq, Bang, BangEq, Lt, Le, Gt, Ge, AndAnd, OrOr, Eof
            ]
        );
        // The longest operator wins, and `//` is still a comment.
        assert_eq!(kinds("a<=b==c//d"), [Ident, Le, Ident, EqEq, Ident, Eof]);
        assert_eq!(kinds("a/ /b"), [Ident, Slash, Slash, Ident, Eof]);
        assert_eq!(kinds("!!a"), [Bang, Bang, Ident, Eof]);
        assert_eq!(kinds("a= =b"), [Ident, Eq, Eq, Ident, Eof]);
    }
}
