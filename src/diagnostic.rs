//! Source-located compiler diagnostics.

use std::fmt::Write;

use unicode_width::UnicodeWidthStr;

use crate::source::{SourceMap, Span};

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// Compilation fails.
    Error,
    /// Reported, but compilation still succeeds.
    Warning,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// A compiler message, optionally pointing at a span of the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub span: Option<Span>,
    pub label: Option<String>,
    pub notes: Vec<Note>,
}

/// Additional information attached to a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub message: String,
    pub span: Option<Span>,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>) -> Self {
        Diagnostic::new(Severity::Error, message)
    }

    pub fn warning(message: impl Into<String>) -> Self {
        Diagnostic::new(Severity::Warning, message)
    }

    fn new(severity: Severity, message: impl Into<String>) -> Self {
        Diagnostic {
            severity,
            message: message.into(),
            span: None,
            label: None,
            notes: Vec::new(),
        }
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    pub fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    /// Text shown next to the underlined span.
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_note(mut self, message: impl Into<String>) -> Self {
        self.notes.push(Note {
            message: message.into(),
            span: None,
        });
        self
    }

    pub fn with_note_at(mut self, span: Span, message: impl Into<String>) -> Self {
        self.notes.push(Note {
            message: message.into(),
            span: Some(span),
        });
        self
    }

    /// Renders the diagnostic for a terminal, quoting the source. A
    /// diagnostic without a span is shown at the main source file.
    pub fn render(&self, files: &SourceMap) -> String {
        let mut out = String::new();
        writeln!(out, "{}: {}", self.severity.label(), escape(&self.message)).unwrap();
        match self.span {
            Some(span) => snippet(&mut out, files, span, self.label.as_deref()),
            None => writeln!(out, " --> {}", escape(files.main().name())).unwrap(),
        }
        for note in &self.notes {
            match note.span {
                Some(span) => {
                    writeln!(out, "note: {}", escape(&note.message)).unwrap();
                    snippet(&mut out, files, span, None);
                }
                None => writeln!(out, "  = note: {}", escape(&note.message)).unwrap(),
            }
        }
        out
    }
}

/// Writes the location, source line and underline for a span.
///
/// The reported column counts Unicode scalar values in the original source.
/// The underline is positioned using the terminal display width of the
/// escaped line, so wide characters take two cells and combining marks none.
fn snippet(out: &mut String, files: &SourceMap, span: Span, label: Option<&str>) {
    let (file, start) = files.locate(span.start);
    let end = (start + (span.end - span.start)).min(file.text().len());
    let (line, column) = file.line_col(start);
    let text = file.line_text(line);
    let (end_line, end_column) = file.line_col(end);
    let start = column - 1;
    let end = if end_line == line {
        end_column - 1
    } else {
        text.chars().count()
    };

    let mut shown = String::new();
    let mut indent = 0;
    let mut width = 0;
    for (i, c) in text.chars().enumerate() {
        let display = display_char(c);
        let cells = display.width();
        if i < start {
            indent += cells;
        } else if i < end {
            width += cells;
        }
        shown.push_str(&display);
    }

    let pad = " ".repeat(line.to_string().len());
    writeln!(out, "{pad}--> {}:{line}:{column}", escape(file.name())).unwrap();
    writeln!(out, "{pad} |").unwrap();
    writeln!(out, "{line} | {shown}").unwrap();
    let indent = " ".repeat(indent);
    let underline = "^".repeat(width.max(1));
    match label {
        Some(label) => writeln!(out, "{pad} | {indent}{underline} {}", escape(label)).unwrap(),
        None => writeln!(out, "{pad} | {indent}{underline}").unwrap(),
    }
}

/// Escapes text for display in a terminal, so that control characters in
/// source or file names cannot act as terminal control sequences.
pub fn escape(text: &str) -> String {
    text.chars().map(display_char).collect()
}

/// How a character is displayed in diagnostics. Tabs become four spaces;
/// control characters (C0, DEL and C1) and bidirectional formatting
/// characters, which can reorder how the line appears, become `<U+XXXX>`.
fn display_char(c: char) -> String {
    match c {
        '\t' => "    ".to_string(),
        '\u{061C}'
        | '\u{200E}'
        | '\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2066}'..='\u{2069}' => {
            format!("<U+{:04X}>", c as u32)
        }
        c if c.is_control() => format!("<U+{:04X}>", c as u32),
        c => c.to_string(),
    }
}

/// Diagnostics for a program, with its source files.
#[derive(Debug)]
pub struct Report {
    pub files: SourceMap,
    pub diagnostics: Vec<Diagnostic>,
}

impl Report {
    pub fn new(files: impl Into<SourceMap>, diagnostics: Vec<Diagnostic>) -> Self {
        Report {
            files: files.into(),
            diagnostics,
        }
    }

    /// Whether any diagnostic is an error, so compilation fails.
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    /// Renders every diagnostic, separated by blank lines.
    pub fn render(&self) -> String {
        self.diagnostics
            .iter()
            .map(|diagnostic| diagnostic.render(&self.files))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::SourceFile;

    #[test]
    fn renders_span_label_and_notes() {
        let file = SourceFile::new("game.qv", "room a {}\nroom a {}\n");
        let diagnostic = Diagnostic::error("`a` is declared more than once")
            .with_span(Span::new(15, 16))
            .with_label("redeclared")
            .with_note_at(Span::new(5, 6), "first declared here")
            .with_note("reopening declarations is not supported yet");
        assert_eq!(
            diagnostic.render(&SourceMap::from(file)),
            "\
error: `a` is declared more than once
 --> game.qv:2:6
  |
2 | room a {}
  |      ^ redeclared
note: first declared here
 --> game.qv:1:6
  |
1 | room a {}
  |      ^
  = note: reopening declarations is not supported yet
"
        );
    }

    #[test]
    fn renders_notes_in_other_files() {
        // `main.qv` imports `world.qv` after its first line.
        let mut files = SourceMap::new();
        let main = files.add(SourceFile::new("main.qv", "use world;\nroom a {}\n"));
        let world = files.add(SourceFile::new("world.qv", "room a {}\n"));
        files.place(main, 0, 11);
        let world_base = files.place(world, 0, 10);
        let main_base = files.place(main, 11, 21);
        let diagnostic = Diagnostic::error("`a` is declared more than once")
            .with_span(Span::new(main_base + 5, main_base + 6))
            .with_note_at(
                Span::new(world_base + 5, world_base + 6),
                "first declared here",
            );
        assert_eq!(
            diagnostic.render(&files),
            "\
error: `a` is declared more than once
 --> main.qv:2:6
  |
2 | room a {}
  |      ^
note: first declared here
 --> world.qv:1:6
  |
1 | room a {}
  |      ^
"
        );
        // A diagnostic without a span is shown at the main file.
        assert_eq!(
            Diagnostic::error("x").render(&files),
            "error: x\n --> main.qv\n"
        );
    }

    #[test]
    fn renders_warning() {
        let file = SourceFile::new("game.qv", "room a {}\n");
        let diagnostic = Diagnostic::warning("unused room").with_span(Span::new(5, 6));
        assert!(!diagnostic.is_error());
        assert!(
            diagnostic
                .render(&SourceMap::from(file))
                .starts_with("warning: unused room\n")
        );
    }

    #[test]
    fn only_errors_fail_a_report() {
        let file = || SourceFile::new("game.qv", "");
        assert!(!Report::new(file(), vec![]).has_errors());
        assert!(!Report::new(file(), vec![Diagnostic::warning("w")]).has_errors());
        let mixed = vec![Diagnostic::warning("w"), Diagnostic::error("e")];
        assert!(Report::new(file(), mixed).has_errors());
    }

    #[test]
    fn renders_without_span() {
        let file = SourceFile::new("game.qv", "");
        let diagnostic = Diagnostic::error("no `ego` object is declared");
        assert_eq!(
            diagnostic.render(&SourceMap::from(file)),
            "error: no `ego` object is declared\n --> game.qv\n"
        );
    }

    #[test]
    fn underline_expands_tabs_and_stops_at_line_end() {
        let file = SourceFile::new("game.qv", "\tabc\ndef");
        let diagnostic = Diagnostic::error("x").with_span(Span::new(2, 7));
        assert_eq!(
            diagnostic.render(&SourceMap::from(file)),
            "error: x\n --> game.qv:1:3\n  |\n1 |     abc\n  |      ^^\n"
        );
    }

    #[test]
    fn control_characters_are_escaped_and_underlines_stay_aligned() {
        // An ESC sequence in a comment, before the error on the same line.
        let file = SourceFile::new("game.qv", "// \u{1b}[2J\u{9b}x\u{7f} $");
        let offset = file.text().find('$').unwrap();
        let diagnostic = Diagnostic::error("x").with_span(Span::new(offset, offset + 1));
        let rendered = diagnostic.render(&SourceMap::from(file));
        assert!(!rendered.contains(['\u{1b}', '\u{9b}', '\u{7f}']));
        assert!(
            rendered.ends_with(
                "1 | // <U+001B>[2J<U+009B>x<U+007F> $\n  \
                 |                                 ^\n"
            ),
            "{rendered}"
        );
        // The column still counts the original characters.
        assert!(rendered.contains("game.qv:1:12\n"), "{rendered}");
    }

    #[test]
    fn escaped_character_is_underlined_in_full() {
        let file = SourceFile::new("game.qv", "room\rhello");
        let diagnostic = Diagnostic::error("x").with_span(Span::new(4, 5));
        assert!(
            diagnostic
                .render(&SourceMap::from(file))
                .ends_with("1 | room<U+000D>hello\n  |     ^^^^^^^^\n")
        );
    }

    #[test]
    fn underline_uses_display_width() {
        // Wide characters take two cells, a combining mark none.
        let file = SourceFile::new("game.qv", "// 漢字 e\u{301} $");
        let offset = file.text().find('$').unwrap();
        let rendered = Diagnostic::error("x")
            .with_span(Span::new(offset, offset + 1))
            .render(&SourceMap::from(file));
        assert!(rendered.contains("game.qv:1:10\n"), "{rendered}");
        assert!(
            rendered.ends_with(&format!("  | {}^\n", " ".repeat(10))),
            "{rendered}"
        );

        let file = SourceFile::new("game.qv", "x 漢字 y");
        let rendered = Diagnostic::error("x")
            .with_span(Span::new(2, 8))
            .render(&SourceMap::from(file));
        assert!(rendered.ends_with("  |   ^^^^\n"), "{rendered}");
    }

    #[test]
    fn bidirectional_controls_are_escaped() {
        assert_eq!(escape("a\u{202E}b\u{2066}c"), "a<U+202E>b<U+2066>c");
        assert_eq!(escape("héllo"), "héllo");
    }

    #[test]
    fn file_name_and_messages_are_escaped() {
        let file = SourceFile::new("evil\u{1b}]0;x\u{7}.qv", "room");
        let diagnostic = Diagnostic::error("bad \u{1b}").with_note("n\u{1b}");
        assert_eq!(
            diagnostic.render(&SourceMap::from(file)),
            "error: bad <U+001B>\n --> evil<U+001B>]0;x<U+0007>.qv\n  = note: n<U+001B>\n"
        );
    }
}
