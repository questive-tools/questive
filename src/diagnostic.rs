//! Source-located compiler diagnostics.

use std::fmt::Write;

use crate::source::{SourceFile, Span};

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

    /// Renders the diagnostic for a terminal, quoting the source.
    pub fn render(&self, file: &SourceFile) -> String {
        let mut out = String::new();
        writeln!(out, "{}: {}", self.severity.label(), self.message).unwrap();
        match self.span {
            Some(span) => snippet(&mut out, file, span, self.label.as_deref()),
            None => writeln!(out, " --> {}", file.name()).unwrap(),
        }
        for note in &self.notes {
            match note.span {
                Some(span) => {
                    writeln!(out, "note: {}", note.message).unwrap();
                    snippet(&mut out, file, span, None);
                }
                None => writeln!(out, "  = note: {}", note.message).unwrap(),
            }
        }
        out
    }
}

/// Writes the location, source line and underline for a span.
fn snippet(out: &mut String, file: &SourceFile, span: Span, label: Option<&str>) {
    let (line, column) = file.line_col(span.start);
    let text = file.line_text(line);
    let pad = " ".repeat(line.to_string().len());
    writeln!(out, "{pad}--> {}:{line}:{column}", file.name()).unwrap();
    writeln!(out, "{pad} |").unwrap();
    writeln!(out, "{line} | {text}").unwrap();

    // Keep tabs in the indentation so the underline lines up with the source.
    let indent: String = text
        .chars()
        .take(column - 1)
        .map(|c| if c == '\t' { '\t' } else { ' ' })
        .collect();
    let (end_line, end_column) = file.line_col(span.end);
    let width = if end_line == line {
        end_column - column
    } else {
        text.chars().count() + 1 - column
    };
    let underline = "^".repeat(width.max(1));
    match label {
        Some(label) => writeln!(out, "{pad} | {indent}{underline} {label}").unwrap(),
        None => writeln!(out, "{pad} | {indent}{underline}").unwrap(),
    }
}

/// Diagnostics for one source file.
#[derive(Debug)]
pub struct Report {
    pub file: SourceFile,
    pub diagnostics: Vec<Diagnostic>,
}

impl Report {
    pub fn new(file: SourceFile, diagnostics: Vec<Diagnostic>) -> Self {
        Report { file, diagnostics }
    }

    /// Whether any diagnostic is an error, so compilation fails.
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    /// Renders every diagnostic, separated by blank lines.
    pub fn render(&self) -> String {
        self.diagnostics
            .iter()
            .map(|diagnostic| diagnostic.render(&self.file))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_span_label_and_notes() {
        let file = SourceFile::new("game.qv", "room a {}\nroom a {}\n");
        let diagnostic = Diagnostic::error("`a` is declared more than once")
            .with_span(Span::new(15, 16))
            .with_label("redeclared")
            .with_note_at(Span::new(5, 6), "first declared here")
            .with_note("reopening declarations is not supported yet");
        assert_eq!(
            diagnostic.render(&file),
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
    fn renders_warning() {
        let file = SourceFile::new("game.qv", "room a {}\n");
        let diagnostic = Diagnostic::warning("unused room").with_span(Span::new(5, 6));
        assert!(!diagnostic.is_error());
        assert!(
            diagnostic
                .render(&file)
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
            diagnostic.render(&file),
            "error: no `ego` object is declared\n --> game.qv\n"
        );
    }

    #[test]
    fn underline_keeps_tabs_and_stops_at_line_end() {
        let file = SourceFile::new("game.qv", "\tabc\ndef");
        let diagnostic = Diagnostic::error("x").with_span(Span::new(2, 7));
        assert!(diagnostic.render(&file).ends_with("  | \t ^^\n"));
    }
}
