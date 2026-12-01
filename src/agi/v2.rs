//! Serializes AGI 2 game files.
//!
//! Every resource is stored in `VOL.0`. The game has no pictures, views or
//! sounds yet, so `PICDIR`, `VIEWDIR` and `SNDDIR` are empty, `WORDS.TOK` has
//! no vocabulary, and `OBJECT` holds one placeholder inventory item.

use super::OutputFile;
use super::logic::xor;

/// The largest offset a directory entry can hold (20 bits).
const MAX_VOLUME_LEN: usize = 1 << 20;

/// Game data that does not fit in one volume file.
#[derive(Debug, PartialEq, Eq)]
pub struct TooLarge;

/// Writes the files of an AGI 2 game with the given logic resources.
pub fn files(logics: &[Vec<u8>]) -> Result<Vec<OutputFile>, TooLarge> {
    let mut volume = Vec::new();
    let mut logdir = Vec::new();
    for resource in logics {
        let offset = volume.len();
        let len = u16::try_from(resource.len()).expect("logic size checked");
        volume.extend([0x12, 0x34, 0]);
        volume.extend(len.to_le_bytes());
        volume.extend_from_slice(resource);
        if volume.len() > MAX_VOLUME_LEN {
            return Err(TooLarge);
        }
        logdir.extend(dir_entry(0, offset));
    }

    Ok(vec![
        OutputFile::new("LOGDIR", logdir),
        OutputFile::new("PICDIR", Vec::new()),
        OutputFile::new("VIEWDIR", Vec::new()),
        OutputFile::new("SNDDIR", Vec::new()),
        OutputFile::new("VOL.0", volume),
        OutputFile::new("WORDS.TOK", words_tok()),
        OutputFile::new("OBJECT", object_file()),
    ])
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

/// WORDS.TOK with no vocabulary: 26 empty letter offsets and a terminator.
fn words_tok() -> Vec<u8> {
    vec![0; 53]
}

/// OBJECT with a single placeholder inventory item, "?", in room 0, and room
/// for 16 animated objects.
fn object_file() -> Vec<u8> {
    const MAX_ANIMATED_OBJECTS: u8 = 16;
    let name = b"?\0";
    let header_len: u16 = 3;
    let mut out = Vec::new();
    out.extend(header_len.to_le_bytes());
    out.push(MAX_ANIMATED_OBJECTS);
    out.extend(header_len.to_le_bytes()); // name offset
    out.push(0); // starting room
    out.extend_from_slice(name);
    xor(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file<'a>(files: &'a [OutputFile], name: &str) -> &'a [u8] {
        &files.iter().find(|f| f.name == name).unwrap().data
    }

    #[test]
    fn layout() {
        let files = files(&[vec![1, 2], vec![3]]).unwrap();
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
    fn directory_entries() {
        assert_eq!(dir_entry(0, 0x12345), [0x01, 0x23, 0x45]);
        assert_eq!(dir_entry(2, 0xF_FFFF), [0x2F, 0xFF, 0xFF]);
    }

    #[test]
    fn object_file_matches_the_experiment() {
        let mut data = object_file();
        xor(&mut data);
        assert_eq!(data, [3, 0, 16, 3, 0, 0, b'?', 0]);
    }

    #[test]
    fn volume_limit() {
        let logics = vec![vec![0; 0xFFF0]; 17];
        assert_eq!(files(&logics), Err(TooLarge));
    }
}
