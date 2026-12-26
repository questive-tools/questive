//! Source files, spans and positions.
//!
//! Positions come in two kinds, which are never interchanged:
//!
//! - A [`Local`] range is a range of bytes in one [`SourceFile`]'s text. The
//!   lexer works in local ranges, and a source file is sliced only with them.
//! - A [`Span`] is a range of offsets in one address space shared by every
//!   source file of a program. The syntax tree, the checked game and every
//!   [`Diagnostic`] use spans, and a [`SourceMap`] translates them back to a
//!   file and a local range.
//!
//! Each file is placed in that address space in one or more pieces, in
//! effective declaration order: a file whose imports splice other files'
//! declarations in between its own is split at each import. So the offsets
//! of the program's declarations increase in the order they take effect,
//! whichever file they are in, and comparing two spans' offsets compares
//! where they are declared. A span lies within one piece: it is translated
//! from a local range in one piece, and a span built from two others, with
//! [`Span::to`], must join spans of the same piece.

use crate::diagnostic::{Diagnostic, Report};

/// A range of offsets in a program's address space (see the
/// [module documentation](self)), within one placed piece of a source file.
#[derive(Clone, Copy, Debug, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    /// If a property's value stands here, in place of `self.NAME`, which one
    /// it is: an index into [`Game::given`](crate::game::Game::given). For
    /// what is worked out from several, it goes on into
    /// [`Folded::combined`](crate::fold::Folded::combined). Two spans of the
    /// same place are equal whatever stands there.
    pub given: Option<u32>,
}

impl PartialEq for Span {
    fn eq(&self, other: &Self) -> bool {
        (self.start, self.end) == (other.start, other.end)
    }
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(start <= end);
        Span {
            start,
            end,
            given: None,
        }
    }

    /// The span from the start of `self` to the end of `other`, which must
    /// be in the same piece of the same file.
    pub fn to(self, other: Span) -> Span {
        Span::new(self.start, other.end)
    }

    /// The same place, with the value `given` standing there.
    pub fn with_given(self, given: Option<u32>) -> Span {
        Span { given, ..self }
    }
}

/// A range of bytes in one source file's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub start: usize,
    pub end: usize,
}

impl Local {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(start <= end);
        Local { start, end }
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
    /// Invalid UTF-8 is an error at the first invalid sequence, which keeps
    /// the valid prefix of the file, so that the error can be located in it.
    pub fn decode(name: impl Into<String>, bytes: &[u8]) -> Result<Self, DecodeError> {
        let name = name.into();
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        match std::str::from_utf8(bytes) {
            Ok(text) => Ok(SourceFile::new(name, text)),
            Err(error) => {
                let valid = error.valid_up_to();
                let prefix = std::str::from_utf8(&bytes[..valid]).expect("valid UTF-8 prefix");
                Err(DecodeError {
                    prefix: SourceFile::new(name, prefix),
                })
            }
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn slice(&self, range: Local) -> &str {
        &self.text[range.start..range.end]
    }

    /// The 1-based line and column of a byte offset in this file's text.
    /// Columns count Unicode scalar values, not bytes.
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

/// A source file that is not valid UTF-8.
#[derive(Debug)]
pub struct DecodeError {
    /// The file's text up to its first invalid byte sequence.
    pub prefix: SourceFile,
}

impl DecodeError {
    /// Adds the valid prefix to `files` as a file of its own, placed whole
    /// after every piece placed so far, and returns it with the error, at
    /// the prefix's end.
    pub fn place(self, files: &mut SourceMap) -> (FileId, Diagnostic) {
        let end = self.prefix.text.len();
        let id = files.add(self.prefix);
        files.place(id, Local::new(0, end));
        let diagnostic = Diagnostic::error("source is not valid UTF-8")
            .with_span(files.span(id, Local::new(end, end)))
            .with_label("invalid byte sequence starts here");
        (id, diagnostic)
    }

    /// A report of the error, for a main source file.
    pub fn into_report(self) -> Report {
        let mut files = SourceMap::new();
        let (_, diagnostic) = self.place(&mut files);
        Report::new(files, vec![diagnostic])
    }
}

/// Identifies a file in a [`SourceMap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileId(usize);

impl FileId {
    /// The file's position in the order files were added to the map,
    /// from 0.
    pub fn index(self) -> usize {
        self.0
    }
}

/// The source files of a program, placed in the address space of its
/// spans.
#[derive(Debug, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
    /// The placed pieces of files, in order of their offsets.
    pieces: Vec<Piece>,
}

/// A range of a file's text, placed at `base` in the address space.
#[derive(Debug)]
struct Piece {
    file: FileId,
    range: Local,
    base: usize,
}

impl Piece {
    /// The offset just past the piece's last byte: a span may end there.
    fn end(&self) -> usize {
        self.base + (self.range.end - self.range.start)
    }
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

    /// Places `range` of `file`'s text after every piece placed so far, and
    /// returns the offset it starts at. Pieces are one offset apart, so a
    /// span ending at the end of a piece, or empty there, is in that piece
    /// and not the next.
    ///
    /// # Panics
    ///
    /// If `range` is not in the file's text, or overlaps a piece of the
    /// same file placed before.
    pub fn place(&mut self, file: FileId, range: Local) -> usize {
        assert!(
            range.end <= self.files[file.0].text.len(),
            "a piece must be in its file's text"
        );
        assert!(
            self.pieces
                .iter()
                .filter(|piece| piece.file == file)
                .all(|piece| piece.range.end <= range.start || range.end <= piece.range.start)
                || range.start == range.end,
            "pieces of a file must not overlap"
        );
        let base = self.pieces.last().map_or(0, |last| last.end() + 1);
        self.pieces.push(Piece { file, range, base });
        base
    }

    /// The main source file: the first one added.
    pub fn main(&self) -> &SourceFile {
        &self.files[0]
    }

    pub fn main_id(&self) -> FileId {
        FileId(0)
    }

    pub fn file(&self, id: FileId) -> &SourceFile {
        &self.files[id.0]
    }

    /// Every file, in the order they were added.
    pub fn files(&self) -> impl Iterator<Item = &SourceFile> {
        self.files.iter()
    }

    /// The span of a local range of `file`, which must be within one placed
    /// piece of it.
    ///
    /// # Panics
    ///
    /// If no placed piece of `file` contains `range`: the caller has not
    /// placed the text it is translating, which is a compiler bug.
    pub fn span(&self, file: FileId, range: Local) -> Span {
        let piece = self
            .pieces
            .iter()
            .find(|piece| {
                piece.file == file
                    && piece.range.start <= range.start
                    && range.end <= piece.range.end
            })
            .unwrap_or_else(|| panic!("{range:?} of {file:?} is not in a placed piece"));
        let base = piece.base - piece.range.start;
        Span::new(base + range.start, base + range.end)
    }

    /// The file a span is in, and its local range in that file, or `None`
    /// if the span is not within one placed piece, which is a compiler bug.
    pub fn resolve(&self, span: Span) -> Option<(&SourceFile, Local)> {
        let piece = self.piece(span)?;
        let start = piece.range.start + (span.start - piece.base);
        let end = piece.range.start + (span.end - piece.base);
        Some((&self.files[piece.file.0], Local::new(start, end)))
    }

    /// The file a span is in, or `None` if the span is not within one
    /// placed piece.
    pub fn file_of(&self, span: Span) -> Option<FileId> {
        Some(self.piece(span)?.file)
    }

    /// The placed piece a span is within.
    fn piece(&self, span: Span) -> Option<&Piece> {
        let index = self
            .pieces
            .partition_point(|piece| piece.base <= span.start);
        let piece = &self.pieces[index.checked_sub(1)?];
        (span.end <= piece.end()).then_some(piece)
    }

    /// The text of a span.
    ///
    /// # Panics
    ///
    /// If the span is not within one placed piece.
    pub fn slice(&self, span: Span) -> &str {
        let (file, range) = self
            .resolve(span)
            .unwrap_or_else(|| panic!("{span:?} is not in a placed piece"));
        file.slice(range)
    }
}

impl From<SourceFile> for SourceMap {
    /// A map of one file, placed whole at offset 0, so that its spans have
    /// the same offsets as its local ranges.
    fn from(file: SourceFile) -> Self {
        let mut map = SourceMap::new();
        let len = file.text.len();
        let id = map.add(file);
        map.place(id, Local::new(0, len));
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file name and local range of a span.
    fn resolved(map: &SourceMap, span: Span) -> Option<(&str, usize, usize)> {
        map.resolve(span)
            .map(|(file, range)| (file.name(), range.start, range.end))
    }

    #[test]
    fn a_single_file_keeps_its_offsets() {
        let map = SourceMap::from(SourceFile::new("t.qv", "abc"));
        assert_eq!(map.main().name(), "t.qv");
        for start in 0..=3 {
            let span = map.span(map.main_id(), Local::new(start, 3));
            assert_eq!(span, Span::new(start, 3));
            assert_eq!(resolved(&map, span), Some(("t.qv", start, 3)));
        }
        assert_eq!(map.slice(Span::new(1, 3)), "bc");
    }

    /// `main.qv` imports `a.qv` and then `c.qv`; `a.qv` imports `b.qv`,
    /// which is empty. Each `;` ends an import.
    fn nested() -> (SourceMap, [FileId; 4]) {
        let mut map = SourceMap::new();
        let main = map.add(SourceFile::new("main.qv", "m;\nn;\npq"));
        let a = map.add(SourceFile::new("a.qv", "é;\nü"));
        let b = map.add(SourceFile::new("b.qv", ""));
        let c = map.add(SourceFile::new("c.qv", "cc"));
        assert_eq!(map.place(main, Local::new(0, 2)), 0);
        assert_eq!(map.place(a, Local::new(0, 3)), 3);
        assert_eq!(map.place(b, Local::new(0, 0)), 7);
        assert_eq!(map.place(a, Local::new(3, 6)), 8);
        assert_eq!(map.place(main, Local::new(2, 5)), 12);
        assert_eq!(map.place(c, Local::new(0, 2)), 16);
        assert_eq!(map.place(main, Local::new(5, 8)), 19);
        (map, [main, a, b, c])
    }

    #[test]
    fn pieces_are_placed_in_order() {
        let (map, [main, a, b, c]) = nested();
        assert_eq!(
            map.files().map(SourceFile::name).collect::<Vec<_>>(),
            ["main.qv", "a.qv", "b.qv", "c.qv"]
        );
        // Translating a local range gives a span whose offsets differ from
        // the range's, and slicing the span gives the range's text.
        let span = map.span(main, Local::new(6, 8));
        assert_eq!(span, Span::new(20, 22));
        assert_eq!(map.slice(span), "pq");
        assert_eq!(resolved(&map, span), Some(("main.qv", 6, 8)));
        let span = map.span(a, Local::new(4, 6));
        assert_eq!(span, Span::new(9, 11));
        assert_eq!(map.slice(span), "ü");
        assert_eq!(map.slice(map.span(c, Local::new(0, 2))), "cc");
        // The empty file has an empty span of its own.
        let span = map.span(b, Local::new(0, 0));
        assert_eq!(span, Span::new(7, 7));
        assert_eq!(resolved(&map, span), Some(("b.qv", 0, 0)));
    }

    #[test]
    fn empty_spans_at_piece_ends_stay_in_their_piece() {
        let (map, [main, a, _, _]) = nested();
        // The end of `main.qv`'s first piece, at its import, and the start
        // of the piece after the import, are different offsets.
        assert_eq!(map.span(main, Local::new(2, 2)), Span::new(2, 2));
        assert_eq!(resolved(&map, Span::new(2, 2)), Some(("main.qv", 2, 2)));
        assert_eq!(resolved(&map, Span::new(3, 3)), Some(("a.qv", 0, 0)));
        assert_eq!(map.span(a, Local::new(3, 3)), Span::new(6, 6));
        assert_eq!(resolved(&map, Span::new(6, 6)), Some(("a.qv", 3, 3)));
        assert_eq!(resolved(&map, Span::new(8, 8)), Some(("a.qv", 3, 3)));
        // The end of the last file is the end of its last piece.
        assert_eq!(map.span(main, Local::new(8, 8)), Span::new(22, 22));
        assert_eq!(resolved(&map, Span::new(22, 22)), Some(("main.qv", 8, 8)));
    }

    #[test]
    fn spans_outside_one_piece_are_not_resolved() {
        let (map, _) = nested();
        // Across the end of a piece, and past the last.
        assert_eq!(resolved(&map, Span::new(1, 4)), None);
        assert_eq!(resolved(&map, Span::new(21, 23)), None);
        assert_eq!(resolved(&map, Span::new(23, 23)), None);
        assert_eq!(resolved(&map, Span::new(100, 101)), None);
    }

    #[test]
    #[should_panic(expected = "is not in a placed piece")]
    fn unplaced_ranges_cannot_be_translated() {
        let (map, [main, ..]) = nested();
        // `main.qv`'s first piece ends at 2, and its second starts there.
        map.span(main, Local::new(1, 3));
    }

    #[test]
    #[should_panic(expected = "is not in a placed piece")]
    fn invalid_spans_cannot_be_sliced() {
        let (map, _) = nested();
        map.slice(Span::new(1, 4));
    }

    #[test]
    #[should_panic(expected = "must not overlap")]
    fn pieces_of_a_file_cannot_overlap() {
        let mut map = SourceMap::new();
        let main = map.add(SourceFile::new("main.qv", "abcd"));
        map.place(main, Local::new(0, 3));
        map.place(main, Local::new(2, 4));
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
        let report = SourceFile::decode("t.qv", b"room\n  \xFFx")
            .unwrap_err()
            .into_report();
        let span = report.diagnostics[0].span.unwrap();
        let (file, range) = report.files.resolve(span).unwrap();
        assert_eq!(file.line_col(range.start), (2, 3));
        assert_eq!(report.files.main().line_text(2), "  ");
    }
}
