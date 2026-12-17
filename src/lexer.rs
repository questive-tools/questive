//! Converts source text into tokens.
//!
//! The token set covers identifiers, variables, string literals, integer
//! literals, `//` line comments, punctuation and operators. Identifiers are
//! ASCII letters, digits and underscores, not starting with a digit. A
//! variable is `$` immediately followed by an identifier. Integer
//! literals are decimal digits with no sign, and only `0` itself may start
//! with `0`; a literal may not run into a following identifier. String
//! literals are delimited by double quotes and must end on the same line. In
//! a string literal, `\$` and `\\` are a dollar sign and a backslash, and
//! `$name` and `${name}` interpolate a binding; [`string_parts`] splits a
//! literal into its text and interpolations.

use crate::ast::{Ident, StrPart, Written};
use crate::diagnostic::Diagnostic;
use crate::source::{FileId, Local, SourceFile, SourceMap, Span};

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
    ColonColon,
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

/// A token. The lexer gives each token a [`Local`] range in its file;
/// [`place`] translates them to spans once the file has been placed in a
/// [`SourceMap`], and the parser reads tokens with spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token<S = Span> {
    pub kind: TokenKind,
    pub span: S,
}

/// A lexical error, at a local range of the file being lexed. Its
/// diagnostic has no span until [`LexError::locate`] gives it one.
#[derive(Debug)]
pub struct LexError {
    pub at: Local,
    pub diagnostic: Diagnostic,
}

impl LexError {
    fn new(at: Local, diagnostic: Diagnostic) -> Self {
        LexError { at, diagnostic }
    }

    /// The diagnostic, at the error's span in `file`, which must have been
    /// placed in `files`.
    pub fn locate(self, files: &SourceMap, file: FileId) -> Diagnostic {
        self.diagnostic.with_span(files.span(file, self.at))
    }
}

/// Translates tokens lexed from `file` to spans, once the ranges they are
/// in have been placed in `files`.
pub fn place(tokens: &[Token<Local>], files: &SourceMap, file: FileId) -> Vec<Token> {
    tokens
        .iter()
        .map(|token| Token {
            kind: token.kind,
            span: files.span(file, token.span),
        })
        .collect()
}

/// Tokenizes a source file, stopping at the first lexical error. The token
/// list always ends with an [`TokenKind::Eof`] token. Comments are skipped.
pub fn lex(file: &SourceFile) -> Result<Vec<Token<Local>>, LexError> {
    lex_with_comments(file).map(|lexed| lexed.tokens)
}

/// A source file's tokens, as [`lex`] gives them, and its comments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lexed {
    pub tokens: Vec<Token<Local>>,
    /// Each `//` comment, in order, from its `//` to the end of its line,
    /// not including the line ending.
    pub comments: Vec<Local>,
}

/// Tokenizes a source file like [`lex`], and also returns its comments, for
/// tools such as a formatter that must keep them. The tokens are exactly
/// those [`lex`] returns, and so is any error.
pub fn lex_with_comments(file: &SourceFile) -> Result<Lexed, LexError> {
    let text = file.text();
    let mut chars = text.char_indices().peekable();
    let mut tokens = Vec::new();
    let mut comments = Vec::new();

    while let Some((start, c)) = chars.next() {
        let next_char = chars.peek().map(|&(_, c)| c);
        let punct = |kind| Token {
            kind,
            span: Local::new(start, start + 1),
        };
        match c {
            ' ' | '\t' | '\n' => {}
            '\r' => {
                if next_char != Some('\n') {
                    return Err(LexError::new(
                        Local::new(start, start + 1),
                        Diagnostic::error("carriage return not followed by a line feed")
                            .with_note("line endings must be LF or CRLF"),
                    ));
                }
            }
            '/' if next_char == Some('/') => {
                // A line comment ends before the line ending, which is then
                // checked like any other.
                let mut end = text.len();
                while let Some(&(i, c)) = chars.peek() {
                    if c == '\n' || c == '\r' {
                        end = i;
                        break;
                    }
                    chars.next();
                }
                comments.push(Local::new(start, end));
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
                        span: Local::new(start, start + 2),
                    });
                } else {
                    tokens.push(punct(single));
                }
            }
            '&' | '|' => {
                if next_char != Some(c) {
                    return Err(LexError::new(
                        Local::new(start, start + 1),
                        Diagnostic::error(format!("unexpected character `{c}`"))
                            .with_note(format!("did you mean `{c}{c}`?")),
                    ));
                }
                chars.next();
                tokens.push(Token {
                    kind: if c == '&' {
                        TokenKind::AndAnd
                    } else {
                        TokenKind::OrOr
                    },
                    span: Local::new(start, start + 2),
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
                    return Err(LexError::new(
                        Local::new(start, start + 1),
                        Diagnostic::error("expected a variable name after `$`").with_note(
                            "a variable is `$` followed by a name of ASCII letters, digits \
                             and underscores, not starting with a digit",
                        ),
                    ));
                }
                tokens.push(Token {
                    kind: TokenKind::Var,
                    span: Local::new(start, end),
                });
            }
            '{' => tokens.push(punct(TokenKind::LBrace)),
            '}' => tokens.push(punct(TokenKind::RBrace)),
            '(' => tokens.push(punct(TokenKind::LParen)),
            ')' => tokens.push(punct(TokenKind::RParen)),
            ';' => tokens.push(punct(TokenKind::Semi)),
            ':' if next_char == Some(':') => {
                chars.next();
                tokens.push(Token {
                    kind: TokenKind::ColonColon,
                    span: Local::new(start, start + 2),
                });
            }
            ':' => tokens.push(punct(TokenKind::Colon)),
            ',' => tokens.push(punct(TokenKind::Comma)),
            '.' => tokens.push(punct(TokenKind::Dot)),
            '"' => {
                let end = string_end(start, &mut chars)?;
                tokens.push(Token {
                    kind: TokenKind::Str,
                    span: Local::new(start, end),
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
                let span = Local::new(start, end);
                let literal = &text[start..end];
                if let Some(bad) = literal.find(|c: char| !c.is_ascii_digit()) {
                    return Err(LexError::new(
                        span,
                        Diagnostic::error("invalid integer literal")
                            .with_label(format!("`{}` is not a decimal digit", &literal[bad..=bad]))
                            .with_note(
                                "integer literals are decimal digits, and names may not start \
                             with a digit",
                            ),
                    ));
                }
                if literal.len() > 1 && literal.starts_with('0') {
                    let trimmed = literal.trim_start_matches('0');
                    let value = if trimmed.is_empty() { "0" } else { trimmed };
                    return Err(LexError::new(
                        span,
                        Diagnostic::error("integer literal with a leading zero").with_note(
                            format!(
                                "write `{value}`; leading zeros are reserved for other \
                                 number bases"
                            ),
                        ),
                    ));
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
                    span: Local::new(start, end),
                });
            }
            c => return Err(unexpected_character(c, start)),
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Local::new(text.len(), text.len()),
    });
    Ok(Lexed { tokens, comments })
}

/// Consumes the rest of a string literal that starts at `start` and returns
/// the byte offset just past its closing quote. A backslash and the
/// character after it are skipped over: [`string_parts`] checks escapes.
fn string_end(
    start: usize,
    chars: &mut impl Iterator<Item = (usize, char)>,
) -> Result<usize, LexError> {
    let mut escaped = false;
    for (i, c) in chars {
        match c {
            '\n' | '\r' => break,
            _ if escaped => escaped = false,
            '"' => return Ok(i + 1),
            '\\' => escaped = true,
            _ => {}
        }
    }
    Err(LexError::new(
        Local::new(start, start + 1),
        Diagnostic::error("unterminated string literal")
            .with_label("string literal starts here")
            .with_note("string literals must end on the line where they start"),
    ))
}

/// Splits a string literal into its written text and interpolations.
/// `span` is the literal, including its quotes, as the lexer found it, in
/// `files`.
///
/// `\$` is a dollar sign and `\\` a backslash; any other backslash is an
/// error. `$` followed by an ASCII letter or `_` interpolates the binding
/// named by every ASCII letter, digit and `_` that follows, and `${name}`
/// interpolates `name`. Any other `$` is an error.
pub fn string_parts(files: &SourceMap, span: Span) -> Result<Vec<StrPart>, Diagnostic> {
    // A token is within one piece, so its text and its span are contiguous,
    // and an offset into the body gives a span by adding the body's start.
    let text = files.slice(span);
    let body = &text[1..text.len() - 1];
    let body_start = span.start + 1;
    let mut parts = Vec::new();
    let mut written = Written::default();
    let mut chars = body.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let at = body_start + i;
        match c {
            '\\' => {
                let (_, escaped) = chars.next().expect("the lexer found the literal's end");
                if !matches!(escaped, '$' | '\\') {
                    return Err(unknown_escape(escaped, at));
                }
                written.text.push(escaped);
                written.spans.push(Span::new(at, at + 2));
            }
            '$' => {
                let braced = chars.next_if(|&(_, c)| c == '{').is_some();
                let name_start = at + 1 + usize::from(braced);
                let mut name_end = name_start;
                if chars
                    .peek()
                    .is_some_and(|&(_, c)| c.is_ascii_alphabetic() || c == '_')
                {
                    while let Some((j, _)) =
                        chars.next_if(|&(_, c)| c.is_ascii_alphanumeric() || c == '_')
                    {
                        name_end = body_start + j + 1;
                    }
                }
                let closed = !braced || chars.next_if(|&(_, c)| c == '}').is_some();
                if name_end == name_start || !closed {
                    return Err(bad_interpolation(at, braced));
                }
                if !written.text.is_empty() {
                    parts.push(StrPart::Text(std::mem::take(&mut written)));
                }
                parts.push(StrPart::Var(Ident {
                    name: format!("${}", &body[name_start - body_start..name_end - body_start]),
                    span: Span::new(at, name_end + usize::from(braced)),
                }));
            }
            c => {
                written.text.push(c);
                written.spans.push(Span::new(at, at + c.len_utf8()));
            }
        }
    }
    if !written.text.is_empty() {
        parts.push(StrPart::Text(written));
    }
    Ok(parts)
}

fn unknown_escape(escaped: char, at: usize) -> Diagnostic {
    Diagnostic::error(format!("unknown escape `\\{escaped}` in string literal"))
        .with_span(Span::new(at, at + 1 + escaped.len_utf8()))
        .with_note("a string literal can use `\\$` for a dollar sign and `\\\\` for a backslash")
}

/// An error for a `$` at `at` that starts no interpolation.
fn bad_interpolation(at: usize, braced: bool) -> Diagnostic {
    if braced {
        Diagnostic::error("expected a binding name and `}` after `${`")
            .with_span(Span::new(at, at + 2))
            .with_note("`${name}` holds exactly a name, without `$` or spaces")
    } else {
        Diagnostic::error("expected a binding name after `$` in string literal")
            .with_span(Span::new(at, at + 1))
            .with_note(
                "`$` followed by a name shows the binding's value; write `\\$` for a dollar sign",
            )
    }
}

fn unexpected_character(c: char, start: usize) -> LexError {
    let shown = if c.is_ascii_graphic() {
        format!("`{c}`")
    } else {
        format!("U+{:04X}", c as u32)
    };
    let diagnostic = Diagnostic::error(format!("unexpected character {shown}"));
    let diagnostic = if !c.is_ascii() && c.is_alphabetic() {
        diagnostic.with_note("identifiers may only contain ASCII letters, digits and underscores")
    } else {
        diagnostic
    };
    LexError::new(Local::new(start, start + c.len_utf8()), diagnostic)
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
        let files = SourceMap::from(SourceFile::new("t.qv", text));
        let error = lex(files.main()).unwrap_err();
        error.locate(&files, files.main_id())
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
            kinds("use a::b: ::c;"),
            [
                Ident, Ident, ColonColon, Ident, Colon, ColonColon, Ident, Semi, Eof
            ]
        );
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

    /// The text of each comment `lex_with_comments` finds in `text`.
    fn comments(text: &str) -> Vec<String> {
        let file = SourceFile::new("t.qv", text);
        let lexed = lex_with_comments(&file).unwrap();
        assert_eq!(lexed.tokens, lex(&file).unwrap());
        lexed
            .comments
            .iter()
            .map(|&range| file.slice(range).to_string())
            .collect()
    }

    #[test]
    fn comment_ranges() {
        assert_eq!(comments("room r {}"), Vec::<String>::new());
        // A comment ends before an LF or a CRLF, or at the end of the file.
        assert_eq!(
            comments("// one\nroom r { // two\r\n} // three"),
            ["// one", "// two", "// three"]
        );
        assert_eq!(comments("//\n///x\n//\t\"$ é"), ["//", "///x", "//\t\"$ é"]);
        // `//` in a string literal starts no comment.
        assert_eq!(comments("print(\"a // b\"); // c"), ["// c"]);
        // A comment may follow code directly.
        let file = SourceFile::new("t.qv", "x = 1;// z\n");
        let lexed = lex_with_comments(&file).unwrap();
        assert_eq!(lexed.comments, [Local::new(6, 10)]);
    }

    #[test]
    fn errors_are_those_of_lex() {
        for text in ["// a\rb", "room \"x", "x = 07; // y", "// a\n#"] {
            let file = SourceFile::new("t.qv", text);
            let plain = lex(&file).unwrap_err();
            let with = lex_with_comments(&file).unwrap_err();
            assert_eq!(plain.at, with.at);
            assert_eq!(plain.diagnostic.message, with.diagnostic.message);
        }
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

    /// The parts of the string literal that is all of `text`.
    fn parts(text: &str) -> Result<Vec<StrPart>, Diagnostic> {
        let files = SourceMap::from(SourceFile::new("t.qv", text));
        string_parts(&files, Span::new(0, text.len()))
    }

    fn written(text: &str, spans: &[(usize, usize)]) -> StrPart {
        StrPart::Text(Written {
            text: text.to_string(),
            spans: spans.iter().map(|&(a, b)| Span::new(a, b)).collect(),
        })
    }

    fn var(name: &str, start: usize, end: usize) -> StrPart {
        StrPart::Var(crate::ast::Ident {
            name: name.to_string(),
            span: Span::new(start, end),
        })
    }

    #[test]
    fn escapes_do_not_end_a_string() {
        // `\"` is skipped by the lexer, and rejected by `string_parts`.
        let tokens = kinds(r#""a\"b" "\\""#);
        assert_eq!(tokens, [TokenKind::Str, TokenKind::Str, TokenKind::Eof]);
        assert!(error(r#""a\"#).message.contains("unterminated"));
    }

    #[test]
    fn string_escapes() {
        assert_eq!(
            parts(r#""a\$b\\""#).unwrap(),
            [written("a$b\\", &[(1, 2), (2, 4), (4, 5), (5, 7)])]
        );
        // An escaped `$` followed by a name is text.
        assert_eq!(
            parts(r#""\$x""#).unwrap(),
            [written("$x", &[(1, 3), (3, 4)])]
        );
        for (text, escape) in [
            (r#""a\n""#, r"`\n`"),
            (r#""\"""#, r#"`\"`"#),
            (r#""\é""#, r"`\é`"),
        ] {
            let diagnostic = parts(text).unwrap_err();
            assert_eq!(
                diagnostic.message,
                format!("unknown escape {escape} in string literal")
            );
            let start = text.find('\\').unwrap();
            let end = text.len() - 1;
            assert_eq!(diagnostic.span, Some(Span::new(start, end)), "{text}");
        }
        assert_eq!(parts(r#""""#).unwrap(), []);
    }

    #[test]
    fn string_interpolations() {
        assert_eq!(
            parts(r#""You have $dollars_2 dollars.""#).unwrap(),
            [
                written(
                    "You have ",
                    &[
                        (1, 2),
                        (2, 3),
                        (3, 4),
                        (4, 5),
                        (5, 6),
                        (6, 7),
                        (7, 8),
                        (8, 9),
                        (9, 10)
                    ]
                ),
                var("$dollars_2", 10, 20),
                written(
                    " dollars.",
                    &(20..29).map(|i| (i, i + 1)).collect::<Vec<_>>()
                ),
            ]
        );
        assert_eq!(
            parts(r#""${n}th$a$b\\$c""#).unwrap(),
            [
                var("$n", 1, 5),
                written("th", &[(5, 6), (6, 7)]),
                var("$a", 7, 9),
                var("$b", 9, 11),
                written("\\", &[(11, 13)]),
                var("$c", 13, 15),
            ]
        );
    }

    #[test]
    fn bare_dollars_are_errors() {
        for (text, at) in [
            (r#""$5""#, 1),
            (r#""costs $ 5""#, 7),
            (r#""$""#, 1),
            (r#""a$.""#, 2),
            (r#""$$x""#, 1),
        ] {
            let diagnostic = parts(text).unwrap_err();
            assert_eq!(
                diagnostic.message, "expected a binding name after `$` in string literal",
                "{text}"
            );
            assert_eq!(diagnostic.span, Some(Span::new(at, at + 1)), "{text}");
        }
        for text in [
            r#""${}""#,
            r#""${x""#,
            r#""${ x}""#,
            r#""${$x}""#,
            r#""${x y}""#,
            r#""${5}""#,
        ] {
            let diagnostic = parts(text).unwrap_err();
            assert_eq!(
                diagnostic.message, "expected a binding name and `}` after `${`",
                "{text}"
            );
            assert_eq!(diagnostic.span, Some(Span::new(1, 3)), "{text}");
        }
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
