//! Formats Questive source in its canonical style, for `qvfmt` (see
//! `docs/qvfmt.md`).
//!
//! The formatter checks that the file parses, then prints its tokens and
//! comments in source order, choosing only the whitespace between them.
//! Tokens and literals are copied from the source exactly, so the order of
//! declarations, members and statements cannot change, and every comment is
//! printed where it was. Before the result is returned, [`same_program`]
//! lexes it again and compares it with the input.

use crate::diagnostic::{Diagnostic, Report};
use crate::lexer::{self, TokenKind};
use crate::parser;
use crate::source::{DecodeError, FileId, Local, SourceFile, SourceMap};

/// Spaces per level of indentation.
const INDENT: usize = 4;

/// A formatted file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formatted {
    /// The formatted source.
    pub text: String,
    /// A warning for each tab in a string literal, which the formatted
    /// source still contains.
    pub warnings: Vec<Diagnostic>,
}

/// Formats `file`, which must have been placed in `files` whole. A file
/// that does not lex and parse gives the compiler's diagnostic.
pub fn format_file(files: &SourceMap, file: FileId) -> Result<Formatted, Diagnostic> {
    parser::parse_file(files, file)?;
    let source = files.file(file);
    let lexed = lexer::lex_with_comments(source).map_err(|error| error.locate(files, file))?;
    let elements = elements(source, &lexed);
    let text = Printer::new(source.text(), &elements).print();

    if let Some(at) = same_program(source.text(), &text) {
        let span = files.span(file, Local::new(at, at));
        return Err(Diagnostic::error(
            "formatting would change this file's program, so it is left unchanged",
        )
        .with_span(span)
        .with_label("the formatted source differs from here")
        .with_note("this is a bug in qvfmt; please report it with the file"));
    }

    let warnings = lexed
        .tokens
        .iter()
        .filter(|token| token.kind == TokenKind::Str)
        .flat_map(|token| {
            let literal = source.slice(token.span);
            literal.match_indices('\t').map(move |(i, _)| {
                let at = token.span.start + i;
                files.span(file, Local::new(at, at + 1))
            })
        })
        .map(|span| {
            Diagnostic::warning("tab in a string literal")
                .with_span(span)
                .with_label("kept, as it is part of the string")
                .with_note(
                    "the formatted source still contains this tab, so `qvfmt --check` \
                     reports the file",
                )
        })
        .collect();

    Ok(Formatted { text, warnings })
}

/// Formats the bytes of a source file, as [`format_file`] does, naming it
/// `name` in diagnostics. The bytes are decoded as the compiler decodes
/// them, so a byte-order mark is ignored, and is not in the output, and
/// invalid UTF-8 is an error at its first invalid byte.
///
/// Returns the formatted source, which is `None` if there is an error, and
/// a report of the error or the warnings, ready to render.
pub fn format_source(name: &str, bytes: &[u8]) -> (Option<String>, Report) {
    let file = match SourceFile::decode(name, bytes) {
        Ok(file) => file,
        Err(error) => return (None, DecodeError::into_report(error)),
    };
    let files = SourceMap::from(file);
    match format_file(&files, files.main_id()) {
        Ok(formatted) => (Some(formatted.text), Report::new(files, formatted.warnings)),
        Err(diagnostic) => (None, Report::new(files, vec![diagnostic])),
    }
}

/// A token or a comment, in the order they appear.
#[derive(Clone, Copy, Debug)]
enum Element {
    Token(TokenKind, Local),
    Comment(Local),
}

impl Element {
    fn range(self) -> Local {
        match self {
            Element::Token(_, range) | Element::Comment(range) => range,
        }
    }
}

/// The file's tokens, without the end of file, and its comments, in order.
fn elements(source: &SourceFile, lexed: &lexer::Lexed) -> Vec<Element> {
    let mut elements: Vec<Element> = lexed
        .tokens
        .iter()
        .filter(|token| token.kind != TokenKind::Eof)
        .map(|token| Element::Token(token.kind, token.span))
        .chain(lexed.comments.iter().map(|&range| Element::Comment(range)))
        .collect();
    elements.sort_by_key(|element| element.range().start);
    debug_assert!(
        elements
            .windows(2)
            .all(|pair| pair[0].range().end <= pair[1].range().start),
        "{}",
        source.name()
    );
    elements
}

/// A comment's text as it is printed: each tab replaced by spaces up to the
/// next multiple of four columns, counted from the comment's `//`, and the
/// spaces at its end removed. Neither change depends on where the comment
/// is printed, so a comment's form is the same in the input and the output.
pub fn comment_text(comment: &str) -> String {
    let mut text = String::with_capacity(comment.len());
    let mut column = 0;
    for c in comment.chars() {
        if c == '\t' {
            let next = (column / INDENT + 1) * INDENT;
            text.extend(std::iter::repeat_n(' ', next - column));
            column = next;
        } else {
            text.push(c);
            column += 1;
        }
    }
    text.truncate(text.trim_end_matches(' ').len());
    text
}

/// What separates the next thing printed from the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Break {
    /// Decided by the two tokens, as [`space_between`] does.
    Tokens,
    /// One space.
    Space,
    /// A new line.
    Line,
}

struct Printer<'a> {
    text: &'a str,
    elements: &'a [Element],
    out: String,
    /// The level of nesting in braces.
    depth: usize,
    /// What comes before the next thing printed.
    next: Break,
    /// Whether the current line has something on it.
    line_open: bool,
    /// Whether a statement or declaration has started and not ended, so
    /// that a line inside it is a continuation, indented one level more.
    inside: bool,
    /// Whether the last thing printed was an opening brace, after which no
    /// blank line is kept.
    after_open: bool,
    /// The last token printed, if any.
    last: Option<(TokenKind, &'a str)>,
}

impl<'a> Printer<'a> {
    fn new(text: &'a str, elements: &'a [Element]) -> Self {
        Printer {
            text,
            elements,
            out: String::new(),
            depth: 0,
            next: Break::Line,
            line_open: false,
            inside: false,
            after_open: false,
            last: None,
        }
    }

    fn print(mut self) -> String {
        let mut i = 0;
        while i < self.elements.len() {
            let gap = self.gap_before(i);
            match self.elements[i] {
                Element::Comment(range) => self.comment(range, gap),
                Element::Token(kind, range) => {
                    // `{` directly followed by `}` is printed as `{}`.
                    let close = match self.elements.get(i + 1) {
                        Some(&Element::Token(TokenKind::RBrace, close))
                            if kind == TokenKind::LBrace =>
                        {
                            i += 1;
                            Some(close)
                        }
                        _ => None,
                    };
                    let after = self.elements.get(i + 1).copied();
                    self.token(kind, range, gap, close, after);
                }
            }
            i += 1;
        }
        if self.line_open {
            self.out.push('\n');
        }
        self.out
    }

    /// The whitespace in the source before element `i`.
    fn gap_before(&self, i: usize) -> &'a str {
        let start = match i {
            0 => 0,
            _ => self.elements[i - 1].range().end,
        };
        &self.text[start..self.elements[i].range().start]
    }

    /// Ends the current line, if it has anything on it, and keeps one blank
    /// line if `gap` had one and one is allowed here.
    fn new_line(&mut self, gap: &str, blank_allowed: bool) {
        if self.line_open {
            self.out.push('\n');
            self.line_open = false;
        }
        let blank = gap.matches('\n').count() >= 2;
        if blank && blank_allowed && !self.out.is_empty() && !self.after_open {
            self.out.push('\n');
        }
    }

    fn indent(&mut self) {
        let levels = self.depth + usize::from(self.inside);
        self.out.extend(std::iter::repeat_n(' ', levels * INDENT));
    }

    fn comment(&mut self, range: Local, gap: &str) {
        let text = comment_text(&self.text[range.start..range.end]);
        let trailing = self.line_open && !gap.contains('\n');
        if trailing {
            self.out.push(' ');
        } else {
            self.new_line(gap, true);
            self.indent();
        }
        self.out.push_str(&text);
        self.line_open = true;
        self.after_open = false;
        // Nothing may follow a comment on its line.
        self.next = Break::Line;
    }

    /// Prints a token, or, if `close` is the `}` that directly follows a
    /// `{`, an empty block. `after` is the element that follows it.
    fn token(
        &mut self,
        kind: TokenKind,
        range: Local,
        gap: &str,
        close: Option<Local>,
        after: Option<Element>,
    ) {
        let text = &self.text[range.start..range.end];
        let empty_block = close.is_some();
        if kind == TokenKind::LBrace {
            // A `{` ends its heading, so on a line of its own, after a
            // comment, it is at the heading's indentation, not a
            // continuation's, like its `}`.
            self.inside = false;
        }
        if kind == TokenKind::RBrace {
            self.depth -= 1;
            self.inside = false;
            self.next = Break::Line;
        }
        let on_new_line = self.next == Break::Line || !self.line_open;
        if on_new_line {
            self.new_line(gap, kind != TokenKind::RBrace);
            self.indent();
        } else if self.next == Break::Space || self.space_between(kind) {
            self.out.push(' ');
        }

        if empty_block {
            self.out.push_str("{}");
        } else {
            self.out.push_str(text);
        }
        self.line_open = true;
        self.after_open = false;
        self.last = Some((kind, text));

        match kind {
            TokenKind::LBrace if !empty_block => {
                self.depth += 1;
                self.inside = false;
                self.after_open = true;
                self.next = Break::Line;
            }
            TokenKind::RBrace | TokenKind::LBrace => {
                self.inside = false;
                self.next = if self.is_else(after) {
                    Break::Space
                } else {
                    Break::Line
                };
            }
            TokenKind::Semi => {
                self.inside = false;
                self.next = Break::Line;
            }
            _ => {
                self.inside = true;
                self.next = Break::Tokens;
            }
        }
    }

    /// Whether `element` is the keyword `else`, which follows a closing
    /// brace on its line. A comment between them keeps `else` on the next.
    fn is_else(&self, element: Option<Element>) -> bool {
        matches!(element, Some(Element::Token(TokenKind::Ident, r))
            if &self.text[r.start..r.end] == "else")
    }

    /// Whether a space separates the last token printed from the next, of
    /// kind `next`, on the same line.
    fn space_between(&self, next: TokenKind) -> bool {
        use TokenKind::*;
        let Some((last, last_text)) = self.last else {
            return false;
        };
        if matches!(next, Semi | Comma | RParen | Dot | ColonColon) {
            return false;
        }
        if matches!(last, LParen | Dot | ColonColon | Bang) {
            return false;
        }
        // A call or a handler's arguments follow its name directly, but
        // `if` is a keyword, followed by its condition.
        if next == LParen && last == Ident {
            return last_text == "if";
        }
        true
    }
}

/// Where `output` stops being the same program as `input`, as a byte
/// offset in `input`, or `None` if it is the same. The same program has the
/// same tokens, each spelled exactly the same, and the same comments, as
/// [`comment_text`] prints them, in the same order, with comments and
/// tokens interleaved the same way. Positions and the whitespace between
/// them are not compared. Text that does not lex differs at its start.
pub fn same_program(input: &str, output: &str) -> Option<usize> {
    let lex = |text: &str| {
        let file = SourceFile::new("", text);
        let lexed = lexer::lex_with_comments(&file).ok()?;
        let elements = elements(&file, &lexed);
        Some(
            elements
                .into_iter()
                .map(|element| {
                    let range = element.range();
                    let text = &file.text()[range.start..range.end];
                    let key = match element {
                        Element::Token(kind, _) => (Some(kind), text.to_string()),
                        Element::Comment(_) => (None, comment_text(text)),
                    };
                    (range.start, key)
                })
                .collect::<Vec<_>>(),
        )
    };
    let Some(before) = lex(input) else {
        return Some(0);
    };
    let Some(after) = lex(output) else {
        return Some(0);
    };
    for (i, (at, key)) in before.iter().enumerate() {
        if after.get(i).map(|(_, other)| other) != Some(key) {
            return Some(*at);
        }
    }
    (after.len() != before.len()).then_some(input.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Formats `text`, which must succeed without warnings.
    fn fmt(text: &str) -> String {
        let (formatted, report) = format_source("t.qv", text.as_bytes());
        assert!(report.diagnostics.is_empty(), "{}", report.render());
        let formatted = formatted.unwrap();
        let (again, _) = format_source("t.qv", formatted.as_bytes());
        assert_eq!(again.unwrap(), formatted, "formatting is not idempotent");
        formatted
    }

    #[test]
    fn indentation_braces_and_spaces() {
        let messy = "object ego{location=beach;view=keeper_view;x=80;y   =  140;}\n\
                     room beach{picture=beach_picture;\n\
                     \ton enter{if($visits==1&&!$lost){print(\"Hi\");}else if $a>=2{gull.show(36,60);}\n\
                     else{$visits+=1;}}}";
        assert_eq!(
            fmt(messy),
            "object ego {\n    location = beach;\n    view = keeper_view;\n    x = 80;\n    \
             y = 140;\n}\nroom beach {\n    picture = beach_picture;\n    on enter {\n        \
             if ($visits == 1 && !$lost) {\n            print(\"Hi\");\n        } else if \
             $a >= 2 {\n            gull.show(36, 60);\n        } else {\n            \
             $visits += 1;\n        }\n    }\n}\n"
        );
    }

    #[test]
    fn small_constructs() {
        assert_eq!(fmt("use  world :: caves ;"), "use world::caves;\n");
        assert_eq!(
            fmt("unmanaged   object gull{view=v;}"),
            "unmanaged object gull {\n    view = v;\n}\n"
        );
        assert_eq!(
            fmt("object shell{words=\"shell\" , \"seashell\";}"),
            "object shell {\n    words = \"shell\", \"seashell\";\n}\n"
        );
        assert_eq!(
            fmt("area a { on key ( F6 ) { ego . set_view ( v ) ; } }"),
            "area a {\n    on key(F6) {\n        ego.set_view(v);\n    }\n}\n"
        );
        assert_eq!(
            fmt("var $x=1;let $y=($x+2)*3-$x%2/1;"),
            "var $x = 1;\nlet $y = ($x + 2) * 3 - $x % 2 / 1;\n"
        );
        assert_eq!(
            fmt("room r { on enter { if !(!$a||$b!=$c) {quit();} } }"),
            "room r {\n    on enter {\n        if !(!$a || $b != $c) {\n            quit();\n        \
             }\n    }\n}\n"
        );
        // A statement split over lines is joined.
        assert_eq!(fmt("var $x =\n    1\n    + 2;"), "var $x = 1 + 2;\n");
    }

    #[test]
    fn parentheses_are_kept() {
        assert_eq!(
            fmt("var $x = ((1)) + (2 * 3);"),
            "var $x = ((1)) + (2 * 3);\n"
        );
    }

    #[test]
    fn empty_bodies_and_blocks() {
        assert_eq!(fmt("room r {\n\n}"), "room r {}\n");
        assert_eq!(
            fmt("room r { on enter { } on exit {{ } { $x = 1; }} }"),
            "room r {\n    on enter {}\n    on exit {\n        {}\n        {\n            \
             $x = 1;\n        }\n    }\n}\n"
        );
        assert_eq!(fmt(""), "");
        assert_eq!(fmt("\n\n  \t\n"), "");
    }

    #[test]
    fn blank_lines() {
        // Runs of blank lines become one, and none are kept at the start or
        // end of the file or a block.
        assert_eq!(
            fmt(
                "\n\nvar $a = 1;\n\n\n\nvar $b = 2;\nvar $c = 3;\nroom r {\n\n  x = 1;\n\n  \
                 y = 2;\n\n}\n\n\n"
            ),
            "var $a = 1;\n\nvar $b = 2;\nvar $c = 3;\nroom r {\n    x = 1;\n\n    y = 2;\n}\n"
        );
        // Blank lines within a statement are not kept.
        assert_eq!(fmt("var $a =\n\n1;"), "var $a = 1;\n");
    }

    #[test]
    fn line_endings_and_trailing_space() {
        assert_eq!(
            fmt("room r {   \r\n  x = 1;  \r\n}\r\n"),
            "room r {\n    x = 1;\n}\n"
        );
    }

    #[test]
    fn tab_indentation_is_replaced() {
        assert_eq!(
            fmt("room r {\n\ton enter {\n\t\tprint(\"a\");\t\n\t}\n}\n"),
            "room r {\n    on enter {\n        print(\"a\");\n    }\n}\n"
        );
    }

    #[test]
    fn comments_on_their_own_lines() {
        assert_eq!(
            fmt("// Top.\n\n\n// Two.\nroom r {\n        // First.\n  x = 1;\n\n\n// Last.\n}\n"),
            "// Top.\n\n// Two.\nroom r {\n    // First.\n    x = 1;\n\n    // Last.\n}\n"
        );
        // A comment that is all a block holds keeps the block open.
        assert_eq!(
            fmt("room r { on enter {\n// Nothing yet.\n} }"),
            "room r {\n    on enter {\n        // Nothing yet.\n    }\n}\n"
        );
    }

    #[test]
    fn comments_after_code() {
        assert_eq!(
            fmt("room r { // The room.\n  x = 1;    // One.\n} // Done.\nvar $a = 1;//x"),
            "room r { // The room.\n    x = 1; // One.\n} // Done.\nvar $a = 1; //x\n"
        );
        assert_eq!(
            fmt("room r { on enter { if $a { // A.\n} else { // B.\n} } }"),
            "room r {\n    on enter {\n        if $a { // A.\n        } else { // B.\n        \
             }\n    }\n}\n"
        );
    }

    #[test]
    fn comments_inside_statements() {
        // A comment inside a statement ends its line, and the statement
        // goes on one level further in.
        assert_eq!(
            fmt("room r { on enter { gull.show(36, // Across.\n60); } }"),
            "room r {\n    on enter {\n        gull.show(36, // Across.\n            60);\n    \
             }\n}\n"
        );
        assert_eq!(
            fmt("var $a =\n// Why.\n1;"),
            "var $a =\n    // Why.\n    1;\n"
        );
        // A comment between `}` and `else` stays there.
        assert_eq!(
            fmt("room r { on enter { if $a {} // A.\nelse {} } }"),
            "room r {\n    on enter {\n        if $a {} // A.\n        else {}\n    }\n}\n"
        );
    }

    #[test]
    fn comment_text_is_kept() {
        assert_eq!(comment_text("// a\tb"), "// a    b");
        assert_eq!(comment_text("//\tx"), "//  x");
        assert_eq!(comment_text("// abc\td\t\te"), "// abc  d       e");
        assert_eq!(comment_text("// é\tx  \t "), "// é    x");
        assert_eq!(comment_text("//"), "//");
        // Tabs are expanded from the `//`, whatever the comment's
        // indentation.
        assert_eq!(
            fmt("room r {\n\t\t// a\tb\n}\n\t// c\t\td"),
            "room r {\n    // a    b\n}\n// c        d\n"
        );
        assert_eq!(
            fmt("// Héllo, \"world\" ${x} \\ { } ;"),
            "// Héllo, \"world\" ${x} \\ { } ;\n"
        );
    }

    #[test]
    fn literals_are_copied_exactly() {
        assert_eq!(
            fmt("room r{on enter{print( \"  a  b ${x} \\$ \\\\ \" );}}"),
            "room r {\n    on enter {\n        print(\"  a  b ${x} \\$ \\\\ \");\n    }\n}\n"
        );
        assert_eq!(fmt("var $n=0;"), "var $n = 0;\n");
    }

    #[test]
    fn tabs_in_strings_are_kept_with_a_warning() {
        let (formatted, report) = format_source("t.qv", b"picture p {\tfile = \"a\tb\t.agp\"; }");
        assert_eq!(
            formatted.unwrap(),
            "picture p {\n    file = \"a\tb\t.agp\";\n}\n"
        );
        assert!(!report.has_errors());
        let at: Vec<_> = report
            .diagnostics
            .iter()
            .map(|w| (w.message.as_str(), w.span.unwrap().start))
            .collect();
        assert_eq!(
            at,
            [
                ("tab in a string literal", 21),
                ("tab in a string literal", 23)
            ]
        );
    }

    #[test]
    fn members_keep_their_order() {
        // Each declaration's properties, bindings, handlers, rooms and
        // areas, interleaved, with comments between them.
        let source = "object o {\n    on take {}\n    // p\n    x = 1;\n    on drop {}\n    \
                      y = 2;\n}\nroom r {\n    on exit {}\n    var $a = 1;\n    // q\n    \
                      x = 1;\n    let $b = 2;\n    on enter {}\n    picture = p;\n}\narea a {\n    \
                      on enter {}\n    room s {}\n    // r\n    var $c = 1;\n    on exit {}\n    \
                      area b {\n        on key(F2) {}\n        room t {}\n    }\n    \
                      let $d = 2;\n}\n";
        assert_eq!(fmt(source), source);
    }

    #[test]
    fn invalid_source_is_an_error() {
        for text in ["room r {", "room \"x", "var $x = 07;", "room r { x = ; }"] {
            let (formatted, report) = format_source("t.qv", text.as_bytes());
            assert!(formatted.is_none() && report.has_errors(), "{text}");
        }
    }

    #[test]
    fn byte_order_marks_and_invalid_utf8() {
        // A byte-order mark is ignored, as the compiler ignores it, and the
        // output has none.
        let (formatted, _) = format_source("t.qv", b"\xEF\xBB\xBFroom  r {}\r\n");
        assert_eq!(formatted.unwrap(), "room r {}\n");
        // Diagnostics are placed as the compiler places them, after the
        // mark.
        let (formatted, report) = format_source("t.qv", b"\xEF\xBB\xBFroom r {");
        assert!(formatted.is_none());
        assert_eq!(report.diagnostics[0].span.unwrap().start, 8);
        assert!(report.render().contains("t.qv:1:9"), "{}", report.render());
        // Invalid UTF-8 is an error at its first invalid byte.
        let (formatted, report) = format_source("t.qv", b"room r {\n  \xFFx }");
        assert!(formatted.is_none());
        assert_eq!(report.diagnostics[0].message, "source is not valid UTF-8");
        assert!(report.render().contains("t.qv:2:3"), "{}", report.render());
    }

    #[test]
    fn braces_after_comments_stay_with_their_headings() {
        // A comment that puts a `{` on a line of its own leaves it at the
        // indentation of what it opens, with the body one level in.
        let cases = [
            (
                "room r { on enter { if $visits == 1 // First visit.\n{ print(\"Hello.\"); } } }",
                "room r {\n    on enter {\n        if $visits == 1 // First visit.\n        {\n            \
                 print(\"Hello.\");\n        }\n    }\n}\n",
            ),
            (
                "room r { on enter { if $a // A.\n{} else // B.\n{} } }",
                "room r {\n    on enter {\n        if $a // A.\n        {} else // B.\n        \
                 {}\n    }\n}\n",
            ),
            (
                "room r // The room.\n{ x = 1; }",
                "room r // The room.\n{\n    x = 1;\n}\n",
            ),
            ("room r // The room.\n{}", "room r // The room.\n{}\n"),
            (
                "area a { on key(F2) // Next.\n{ quit(); } }",
                "area a {\n    on key(F2) // Next.\n    {\n        quit();\n    }\n}\n",
            ),
            (
                "area a { on enter // Hi.\n{} }",
                "area a {\n    on enter // Hi.\n    {}\n}\n",
            ),
            (
                "area a { room r\n// The room.\n{} }",
                "area a {\n    room r\n        // The room.\n    {}\n}\n",
            ),
        ];
        for (input, output) in cases {
            assert_eq!(fmt(input), output, "{input}");
        }
    }

    #[test]
    fn same_program_compares_tokens_and_comments() {
        let input = "room r { // c\n    x = 1;\n    print(\"a\"); }";
        assert_eq!(same_program(input, input), None);
        // Whitespace, and a comment's tabs and trailing spaces, may change.
        assert_eq!(
            same_program(input, "room r {   // c   \n x  =  1 ; print( \"a\" ) ;\n}"),
            None
        );
        assert_eq!(same_program("// a\tb", "// a    b"), None);
        assert_eq!(same_program("// a\tb", "// a b"), Some(0));
        // Anything else is a mismatch, at its place in the input.
        let at = |text: &str| input.find(text).unwrap();
        let changed = [
            // A name, a number and a string spelled differently.
            ("room s { // c\n    x = 1;\n    print(\"a\"); }", at("r {")),
            ("room r { // c\n    x = 2;\n    print(\"a\"); }", at("1;")),
            (
                "room r { // c\n    x = 1;\n    print(\"a \"); }",
                at("\"a\""),
            ),
            ("room r { // c\n    x = 1;\n    print(a); }", at("\"a\"")),
            // A token added, dropped or swapped.
            (
                "room r { // c\n    x = 1;;\n    print(\"a\"); }",
                at("print"),
            ),
            ("room r { // c\n    x = 1\n    print(\"a\"); }", at(";")),
            ("room r { // c\n    1 = x;\n    print(\"a\"); }", at("x")),
            ("room r { // c\n    x = 1;\n    print(\"a\");", at("}")),
            // A comment moved across a token, changed, dropped or added.
            ("room r {\n    x = 1; // c\n    print(\"a\"); }", at("//")),
            ("room // c\nr {\n    x = 1;\n    print(\"a\"); }", at("r {")),
            ("room r { // C\n    x = 1;\n    print(\"a\"); }", at("//")),
            ("room r {\n    x = 1;\n    print(\"a\"); }", at("//")),
            (
                "room r { // c\n    x = 1;\n    print(\"a\"); } // d",
                input.len(),
            ),
            // Text that does not lex.
            ("room r { \"", 0),
        ];
        for (output, at) in changed {
            assert_eq!(same_program(input, output), Some(at), "{output}");
        }
    }
}
