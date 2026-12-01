//! Source files, spans and positions.

use crate::diagnostic::{Diagnostic, Report};

/// A byte range in a source file's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(start <= end);
        Span { start, end }
    }

    /// The span from the start of `self` to the end of `other`.
    pub fn to(self, other: Span) -> Span {
        Span::new(self.start, other.end)
    }
}

/// A decoded source file.
#[derive(Debug)]
pub struct SourceFile {
    name: String,
    text: String,
    line_starts: Vec<usize>,
}

impl SourceFile {
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        let text = text.into();
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        SourceFile {
            name: name.into(),
            text,
            line_starts,
        }
    }

    /// Decodes UTF-8 source text, ignoring an initial byte-order mark.
    ///
    /// Invalid UTF-8 is reported at the first invalid sequence, located using
    /// the valid prefix of the file.
    pub fn decode(name: impl Into<String>, bytes: &[u8]) -> Result<Self, Report> {
        let name = name.into();
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        match std::str::from_utf8(bytes) {
            Ok(text) => Ok(SourceFile::new(name, text)),
            Err(error) => {
                let valid = error.valid_up_to();
                let prefix = std::str::from_utf8(&bytes[..valid]).expect("valid UTF-8 prefix");
                let file = SourceFile::new(name, prefix);
                let diagnostic = Diagnostic::error("source is not valid UTF-8")
                    .with_span(Span::new(valid, valid))
                    .with_label("invalid byte sequence starts here");
                Err(Report::new(file, vec![diagnostic]))
            }
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn slice(&self, span: Span) -> &str {
        &self.text[span.start..span.end]
    }

    /// The 1-based line and column of a byte offset. Columns count Unicode
    /// scalar values, not bytes.
    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        let line = self.line_starts.partition_point(|&start| start <= offset) - 1;
        let column = self.text[self.line_starts[line]..offset].chars().count() + 1;
        (line + 1, column)
    }

    /// The text of a 1-based line, without its line ending.
    pub fn line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line - 1];
        let end = self
            .line_starts
            .get(line)
            .map_or(self.text.len(), |&next| next - 1);
        let text = &self.text[start..end];
        text.strip_suffix('\r').unwrap_or(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_and_column() {
        let file = SourceFile::new("t.qv", "ab\ncd\r\nef");
        assert_eq!(file.line_col(0), (1, 1));
        assert_eq!(file.line_col(1), (1, 2));
        assert_eq!(file.line_col(3), (2, 1));
        assert_eq!(file.line_col(7), (3, 1));
        assert_eq!(file.line_col(9), (3, 3));
        assert_eq!(file.line_text(1), "ab");
        assert_eq!(file.line_text(2), "cd");
        assert_eq!(file.line_text(3), "ef");
    }

    #[test]
    fn columns_count_unicode_scalar_values() {
        let file = SourceFile::new("t.qv", "// héllo\nx");
        let offset = file.text().find('l').unwrap();
        assert_eq!(file.line_col(offset), (1, 6));
    }

    #[test]
    fn byte_order_mark_is_ignored() {
        let file = SourceFile::decode("t.qv", b"\xEF\xBB\xBFroom").unwrap();
        assert_eq!(file.text(), "room");
    }

    #[test]
    fn invalid_utf8_is_located_using_the_valid_prefix() {
        let report = SourceFile::decode("t.qv", b"room\n  \xFFx").unwrap_err();
        let span = report.diagnostics[0].span.unwrap();
        assert_eq!(report.file.line_col(span.start), (2, 3));
        assert_eq!(report.file.line_text(2), "  ");
    }
}
