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
use crate::lexer::{self, TokenKind, TokenKind::*};
use crate::parser;
use crate::source::{DecodeError, FileId, Local, SourceFile, SourceMap};

/// Spaces per level of indentation.
const INDENT: usize = 4;

/// The width, in columns, that lines are wrapped to by default.
pub const DEFAULT_MAX_WIDTH: usize = 100;

/// A formatted file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formatted {
    /// The formatted source.
    pub text: String,
    /// A warning for each tab in a string literal, which the formatted
    /// source still contains.
    pub warnings: Vec<Diagnostic>,
}

/// Formats `file`, which must have been placed in `files` whole, wrapping
/// lines longer than `max_width` columns where they can be. A file that
/// does not lex and parse gives the compiler's diagnostic.
pub fn format_file(
    files: &SourceMap,
    file: FileId,
    max_width: usize,
) -> Result<Formatted, Diagnostic> {
    parser::parse_file(files, file)?;
    let source = files.file(file);
    let lexed = lexer::lex_with_comments(source).map_err(|error| error.locate(files, file))?;
    let elements = elements(source, &lexed);
    let text = Printer::new(source.text(), &elements, max_width).print();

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
pub fn format_source(name: &str, bytes: &[u8], max_width: usize) -> (Option<String>, Report) {
    let file = match SourceFile::decode(name, bytes) {
        Ok(file) => file,
        Err(error) => return (None, DecodeError::into_report(error)),
    };
    let files = SourceMap::from(file);
    match format_file(&files, files.main_id(), max_width) {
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
    /// Decided by the two tokens, as [`Printer::space_between`] does.
    Tokens,
    /// One space.
    Space,
    /// A new line.
    Line,
}

/// A token on a line: its kind, its text, and whether a space comes
/// before it when it does not start the line.
#[derive(Clone, Copy, Debug)]
struct Piece<'a> {
    kind: TokenKind,
    text: &'a str,
    space: bool,
}

/// A line to print: its indentation in levels, and its tokens.
type Line<'a> = (usize, Vec<Piece<'a>>);

struct Printer<'a> {
    text: &'a str,
    elements: &'a [Element],
    max_width: usize,
    out: String,
    /// The level of nesting in braces.
    depth: usize,
    /// What comes before the next thing printed.
    next: Break,
    /// Whether a statement or declaration has started and not ended, so
    /// that a line inside it is a continuation, indented one level more.
    inside: bool,
    /// Whether the last thing printed was an opening brace, after which no
    /// blank line is kept.
    after_open: bool,
    /// The last token printed, if any.
    last: Option<(TokenKind, &'a str)>,
    /// Whether a line has been started and not yet written.
    line_open: bool,
    /// The current line's indentation, in levels.
    line_level: usize,
    /// Whether the current line starts a statement or declaration, rather
    /// than continuing one that a comment broke.
    line_starts: bool,
    /// The current line's tokens.
    line: Vec<Piece<'a>>,
    /// The comment that ends the current line, if any.
    line_comment: Option<String>,
}

impl<'a> Printer<'a> {
    fn new(text: &'a str, elements: &'a [Element], max_width: usize) -> Self {
        Printer {
            text,
            elements,
            max_width,
            out: String::new(),
            depth: 0,
            next: Break::Line,
            inside: false,
            after_open: false,
            last: None,
            line_open: false,
            line_level: 0,
            line_starts: true,
            line: Vec::new(),
            line_comment: None,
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
        self.flush();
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

    /// Starts a line, at the current indentation.
    fn start_line(&mut self) {
        self.line_open = true;
        self.line_level = self.depth + usize::from(self.inside);
        self.line_starts = !self.inside;
    }

    /// Writes the current line, if there is one, wrapped if it is too long
    /// and may be.
    fn flush(&mut self) {
        if !self.line_open {
            return;
        }
        self.line_open = false;
        let line = std::mem::take(&mut self.line);
        let comment = self.line_comment.take();
        // Only a whole statement or heading is wrapped: one that a comment
        // has broken is left as it is, so the comment stays where it is.
        let whole = self.line_starts
            && line
                .last()
                .is_some_and(|piece| matches!(piece.kind, Semi | LBrace | RBrace));
        let lines = if whole {
            wrap_headings(&line, self.line_level, self.max_width)
                .unwrap_or_else(|| vec![(self.line_level, line)])
        } else {
            vec![(self.line_level, line)]
        };
        let count = lines.len();
        for (i, (level, pieces)) in lines.into_iter().enumerate() {
            self.out.extend(std::iter::repeat_n(' ', level * INDENT));
            self.out.push_str(&render(&pieces));
            if i + 1 == count
                && let Some(comment) = &comment
            {
                if !pieces.is_empty() {
                    self.out.push(' ');
                }
                self.out.push_str(comment);
            }
            self.out.push('\n');
        }
    }

    /// Ends the current line, if there is one, and keeps one blank line if
    /// `gap` had one and one is allowed here.
    fn new_line(&mut self, gap: &str, blank_allowed: bool) {
        self.flush();
        let blank = gap.matches('\n').count() >= 2;
        if blank && blank_allowed && !self.out.is_empty() && !self.after_open {
            self.out.push('\n');
        }
    }

    fn comment(&mut self, range: Local, gap: &str) {
        let text = comment_text(&self.text[range.start..range.end]);
        let trailing = self.line_open && !gap.contains('\n');
        if !trailing {
            self.new_line(gap, true);
            self.start_line();
        }
        self.line_comment = Some(text);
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
        if kind == LBrace {
            // A `{` ends its heading, so on a line of its own, after a
            // comment, it is at the heading's indentation, not a
            // continuation's, like its `}`.
            self.inside = false;
        }
        if kind == RBrace {
            self.depth -= 1;
            self.inside = false;
            self.next = Break::Line;
        }
        let space = if self.next == Break::Line || !self.line_open {
            self.new_line(gap, kind != RBrace);
            self.start_line();
            false
        } else {
            self.next == Break::Space || self.space_between(kind)
        };
        self.line.push(Piece {
            kind,
            text: if empty_block { "{}" } else { text },
            space,
        });
        self.after_open = false;
        self.last = Some((kind, text));

        match kind {
            LBrace if !empty_block => {
                self.depth += 1;
                self.inside = false;
                self.after_open = true;
                self.next = Break::Line;
            }
            RBrace | LBrace => {
                self.inside = false;
                self.next = if self.is_else(after) {
                    Break::Space
                } else {
                    Break::Line
                };
            }
            Semi => {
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
        matches!(element, Some(Element::Token(Ident, r))
            if &self.text[r.start..r.end] == "else")
    }

    /// Whether a space separates the last token printed from the next, of
    /// kind `next`, on the same line.
    fn space_between(&self, next: TokenKind) -> bool {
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

/// The text of a line's tokens, with their spaces.
fn render(pieces: &[Piece]) -> String {
    let mut text = String::new();
    for (i, piece) in pieces.iter().enumerate() {
        if i > 0 && piece.space {
            text.push(' ');
        }
        text.push_str(piece.text);
    }
    text
}

/// Whether tokens fit on one line at indentation `level`. Columns are
/// counted in Unicode scalar values, as diagnostics count them.
fn fits(pieces: &[Piece], level: usize, max_width: usize) -> bool {
    level * INDENT + render(pieces).chars().count() <= max_width
}

/// Each token's depth in parentheses, counted before the token, so that
/// a `(` and its `)` are at the depth of what is around them.
fn depths(pieces: &[Piece]) -> Vec<usize> {
    let mut depth = 0usize;
    pieces
        .iter()
        .map(|piece| {
            if piece.kind == RParen {
                depth = depth.saturating_sub(1);
            }
            let at = depth;
            if piece.kind == LParen {
                depth += 1;
            }
            at
        })
        .collect()
}

/// Breaks a line into lines that each fit in `max_width` columns, as
/// [`wrap`] does, but each heading of it on its own: a line may hold
/// several, as in `if $a {} else if $b {}`, and one heading's condition is
/// never broken as though it went on into the next's.
///
/// Each heading after the first follows the line the one before ended,
/// with its `{}`, if they fit together. If they do not, a heading that was
/// whole is broken before its `{}`, which goes on a line of its own, as a
/// broken heading's does, and the next heading follows it there.
fn wrap_headings<'a>(
    pieces: &[Piece<'a>],
    level: usize,
    max_width: usize,
) -> Option<Vec<Line<'a>>> {
    // Each heading ends at its `{}`; the last may end in a `{` or `;`.
    let mut headings = pieces
        .split_inclusive(|piece| piece.kind == LBrace)
        .peekable();
    let mut lines = Vec::new();
    // The line the last heading ended, which the next may follow on, and
    // whether that heading is whole on it.
    let mut open: Vec<Piece<'a>> = Vec::new();
    let mut whole = false;
    while let Some(heading) = headings.next() {
        let mut current = open.clone();
        current.extend_from_slice(heading);
        if whole && !fits(&current, level, max_width) {
            let (brace, before) = open.split_last()?;
            lines.push((level, before.to_vec()));
            current = vec![*brace];
            current.extend_from_slice(heading);
        }
        let mut wrapped = wrap(&current, level, max_width)?;
        if headings.peek().is_none() {
            lines.append(&mut wrapped);
            break;
        }
        // Only a line at the heading's level, ending in its `{}`, is
        // followed by the next heading.
        match wrapped.pop() {
            Some((at, last)) if at == level => {
                whole = wrapped.is_empty();
                lines.append(&mut wrapped);
                open = last;
            }
            _ => return None,
        }
    }
    Some(lines)
}

/// Breaks a statement or heading into lines that each fit in `max_width`
/// columns, at the first of these that makes them fit: its argument list,
/// its property's list of values, or its binary operators of lowest
/// precedence, each part being broken again by the same rules if it is too
/// long. `None` if it cannot be made to fit.
fn wrap<'a>(pieces: &[Piece<'a>], level: usize, max_width: usize) -> Option<Vec<Line<'a>>> {
    wrap_at(pieces, level, level + 1, max_width)
}

/// Breaks tokens as [`wrap`] does, starting at indentation `level`, with
/// the continuations of a break at binary operators at `continued`.
fn wrap_at<'a>(
    pieces: &[Piece<'a>],
    level: usize,
    continued: usize,
    max_width: usize,
) -> Option<Vec<Line<'a>>> {
    if fits(pieces, level, max_width) {
        return Some(vec![(level, pieces.to_vec())]);
    }
    let depths = depths(pieces);
    // A binary operator outside parentheses, after the first token, which
    // may be the operator a continuation starts with.
    let operators: Vec<(usize, usize)> = pieces
        .iter()
        .enumerate()
        .skip(1)
        .filter(|&(i, _)| depths[i] == 0)
        .filter_map(|(i, piece)| parser::binary_precedence(piece.kind).map(|p| (i, p)))
        .collect();
    if operators.is_empty() {
        if let Some(lines) = wrap_arguments(pieces, &depths, level, max_width) {
            return Some(lines);
        }
        if let Some(lines) = wrap_values(pieces, &depths, level, max_width) {
            return Some(lines);
        }
        return None;
    }
    wrap_operators(pieces, &operators, level, continued, max_width)
}

/// Puts each argument of the line's argument list on a line of its own,
/// one level in, if the line has exactly one list outside parentheses and
/// the list is not a lone string.
fn wrap_arguments<'a>(
    pieces: &[Piece<'a>],
    depths: &[usize],
    level: usize,
    max_width: usize,
) -> Option<Vec<Line<'a>>> {
    // A call's or a handler's `(` follows its name with no space; a `(`
    // after `if` or an operator opens a parenthesized expression.
    let mut opens = (1..pieces.len()).filter(|&i| {
        depths[i] == 0
            && pieces[i].kind == LParen
            && pieces[i - 1].kind == Ident
            && !pieces[i].space
    });
    let open = opens.next()?;
    if opens.next().is_some() {
        return None;
    }
    let close = (open + 1..pieces.len()).find(|&i| depths[i] == 0 && pieces[i].kind == RParen)?;
    // An empty list has nothing to break, and a list of one string, such
    // as a message, is kept whole, so that every message reads the same,
    // however long.
    if close == open + 1 || (close == open + 2 && pieces[open + 1].kind == Str) {
        return None;
    }
    let head = &pieces[..=open];
    let tail = &pieces[close..];
    if !fits(head, level, max_width) || !fits(tail, level, max_width) {
        return None;
    }
    let mut lines = vec![(level, head.to_vec())];
    let mut start = open + 1;
    for i in open + 1..=close {
        if i == close || (depths[i] == 1 && pieces[i].kind == Comma) {
            // Each argument keeps the comma after it.
            let end = if i == close { close } else { i + 1 };
            lines.extend(wrap(&pieces[start..end], level + 1, max_width)?);
            start = i + 1;
        }
    }
    lines.push((level, tail.to_vec()));
    Some(lines)
}

/// Puts each value of a property's list of values on a line of its own,
/// one level in, with the `;` after the last.
fn wrap_values<'a>(
    pieces: &[Piece<'a>],
    depths: &[usize],
    level: usize,
    max_width: usize,
) -> Option<Vec<Line<'a>>> {
    let commas: Vec<usize> = (0..pieces.len())
        .filter(|&i| depths[i] == 0 && pieces[i].kind == Comma)
        .collect();
    if commas.is_empty() {
        return None;
    }
    let eq = (0..commas[0]).find(|&i| depths[i] == 0 && pieces[i].kind == Eq)?;
    let head = &pieces[..=eq];
    if !fits(head, level, max_width) {
        return None;
    }
    let mut lines = vec![(level, head.to_vec())];
    let mut start = eq + 1;
    for &comma in &commas {
        lines.extend(wrap(&pieces[start..=comma], level + 1, max_width)?);
        start = comma + 1;
    }
    lines.extend(wrap(&pieces[start..], level + 1, max_width)?);
    Some(lines)
}

/// Breaks the line before each of its binary operators of the lowest
/// precedence it has outside parentheses, with each continuation at
/// indentation `continued`. A heading's `{` then goes on a line of its own.
///
/// The first operand, before the first break, is broken again if it is too
/// long, with its own continuations a level further in, so that they are
/// not mistaken for continuations at this level.
fn wrap_operators<'a>(
    pieces: &[Piece<'a>],
    operators: &[(usize, usize)],
    level: usize,
    continued: usize,
    max_width: usize,
) -> Option<Vec<Line<'a>>> {
    let lowest = operators.iter().map(|&(_, p)| p).min()?;
    let (body, brace) = match pieces.split_last() {
        Some((last, body)) if last.kind == LBrace => (body, Some(*last)),
        _ => (pieces, None),
    };
    let mut lines = Vec::new();
    let mut start = 0;
    let breaks = operators
        .iter()
        .filter(|&&(i, p)| p == lowest && i < body.len())
        .map(|&(i, _)| i);
    for at in breaks.chain(std::iter::once(body.len())) {
        let part = &body[start..at];
        lines.extend(if start == 0 {
            wrap_at(part, level, continued + 1, max_width)?
        } else {
            wrap(part, continued, max_width)?
        });
        start = at;
    }
    if let Some(brace) = brace {
        lines.push((
            level,
            vec![Piece {
                space: false,
                ..brace
            }],
        ));
    }
    Some(lines)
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

    fn format_source_100(name: &str, bytes: &[u8]) -> (Option<String>, Report) {
        format_source(name, bytes, DEFAULT_MAX_WIDTH)
    }

    /// Formats `text`, which must succeed without warnings.
    fn fmt(text: &str) -> String {
        let (formatted, report) = format_source_100("t.qv", text.as_bytes());
        assert!(report.diagnostics.is_empty(), "{}", report.render());
        let formatted = formatted.unwrap();
        let (again, _) = format_source_100("t.qv", formatted.as_bytes());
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
            fmt("verb look{grammar=\"look\" , \"look at <object>\";default{quit();}}"),
            "verb look {\n    grammar = \"look\", \"look at <object>\";\n    default {\n        \
             quit();\n    }\n}\n"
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

    /// Formats `text` at `width` columns, which must succeed and be
    /// idempotent.
    fn fmt_at(width: usize, text: &str) -> String {
        let (formatted, report) = format_source("t.qv", text.as_bytes(), width);
        let formatted = formatted.unwrap_or_else(|| panic!("{}", report.render()));
        let (again, _) = format_source("t.qv", formatted.as_bytes(), width);
        assert_eq!(again.unwrap(), formatted, "formatting is not idempotent");
        formatted
    }

    /// The body of an `on enter` handler, at indentation 8.
    fn in_handler(statements: &str) -> String {
        format!("room r {{\n    on enter {{\n{statements}    }}\n}}\n")
    }

    #[test]
    fn scripted_walks() {
        assert_eq!(
            fmt("area a{on walk_end ( ego ){ego . walk(west,$n+1 ,2) ;ego.stop( );}}"),
            "area a {\n    on walk_end(ego) {\n        ego.walk(west, $n + 1, 2);\n        \
             ego.stop();\n    }\n}\n"
        );
    }

    #[test]
    fn plays() {
        assert_eq!(
            fmt(
                "room r{on play_end ( ego ){ego . play(4,$n*2) ;if ego.has_loop( 5 ){ego.release_loop( );}}}"
            ),
            "room r {\n    on play_end(ego) {\n        ego.play(4, $n * 2);\n        \
             if ego.has_loop(5) {\n            ego.release_loop();\n        }\n    }\n}\n"
        );
    }

    #[test]
    fn with_statements() {
        assert_eq!(
            fmt(
                "room r{on enter{with   ego . suspend_control{quit();}with ego.suspend_control\n{ }}}"
            ),
            "room r {\n    on enter {\n        with ego.suspend_control {\n            \
             quit();\n        }\n        with ego.suspend_control {}\n    }\n}\n"
        );
        // With the sigil, `with` is an ordinary variable name; without it,
        // it is reserved.
        assert_eq!(fmt("var $with=1;"), "var $with = 1;\n");
        let (formatted, report) = format_source_100("t.qv", b"room with {}");
        assert_eq!(formatted, None);
        assert_eq!(
            report.diagnostics[0].message,
            "`with` is reserved and cannot be used as a name"
        );
    }

    #[test]
    fn argument_lists_are_wrapped() {
        let source = in_handler("ego.move_to(underground_pool, 110, 150);\n");
        assert_eq!(
            fmt_at(32, &source),
            in_handler(
                "        ego.move_to(\n            underground_pool,\n            110,\n            \
                 150\n        );\n"
            )
        );
        // A line exactly at the width is not wrapped.
        assert_eq!(fmt_at(48, &source), fmt_at(100, &source));
        assert_ne!(fmt_at(47, &source), fmt_at(48, &source));
        // An argument that is still too long is broken again.
        assert_eq!(
            fmt_at(
                40,
                &in_handler("gull.show(crab.distance_to(beach, 10, 20), 36, 60);\n")
            ),
            in_handler(
                "        gull.show(\n            crab.distance_to(\n                beach,\n                \
                 10,\n                20\n            ),\n            36,\n            60\n        \
                 );\n"
            )
        );
        // A handler's arguments.
        assert_eq!(
            fmt_at(30, "area a { on key(F2, F3, F4, F6, F8, F10) {} }"),
            "area a {\n    on key(\n        F2,\n        F3,\n        F4,\n        F6,\n        \
             F8,\n        F10\n    ) {}\n}\n"
        );
    }

    #[test]
    fn lists_of_values_are_wrapped() {
        assert_eq!(
            fmt_at(
                40,
                "object shell { words = \"shell\", \"seashell\", \"conch\", \"whelk\"; }"
            ),
            "object shell {\n    words =\n        \"shell\",\n        \"seashell\",\n        \
             \"conch\",\n        \"whelk\";\n}\n"
        );
    }

    #[test]
    fn binary_operators_are_wrapped_by_precedence() {
        let condition = "if $tide_is_out && $lantern_lit && $visits_to_the_caves > 2 \
                         || $has_rope && $knows_the_way { quit(); }\n";
        // The design's example: broken at the lowest precedence, `||`, with
        // the `{` on a line of its own.
        assert_eq!(
            fmt_at(80, &in_handler(condition)),
            in_handler(
                "        if $tide_is_out && $lantern_lit && $visits_to_the_caves > 2\n            \
                 || $has_rope && $knows_the_way\n        {\n            quit();\n        }\n"
            )
        );
        // A first operand still too long is broken at the next level, its
        // continuations further in than the `||`.
        assert_eq!(
            fmt_at(50, &in_handler(condition)),
            in_handler(
                "        if $tide_is_out\n                && $lantern_lit\n                \
                 && $visits_to_the_caves > 2\n            || $has_rope && $knows_the_way\n        \
                 {\n            quit();\n        }\n"
            )
        );
        assert_eq!(
            fmt_at(
                60,
                "var $total_of_everything = $first_value * 2 + $second_value * 3 + $third_value;"
            ),
            "var $total_of_everything = $first_value * 2\n    + $second_value * 3\n    \
             + $third_value;\n"
        );
        // `else if`, and an empty body.
        assert_eq!(
            fmt_at(
                50,
                &in_handler(
                    "if $a { quit(); } else if $tide_is_out && $lantern_lit || $has_rope { \
                     quit(); }\n"
                )
            ),
            in_handler(
                "        if $a {\n            quit();\n        } else if $tide_is_out && \
                 $lantern_lit\n            || $has_rope\n        {\n            quit();\n        \
                 }\n"
            )
        );
        assert_eq!(
            fmt_at(
                40,
                &in_handler("if $tide_is_out && $lantern_lit || $has_rope {}\n")
            ),
            in_handler(
                "        if $tide_is_out && $lantern_lit\n            || $has_rope\n        {}\n"
            )
        );
        // Operators outside parentheses are broken before an argument list.
        assert_eq!(
            fmt_at(
                40,
                &in_handler("if lamp.lit(beach, cove) && $raining_hard_now { quit(); }\n")
            ),
            in_handler(
                "        if lamp.lit(beach, cove)\n            && $raining_hard_now\n        {\n            \
                 quit();\n        }\n"
            )
        );
    }

    #[test]
    fn each_heading_of_a_line_is_wrapped_on_its_own() {
        // An empty block keeps the `else if` after it on its line, but
        // each condition is broken only at its own operators: `||` in the
        // first, `&&` in the second, not one expression across both.
        let chain = "if $first || $second {} else if $third && $fourth {}\n";
        assert_eq!(
            fmt_at(40, &in_handler(chain)),
            in_handler("        if $first || $second\n        {} else if $third && $fourth {}\n")
        );
        assert_eq!(
            fmt_at(30, &in_handler(chain)),
            in_handler(
                "        if $first\n            || $second\n        {} else if $third\n            \
                 && $fourth\n        {}\n"
            )
        );
        // Precedences differing the other way, and a last block that is
        // not empty.
        let chain = "if $first && $second || $third {} \
                     else if $third || $fourth && $first {} else { quit(); }\n";
        assert_eq!(
            fmt_at(40, &in_handler(chain)),
            in_handler(
                "        if $first && $second\n            || $third\n        {} else if $third\n            \
                 || $fourth && $first\n        {} else {\n            quit();\n        }\n"
            )
        );
        // Headings that fit together stay together.
        let chain = "if $first {} else if $second {} else if $third {} else {}\n";
        assert_eq!(
            fmt_at(60, &in_handler(chain)),
            in_handler(
                "        if $first {} else if $second {} else if $third\n        {} else {}\n"
            )
        );
        assert_eq!(
            fmt_at(100, &in_handler(chain)),
            in_handler(&format!("        {chain}"))
        );
    }

    #[test]
    fn wrapping_depends_on_the_width() {
        let source = "var $total = $first_value_of_the_day * 2 + $second_value_of_the_day * 3 \
                      + $third_value_of_the_day * 4;";
        assert_eq!(source.len(), 102);
        assert_eq!(fmt_at(120, source), format!("{source}\n"));
        assert_eq!(
            fmt_at(100, source),
            "var $total = $first_value_of_the_day * 2\n    + $second_value_of_the_day * 3\n    \
             + $third_value_of_the_day * 4;\n"
        );
        assert_eq!(fmt_at(80, source), fmt_at(100, source));
        // Only what is too long at a width is wrapped.
        let short = "var $a = $first_value_of_the_day * 2 + $second_value_of_the_day * 3;";
        assert_eq!(short.len(), 68);
        assert_eq!(fmt_at(80, short), format!("{short}\n"));
        assert_eq!(
            fmt_at(60, short),
            "var $a = $first_value_of_the_day * 2\n    + $second_value_of_the_day * 3;\n"
        );
        // Columns are characters, not bytes.
        let accented = "var $a = $b + $c; // ééééé";
        assert_eq!(fmt_at(17, accented), format!("{accented}\n"));
    }

    #[test]
    fn what_cannot_be_broken_is_left_whole() {
        // A name, a lone string and a line whose breaks would not make it
        // fit are left as they are, however long.
        for (width, statement) in [
            (20, "var $an_extremely_long_name_that_cannot_break = 1;\n"),
            (
                40,
                "print(\"A message that is far too long for forty columns.\");\n",
            ),
            (40, "lamp.say(\"A message that is too long.\", 1);\n"),
            (
                40,
                "$visits_to_the_caves += $first_value * 2 + $second_value;\n",
            ),
            (
                30,
                "if $tide_is_out && $visits_to_the_caves > 2 || $has_rope {}\n",
            ),
            // A parenthesized expression is not broken inside.
            (40, "if ($first_condition || $second_condition) {}\n"),
        ] {
            let source = in_handler(&format!("        {statement}"));
            assert_eq!(fmt_at(width, &source), source, "{statement}");
        }
    }

    #[test]
    fn comments_and_wrapping() {
        // A comment after a statement is not counted, and stays after it.
        assert_eq!(
            fmt_at(
                40,
                &in_handler("ego.move_to(underground_pool, 110, 150); // Go.\n")
            ),
            in_handler(
                "        ego.move_to(\n            underground_pool,\n            110,\n            \
                 150\n        ); // Go.\n"
            )
        );
        // A statement a comment has broken is not wrapped.
        let broken =
            in_handler("        ego.move_to(underground_pool, // Go.\n            110, 150);\n");
        assert_eq!(fmt_at(30, &broken), broken);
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
    fn object_bindings() {
        assert_eq!(
            fmt("object lamp{var $lit=false;let $n=lamp . $m+1;on take{lamp . $lit=!lamp.$lit;}}"),
            "object lamp {\n    var $lit = false;\n    let $n = lamp.$m + 1;\n    on take {\n        \
             lamp.$lit = !lamp.$lit;\n    }\n}\n"
        );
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
        let (formatted, report) =
            format_source_100("t.qv", b"picture p {\tfile = \"a\tb\t.agp\"; }");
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
            let (formatted, report) = format_source_100("t.qv", text.as_bytes());
            assert!(formatted.is_none() && report.has_errors(), "{text}");
        }
    }

    #[test]
    fn byte_order_marks_and_invalid_utf8() {
        // A byte-order mark is ignored, as the compiler ignores it, and the
        // output has none.
        let (formatted, _) = format_source_100("t.qv", b"\xEF\xBB\xBFroom  r {}\r\n");
        assert_eq!(formatted.unwrap(), "room r {}\n");
        // Diagnostics are placed as the compiler places them, after the
        // mark.
        let (formatted, report) = format_source_100("t.qv", b"\xEF\xBB\xBFroom r {");
        assert!(formatted.is_none());
        assert_eq!(report.diagnostics[0].span.unwrap().start, 8);
        assert!(report.render().contains("t.qv:1:9"), "{}", report.render());
        // Invalid UTF-8 is an error at its first invalid byte.
        let (formatted, report) = format_source_100("t.qv", b"room r {\n  \xFFx }");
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
