//! Encoding of views from cels given as pixels.
//!
//! A view built from image frames is encoded here, then validated and
//! packaged like a view read from a file (see "Views from PNG frames" in
//! `docs/agi-backend.md`). The encoding is the simplest the format allows:
//! the header bytes `01 01`, one entry per loop in the loop table, no
//! description, and no mirrored or shared cels. Each loop's cel table is
//! followed by its cels, in order.
//!
//! Cels are added one at a time, in loop and cel order, so that a caller
//! reading frames from files need hold only one decoded frame at a time.
//! The view's length and every offset are checked as the view is built, and
//! the view is rejected as soon as it would exceed [`MAX_RESOURCE_LEN`],
//! before any offset is narrowed to 16 bits.

use super::{CEL_HEADER_LEN, HEADER_LEN, MAX_HEIGHT, MAX_WIDTH};
use crate::agi::MAX_RESOURCE_LEN;

/// The number of colours a cel can use, one of which must be transparent.
const COLOURS: usize = 16;
/// The longest run of one colour in a row.
const MAX_RUN: usize = 15;

/// A cel as pixels: `width × height` pixels, row by row from the top, each
/// a colour from 0 to 15 or `None` for transparent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cel {
    pub width: u8,
    pub height: u8,
    pub pixels: Vec<Option<u8>>,
}

/// Why a cel cannot be added to a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The view would be longer than [`MAX_RESOURCE_LEN`] bytes.
    TooLarge,
    /// The cel's opaque pixels use all 16 colours, leaving none for its
    /// transparent colour.
    NoTransparentColour,
}

/// A view being built, cel by cel.
#[derive(Debug)]
pub struct Encoder {
    data: Vec<u8>,
    /// The number of cels in each loop.
    shape: Vec<u8>,
    /// The loop and cel of the next cel to add.
    next: (usize, usize),
    /// Where the current loop's cel table starts.
    loop_start: usize,
    /// Whether the view has already been found too large.
    failed: bool,
    /// Whether a cel could not be encoded, so the view must not be used.
    incomplete: bool,
}

impl Encoder {
    /// Starts a view with `shape[l]` cels in loop `l`.
    ///
    /// The view is rejected at once if its header and cel tables alone
    /// would be too large.
    ///
    /// # Panics
    ///
    /// If there are no loops, more than 255, or a loop has no cels.
    pub fn new(shape: &[u8]) -> Result<Encoder, Error> {
        assert!(
            (1..=255).contains(&shape.len()),
            "a view has 1 to 255 loops"
        );
        assert!(shape.iter().all(|&cels| cels > 0), "every loop has a cel");
        let header_len = HEADER_LEN + 2 * shape.len();
        let tables: usize = shape.iter().map(|&cels| 1 + 2 * usize::from(cels)).sum();
        if header_len + tables > MAX_RESOURCE_LEN {
            return Err(Error::TooLarge);
        }
        let mut data = vec![1, 1, shape.len() as u8, 0, 0];
        data.resize(header_len, 0);
        Ok(Encoder {
            data,
            shape: shape.to_vec(),
            next: (0, 0),
            loop_start: 0,
            failed: false,
            incomplete: false,
        })
    }

    /// Adds the next cel, in loop and cel order.
    ///
    /// After [`Error::TooLarge`], nothing more can be added. After
    /// [`Error::NoTransparentColour`], the same cel cannot be added, but the
    /// view goes on with the next, so that the caller can go on checking
    /// the other cels; such a view must not be used.
    ///
    /// # Panics
    ///
    /// If every cel has been added, the view has already been found too
    /// large, or the cel's size or pixels are invalid.
    pub fn push(&mut self, cel: &Cel) -> Result<(), Error> {
        assert!(!self.failed, "the view is already too large");
        let (lp, index) = self.next;
        assert!(lp < self.shape.len(), "every cel has been added");
        assert!((1..=MAX_WIDTH).contains(&cel.width), "cel width");
        assert!((1..=MAX_HEIGHT).contains(&cel.height), "cel height");
        assert_eq!(
            cel.pixels.len(),
            usize::from(cel.width) * usize::from(cel.height)
        );
        let cels = usize::from(self.shape[lp]);
        self.next = if index + 1 == cels {
            (lp + 1, 0)
        } else {
            (lp, index + 1)
        };
        if index == 0 {
            // Start the loop's cel table.
            let start = self.data.len();
            let offset = self.offset(start)?;
            self.grow(1 + 2 * cels)?;
            self.loop_start = start;
            self.data[HEADER_LEN + 2 * lp..][..2].copy_from_slice(&offset.to_le_bytes());
            self.data.push(cels as u8);
            self.data.resize(start + 1 + 2 * cels, 0);
        }
        let encoded = encode(cel).inspect_err(|_| self.incomplete = true)?;
        let start = self.data.len();
        self.grow(encoded.len())?;
        let offset = self.offset(start - self.loop_start)?;
        self.data[self.loop_start + 1 + 2 * index..][..2].copy_from_slice(&offset.to_le_bytes());
        self.data.extend_from_slice(&encoded);
        Ok(())
    }

    /// The finished view.
    ///
    /// # Panics
    ///
    /// If any cel has not been added or could not be encoded, or the view
    /// was found too large.
    pub fn finish(self) -> Vec<u8> {
        assert!(!self.failed, "the view is too large");
        assert!(!self.incomplete, "a cel could not be encoded");
        assert_eq!(self.next.0, self.shape.len(), "every cel must be added");
        self.data
    }

    /// Checks that the view can grow by `len` bytes and still fit.
    fn grow(&mut self, len: usize) -> Result<(), Error> {
        match self.data.len().checked_add(len) {
            Some(end) if end <= MAX_RESOURCE_LEN => Ok(()),
            _ => {
                self.failed = true;
                Err(Error::TooLarge)
            }
        }
    }

    /// An offset as a 16-bit value, or [`Error::TooLarge`] if it does not
    /// fit in a view.
    fn offset(&mut self, offset: usize) -> Result<u16, Error> {
        u16::try_from(offset).map_err(|_| {
            self.failed = true;
            Error::TooLarge
        })
    }
}

/// Encodes a cel: its header and its rows. The transparent colour is the
/// lowest colour none of its opaque pixels use, whether or not it has
/// transparent pixels, so that no visible colour is made transparent.
fn encode(cel: &Cel) -> Result<Vec<u8>, Error> {
    let mut used = [false; COLOURS];
    for colour in cel.pixels.iter().flatten() {
        used[usize::from(*colour)] = true;
    }
    let transparent = used
        .iter()
        .position(|used| !used)
        .ok_or(Error::NoTransparentColour)? as u8;
    let mut out = vec![cel.width, cel.height, transparent];
    debug_assert_eq!(out.len(), CEL_HEADER_LEN);
    for row in cel.pixels.chunks(usize::from(cel.width)) {
        let shown = row.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        let mut pixels = row[..shown].iter().map(|p| p.unwrap_or(transparent));
        let mut run: Option<(u8, usize)> = None;
        loop {
            let pixel = pixels.next();
            match (run, pixel) {
                (Some((colour, n)), Some(p)) if p == colour && n < MAX_RUN => {
                    run = Some((colour, n + 1));
                }
                _ => {
                    if let Some((colour, n)) = run {
                        out.push(colour << 4 | n as u8);
                    }
                    match pixel {
                        Some(p) => run = Some((p, 1)),
                        None => break,
                    }
                }
            }
        }
        out.push(0);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::validate;
    use super::*;

    /// A cel drawn as rows of hexadecimal digits, `.` for transparent.
    fn cel(rows: &[&str]) -> Cel {
        let pixels = rows
            .iter()
            .flat_map(|row| row.chars())
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect();
        Cel {
            width: rows[0].len() as u8,
            height: rows.len() as u8,
            pixels,
        }
    }

    fn view(loops: &[&[Cel]]) -> Vec<u8> {
        let shape: Vec<u8> = loops.iter().map(|cels| cels.len() as u8).collect();
        let mut encoder = Encoder::new(&shape).unwrap();
        for cel in loops.iter().flat_map(|cels| cels.iter()) {
            encoder.push(cel).unwrap();
        }
        encoder.finish()
    }

    /// Decodes a view written by the encoder back into cels.
    fn decode(data: &[u8]) -> Vec<Vec<Cel>> {
        let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
        (0..usize::from(data[2]))
            .map(|lp| {
                let start = word(HEADER_LEN + 2 * lp);
                (0..usize::from(data[start]))
                    .map(|i| {
                        let at = start + word(start + 1 + 2 * i);
                        let (width, height, transparent) = (data[at], data[at + 1], data[at + 2]);
                        let mut pixels = Vec::new();
                        let mut at = at + CEL_HEADER_LEN;
                        for _ in 0..height {
                            let mut row = Vec::new();
                            while data[at] != 0 {
                                let colour = data[at] >> 4;
                                let pixel = (colour != transparent).then_some(colour);
                                row.extend(std::iter::repeat_n(pixel, usize::from(data[at] & 15)));
                                at += 1;
                            }
                            at += 1;
                            row.resize(usize::from(width), None);
                            pixels.extend(row);
                        }
                        Cel {
                            width,
                            height,
                            pixels,
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn one_pixel() {
        // The same bytes as `MINIMAL` in the validator's tests.
        assert_eq!(
            view(&[&[cel(&["4"])]]),
            [1, 1, 1, 0, 0, 7, 0, 1, 3, 0, 1, 1, 0, 0x41, 0]
        );
    }

    #[test]
    fn rows_are_runs() {
        let data = view(&[&[cel(&["..4.", "4444", "....", "f..."])]]);
        assert_eq!(
            data[10..],
            [
                4, 4, 0, // width, height, transparent colour 0
                0x02, 0x41, 0, // leading transparency is kept
                0x44, 0, // a run of four
                0, // an empty row
                0xF1, 0, // trailing transparency is left out
            ]
        );
    }

    #[test]
    fn runs_are_at_most_15_pixels() {
        let data = view(&[&[cel(&[&"3".repeat(33)])]]);
        assert_eq!(data[13..], [0x3F, 0x3F, 0x33, 0]);
        let data = view(&[&[cel(&[&"3".repeat(15)])]]);
        assert_eq!(data[13..], [0x3F, 0]);
        let data = view(&[&[cel(&[&format!("{}3", ".".repeat(16))])]]);
        assert_eq!(data[13..], [0x0F, 0x01, 0x31, 0]);
    }

    #[test]
    fn transparent_colour_is_the_lowest_unused() {
        let data = view(&[&[cel(&["0.1"])]]);
        assert_eq!(data[10..], [3, 1, 2, 0x01, 0x21, 0x11, 0]);
        // Even with no transparent pixels.
        let data = view(&[&[cel(&["0123456789abcde"])]]);
        assert_eq!(data[12], 15);
        let mut encoder = Encoder::new(&[2]).unwrap();
        assert_eq!(
            encoder.push(&cel(&["0123456789abcdef"])),
            Err(Error::NoTransparentColour)
        );
        // The next cel can still be checked.
        assert_eq!(encoder.push(&cel(&["1"])), Ok(()));
    }

    #[test]
    fn loops_and_cels_are_in_order_and_round_trip() {
        let loops = [
            vec![cel(&["12", "3."]), cel(&["...", ".f."]), cel(&["0"])],
            vec![cel(&["a"])],
            vec![cel(&[&"7".repeat(160)]), cel(&["7"; 168])],
        ];
        let slices: Vec<&[Cel]> = loops.iter().map(Vec::as_slice).collect();
        let data = view(&slices);
        assert_eq!(validate(&data), Ok(()));
        assert_eq!(&data[..5], [1, 1, 3, 0, 0]);
        assert_eq!(decode(&data), loops);
    }

    #[test]
    fn oversized_views_are_rejected_before_narrowing() {
        // 100 loops of 100 cels, as two-digit frame names allow, each cel
        // one tall row of different colours: far more than a view holds.
        let mut wide = cel(&[&"0123456789abcde".repeat(10)]);
        wide.width = 150;
        let mut encoder = Encoder::new(&[100; 100]).unwrap();
        let mut added = 0;
        let error = loop {
            match encoder.push(&wide) {
                Ok(()) => added += 1,
                Err(error) => break error,
            }
            assert!(encoder.data.len() <= MAX_RESOURCE_LEN);
        };
        assert_eq!(error, Error::TooLarge);
        assert!(added > 0 && added < 10_000);
        assert!(encoder.data.len() <= MAX_RESOURCE_LEN);
        // As many cels in fewer loops, with smaller cel tables, fit, and
        // make a valid view.
        let shape: Vec<u8> = vec![100; added / 100]
            .into_iter()
            .chain((added % 100 > 0).then_some((added % 100) as u8))
            .collect();
        let mut encoder = Encoder::new(&shape).unwrap();
        for _ in 0..added {
            encoder.push(&wide).unwrap();
        }
        let data = encoder.finish();
        assert!(data.len() <= MAX_RESOURCE_LEN);
        assert_eq!(validate(&data), Ok(()));
    }

    #[test]
    fn a_cel_table_that_would_not_fit_is_rejected() {
        // Rows of 160 single-pixel runs take 161 bytes each.
        let row = "01".repeat(80);
        let full = cel(&vec![row.as_str(); 168]);
        let part = cel(&vec![row.as_str(); 70]);
        let mut encoder = Encoder::new(&[3, 100]).unwrap();
        for cel in [&full, &full, &part] {
            encoder.push(cel).unwrap();
        }
        // The header, loop 0's cel table and its three cels.
        let len = 9 + 7 + 2 * (3 + 168 * 161) + (3 + 70 * 161);
        assert_eq!(encoder.data.len(), len);
        // Loop 1's cel table, 201 bytes, would not fit, even before its
        // first cel.
        assert!(len + 201 > MAX_RESOURCE_LEN);
        assert_eq!(encoder.push(&cel(&["1"])), Err(Error::TooLarge));
        assert_eq!(encoder.data.len(), len);
    }

    #[test]
    fn oversized_cel_tables_are_rejected_at_once() {
        assert_eq!(Encoder::new(&[255; 255]).unwrap_err(), Error::TooLarge);
        assert!(Encoder::new(&[100; 100]).is_ok());
    }

    #[test]
    #[should_panic(expected = "already too large")]
    fn nothing_is_added_after_too_large() {
        let mut encoder = Encoder::new(&[255; 2]).unwrap();
        let big = cel(&["0123456789abcde"; 168]);
        while encoder.push(&big).is_ok() {}
        let _ = encoder.push(&big);
    }
}
