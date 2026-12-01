//! Serializes AGI 2 game files.
//!
//! Every resource is stored in `VOL.0`: the logics, then the pictures, then
//! the views. The game has no sounds yet, so `SNDDIR` is empty,
//! `WORDS.TOK` has no vocabulary, and `OBJECT` holds one placeholder
//! inventory item.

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
        OutputFile::new("WORDS.TOK", words_tok()),
        OutputFile::new("OBJECT", object_file()),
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
    fn object_file_matches_the_experiment() {
        let mut data = object_file();
        xor(&mut data);
        assert_eq!(data, [3, 0, 16, 3, 0, 0, b'?', 0]);
    }

    #[test]
    fn volume_limit() {
        assert_eq!(files(&logics(vec![vec![0; 0xFFF0]; 17])), Err(TooLarge));
        let resources = Resources {
            logics: vec![vec![0; 0xFFF0]; 16],
            pictures: vec![vec![0; 0xFFF0]],
            views: Vec::new(),
        };
        assert_eq!(files(&resources), Err(TooLarge));
        let resources = Resources {
            logics: vec![vec![0; 0xFFF0]; 15],
            pictures: vec![vec![0; 0xFFF0]],
            views: vec![vec![0; 0xFFF0]],
        };
        assert_eq!(files(&resources), Err(TooLarge));
    }
}
