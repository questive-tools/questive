//! Serializes AGI 2 game files.
//!
//! Every resource is stored in `VOL.0`: the logics, then the pictures, then
//! the views. The game has no sounds yet, so `SNDDIR` is empty.
//! `WORDS.TOK` holds the vocabulary, which is empty in a game with nothing
//! to command. `OBJECT` holds a placeholder inventory item, then one item
//! for each managed object.

use super::OutputFile;
use super::logic::xor;
use super::lower::Resources;

/// The largest offset a directory entry can hold (20 bits).
const MAX_VOLUME_LEN: usize = 1 << 20;

/// Game data that does not fit in one volume file.
#[derive(Debug, PartialEq, Eq)]
pub struct TooLarge;

/// Writes the files of an AGI 2 game with the given resources, whose sizes
/// have already been checked.
pub fn files(resources: &Resources) -> Result<Vec<OutputFile>, TooLarge> {
    let mut volume = Vec::new();
    let logdir = store(&mut volume, &resources.logics)?;
    let picdir = store(&mut volume, &resources.pictures)?;
    let viewdir = store(&mut volume, &resources.views)?;

    Ok(vec![
        OutputFile::new("LOGDIR", logdir),
        OutputFile::new("PICDIR", picdir),
        OutputFile::new("VIEWDIR", viewdir),
        OutputFile::new("SNDDIR", Vec::new()),
        OutputFile::new("VOL.0", volume),
        OutputFile::new("WORDS.TOK", words_tok(&resources.words)),
        OutputFile::new("OBJECT", object_file(&resources.items)),
    ])
}

/// Appends resources to volume 0, each behind a 5-byte header (`12 34`, the
/// volume, and the length, little-endian), and returns their directory.
fn store(volume: &mut Vec<u8>, resources: &[Vec<u8>]) -> Result<Vec<u8>, TooLarge> {
    let mut dir = Vec::new();
    for resource in resources {
        let offset = volume.len();
        let len = u16::try_from(resource.len()).expect("resource size checked");
        volume.extend([0x12, 0x34, 0]);
        volume.extend(len.to_le_bytes());
        volume.extend_from_slice(resource);
        if volume.len() > MAX_VOLUME_LEN {
            return Err(TooLarge);
        }
        dir.extend(dir_entry(0, offset));
    }
    Ok(dir)
}

/// A 3-byte directory entry: 4-bit volume, 20-bit offset, big-endian.
fn dir_entry(volume: u8, offset: usize) -> [u8; 3] {
    assert!(volume < 16 && offset < MAX_VOLUME_LEN);
    [
        (volume << 4) | (offset >> 16) as u8,
        (offset >> 8) as u8,
        offset as u8,
    ]
}

/// WORDS.TOK for `words`, each a word and its group, sorted by word: an
/// index of 26 big-endian offsets, one for each letter, 0 for a letter
/// with no words, then each word's entry, and a terminating 0. With no
/// words, it is the 53 bytes of an empty vocabulary.
pub fn words_tok(words: &[(String, u16)]) -> Vec<u8> {
    let mut index = [0u16; 26];
    let mut body = Vec::new();
    for (entry, (word, _)) in word_entries(words).zip(words) {
        let letter = usize::from(word.as_bytes()[0] - b'a');
        if index[letter] == 0 {
            index[letter] =
                u16::try_from(INDEX_SIZE + body.len()).expect("the vocabulary's size is checked");
        }
        body.extend(entry);
    }
    let mut file: Vec<u8> = index
        .iter()
        .flat_map(|offset| offset.to_be_bytes())
        .collect();
    file.extend(body);
    file.push(0);
    file
}

/// The size of WORDS.TOK's letter index.
const INDEX_SIZE: usize = 2 * 26;

/// The size of WORDS.TOK for `words`, sorted by word.
pub fn words_tok_size(words: &[(String, u16)]) -> usize {
    INDEX_SIZE + word_entries(words).map(|entry| entry.len()).sum::<usize>() + 1
}

/// The entry of each of `words`, sorted by word: the number of characters
/// it shares with the word before, which is 0 for the first word of each
/// letter; the rest of its characters, each XORed with 0x7F, with bit 7 set
/// on the last; and its group, big-endian.
pub fn word_entries(words: &[(String, u16)]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let mut previous: &[u8] = &[];
    words.iter().map(move |(word, group)| {
        let word = word.as_bytes();
        let shared = if previous.first() == word.first() {
            previous
                .iter()
                .zip(word)
                .take_while(|(a, b)| a == b)
                .count()
        } else {
            0
        };
        previous = word;
        let rest = &word[shared..];
        let mut entry = vec![u8::try_from(shared).expect("words are at most 33 characters")];
        entry.extend(rest.iter().map(|c| c ^ 0x7F));
        *entry
            .last_mut()
            .expect("a word is longer than the one before it") |= 0x80;
        entry.extend(group.to_be_bytes());
        entry
    })
}

/// OBJECT with room for 16 animated objects, and its inventory items: a
/// placeholder item 0, "?", in room 0, then `items`, each a name and a
/// starting room. Name offsets count from the start of the item table, and
/// the names follow it.
fn object_file(items: &[(Vec<u8>, u8)]) -> Vec<u8> {
    const MAX_ANIMATED_OBJECTS: u8 = 16;
    let placeholder = (b"?".to_vec(), 0);
    let items: Vec<&(Vec<u8>, u8)> = std::iter::once(&placeholder).chain(items).collect();
    let table_len = 3 * items.len();
    let mut out = Vec::new();
    out.extend(
        u16::try_from(table_len)
            .expect("item count checked")
            .to_le_bytes(),
    );
    out.push(MAX_ANIMATED_OBJECTS);
    let mut names = Vec::new();
    for (name, room) in &items {
        let offset = u16::try_from(table_len + names.len()).expect("OBJECT size checked");
        out.extend(offset.to_le_bytes());
        out.push(*room);
        names.extend_from_slice(name);
        names.push(0);
    }
    out.extend(names);
    xor(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file<'a>(files: &'a [OutputFile], name: &str) -> &'a [u8] {
        &files.iter().find(|f| f.name == name).unwrap().data
    }

    fn logics(logics: Vec<Vec<u8>>) -> Resources {
        Resources {
            logics,
            ..Resources::default()
        }
    }

    #[test]
    fn layout() {
        let files = files(&logics(vec![vec![1, 2], vec![3]])).unwrap();
        let names: Vec<_> = files.iter().map(|f| f.name).collect();
        assert_eq!(
            names,
            [
                "LOGDIR",
                "PICDIR",
                "VIEWDIR",
                "SNDDIR",
                "VOL.0",
                "WORDS.TOK",
                "OBJECT"
            ]
        );
        assert_eq!(file(&files, "LOGDIR"), [0, 0, 0, 0, 0, 7]);
        assert_eq!(
            file(&files, "VOL.0"),
            [0x12, 0x34, 0, 2, 0, 1, 2, 0x12, 0x34, 0, 1, 0, 3]
        );
        assert!(file(&files, "PICDIR").is_empty());
        assert_eq!(file(&files, "WORDS.TOK").len(), 53);
    }

    #[test]
    fn pictures_and_views_follow_the_logics() {
        let files = files(&Resources {
            logics: vec![vec![1]],
            pictures: vec![vec![0xF0, 1, 0xFF], vec![0xFF]],
            views: vec![vec![7, 8]],
            ..Resources::default()
        })
        .unwrap();
        assert_eq!(file(&files, "LOGDIR"), [0, 0, 0]);
        assert_eq!(file(&files, "PICDIR"), [0, 0, 6, 0, 0, 14]);
        assert_eq!(file(&files, "VIEWDIR"), [0, 0, 20]);
        assert_eq!(
            file(&files, "VOL.0"),
            [
                0x12, 0x34, 0, 1, 0, 1, // logic 0
                0x12, 0x34, 0, 3, 0, 0xF0, 1, 0xFF, // picture 0
                0x12, 0x34, 0, 1, 0, 0xFF, // picture 1
                0x12, 0x34, 0, 2, 0, 7, 8, // view 0
            ]
        );
    }

    #[test]
    fn directory_entries() {
        assert_eq!(dir_entry(0, 0x12345), [0x01, 0x23, 0x45]);
        assert_eq!(dir_entry(2, 0xF_FFFF), [0x2F, 0xFF, 0xFF]);
    }

    #[test]
    fn words_tok_matches_the_experiment() {
        // The probe's encoding (docs/research/agi-inventory-input/probe.py),
        // which both interpreters read, of this vocabulary.
        let mut words: Vec<(String, u16)> = [
            ("the", 0),
            ("an", 0),
            ("a", 0),
            ("take", 2),
            ("get", 2),
            ("drop", 3),
            ("inventory", 4),
            ("i", 4),
            ("shell", 5),
            ("seashell", 5),
            ("candle", 6),
            ("sea2", 7),
        ]
        .into_iter()
        .map(|(word, group)| (word.to_string(), group))
        .collect();
        words.sort();
        let expected = "00340000003c004500000000004c0000005200000000000000000000000000000000\
            000000610077000000000000000000000000009e000001910000001c1e111b139a0006001b0d108f\
            000300181a8b0002009600040111091a110b100d860004000c1a1ecd0007030c171a139300050117\
            1a13930005000b1e149a000201179a000000";
        let hex: String = words_tok(&words)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(hex, expected);
        assert_eq!(words_tok_size(&words), 132);
        assert_eq!(words_tok(&[]), [0; 53]);
    }

    #[test]
    fn object_file_matches_the_experiment() {
        let mut data = object_file(&[]);
        xor(&mut data);
        assert_eq!(data, [3, 0, 16, 3, 0, 0, b'?', 0]);
    }

    #[test]
    fn object_file_items() {
        let mut data = object_file(&[
            (b"a shell".to_vec(), 2),
            (Vec::new(), 0),
            (b"candle".to_vec(), 255),
        ]);
        xor(&mut data);
        let mut expected = vec![12, 0, 16];
        expected.extend([12, 0, 0, 14, 0, 2, 22, 0, 0, 23, 0, 255]);
        expected.extend(b"?\0a shell\0\0candle\0");
        assert_eq!(data, expected);
    }

    #[test]
    fn volume_limit() {
        assert_eq!(files(&logics(vec![vec![0; 0xFFF0]; 17])), Err(TooLarge));
        let resources = Resources {
            logics: vec![vec![0; 0xFFF0]; 16],
            pictures: vec![vec![0; 0xFFF0]],
            ..Resources::default()
        };
        assert_eq!(files(&resources), Err(TooLarge));
        let resources = Resources {
            logics: vec![vec![0; 0xFFF0]; 15],
            pictures: vec![vec![0; 0xFFF0]],
            views: vec![vec![0; 0xFFF0]],
            ..Resources::default()
        };
        assert_eq!(files(&resources), Err(TooLarge));
    }
}
