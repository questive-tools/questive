//! Source files, spans and positions.
//!
//! A [`Span`] is a range of offsets in one address space shared by every
//! source file of a program, which a [`SourceMap`] maps back to a file and a
//! position in it. Each file is placed in that space in one or more pieces,
//! in effective declaration order: a file whose imports splice other files'
//! declarations in between its own is split at each import, so the offsets
//! of the program's declarations increase in the order they are declared,
//! whichever file they are in, and comparing two spans' offsets compares
//! where they are declared.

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

/// Identifies a file in a [`SourceMap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileId(usize);

/// The source files of a program, placed in the offset space of its spans.
#[derive(Debug, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
    /// The placed pieces of files, in order of their offsets.
    pieces: Vec<Piece>,
}

/// A range of a file's text, placed at `base` in the offset space.
#[derive(Debug)]
struct Piece {
    file: FileId,
    start: usize,
    end: usize,
    base: usize,
}

impl SourceMap {
    pub fn new() -> Self {
        SourceMap::default()
    }

    /// Adds a file, without placing any of it.
    pub fn add(&mut self, file: SourceFile) -> FileId {
        self.files.push(file);
        FileId(self.files.len() - 1)
    }

    /// Places the text of `file` from `start` to `end` after every piece
    /// placed so far, and returns the offset it starts at. Pieces are one
    /// offset apart, so the end of a span at the end of a piece is still
    /// in that piece.
    pub fn place(&mut self, file: FileId, start: usize, end: usize) -> usize {
        debug_assert!(start <= end && end <= self.files[file.0].text.len());
        let base = self
            .pieces
            .last()
            .map_or(0, |last| last.base + (last.end - last.start) + 1);
        self.pieces.push(Piece {
            file,
            start,
            end,
            base,
        });
        base
    }

    /// The main source file: the first one added.
    pub fn main(&self) -> &SourceFile {
        &self.files[0]
    }

    pub fn file(&self, id: FileId) -> &SourceFile {
        &self.files[id.0]
    }

    /// Every file, in the order they were added.
    pub fn files(&self) -> impl Iterator<Item = &SourceFile> {
        self.files.iter()
    }

    /// The file an offset is in, and its byte offset in that file's text.
    ///
    /// An offset between two pieces, which no span starts at, is taken to
    /// be the end of the piece before it.
    pub fn locate(&self, offset: usize) -> (&SourceFile, usize) {
        let index = self.pieces.partition_point(|piece| piece.base <= offset);
        let Some(piece) = index.checked_sub(1).map(|index| &self.pieces[index]) else {
            return (self.main(), offset);
        };
        let local = (piece.start + (offset - piece.base)).min(piece.end);
        (&self.files[piece.file.0], local)
    }
}

impl From<SourceFile> for SourceMap {
    /// A map of one file, placed whole at offset 0, so that its spans are
    /// its own byte offsets.
    fn from(file: SourceFile) -> Self {
        let mut map = SourceMap::new();
        let len = file.text.len();
        let id = map.add(file);
        map.place(id, 0, len);
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_file_keeps_its_offsets() {
        let map = SourceMap::from(SourceFile::new("t.qv", "abc"));
        assert_eq!(map.main().name(), "t.qv");
        for offset in 0..=3 {
            let (file, local) = map.locate(offset);
            assert_eq!((file.name(), local), ("t.qv", offset));
        }
    }

    #[test]
    fn pieces_are_placed_in_order() {
        let mut map = SourceMap::new();
        let main = map.add(SourceFile::new("main.qv", "aaaa;bbbb"));
        let other = map.add(SourceFile::new("other.qv", "cc"));
        // `main.qv` up to its import, then `other.qv`, then the rest of
        // `main.qv`.
        assert_eq!(map.place(main, 0, 5), 0);
        assert_eq!(map.place(other, 0, 2), 6);
        assert_eq!(map.place(main, 5, 9), 9);
        let located = |offset| {
            let (file, local) = map.locate(offset);
            (file.name(), local)
        };
        assert_eq!(located(0), ("main.qv", 0));
        assert_eq!(located(5), ("main.qv", 5));
        assert_eq!(located(6), ("other.qv", 0));
        assert_eq!(located(8), ("other.qv", 2));
        assert_eq!(located(9), ("main.qv", 5));
        assert_eq!(located(13), ("main.qv", 9));
        assert_eq!(
            map.files().map(SourceFile::name).collect::<Vec<_>>(),
            ["main.qv", "other.qv"]
        );
    }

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
        assert_eq!(report.files.main().line_col(span.start), (2, 3));
        assert_eq!(report.files.main().line_text(2), "  ");
    }
}
