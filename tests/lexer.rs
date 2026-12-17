//! Checks that lexing with comments accounts for every byte of the
//! repository's Questive source, which a formatter relies on to keep it.

use std::fs;
use std::path::{Path, PathBuf};

use questive::SourceFile;
use questive::lexer::{lex, lex_with_comments};

/// Every `.qv` file under `dir`, in a fixed order.
fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "qv") {
            found.push(path);
        }
    }
}

#[test]
fn tokens_comments_and_whitespace_cover_every_source() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    let mut found = Vec::new();
    sources(&docs, &mut found);
    assert!(found.len() > 20, "found only {} sources", found.len());
    let mut commented = 0;
    for path in found {
        let text = fs::read_to_string(&path).unwrap();
        let file = SourceFile::new(path.display().to_string(), text);
        let lexed = lex_with_comments(&file).unwrap();
        assert_eq!(lexed.tokens, lex(&file).unwrap(), "{}", path.display());
        if !lexed.comments.is_empty() {
            commented += 1;
        }

        // Tokens and comments, in order of position, never overlap, and
        // everything between them is whitespace.
        let mut ranges: Vec<_> = lexed
            .tokens
            .iter()
            .map(|token| token.span)
            .chain(lexed.comments.iter().copied())
            .map(|range| (range.start, range.end))
            .collect();
        ranges.sort();
        let text = file.text();
        let mut at = 0;
        for (start, end) in ranges {
            assert!(start >= at, "{}: overlap at byte {start}", path.display());
            let gap = &text[at..start];
            assert!(
                gap.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')),
                "{}: {gap:?} at byte {at} is neither a token nor a comment",
                path.display()
            );
            at = end;
        }
        assert_eq!(at, text.len(), "{}", path.display());

        for &range in &lexed.comments {
            let comment = file.slice(range);
            assert!(comment.starts_with("//"), "{}", path.display());
            assert!(!comment.contains(['\r', '\n']), "{}", path.display());
        }
    }
    assert!(commented > 10, "only {commented} sources have comments");
}
