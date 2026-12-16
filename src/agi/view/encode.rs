//! Encoding of views from cels given as pixels.
//!
//! A view built from image frames is encoded here, then validated and
//! packaged like a view read from a file (see "Views from PNG frames" in
//! `docs/agi-backend.md`). The encoding is the simplest the format allows:
//! the header bytes `01 01`, one entry per loop in the loop table, no
//! description, and no mirrored or shared cels. Each loop's cel table is
//! followed by its cels, in order.
//!
//! Each cel is checked and encoded on its own by [`encode_cel`], then
//! placed in the view by an [`Encoder`], one at a time in loop and cel
//! order, so that a caller reading frames from files need hold only one
//! decoded frame at a time, and can go on checking frames whatever has
//! happened to the view. A frame that could not be read or encoded is
//! [skipped](Encoder::skip), keeping the later cels in their places. The
//! view's length is checked as each cel table and cel is placed, and the
//! view is rejected as soon as it would exceed [`MAX_RESOURCE_LEN`], so no
//! offset is narrowed to 16 bits unless it fits. [`Encoder::finish`] gives
//! the view only if every cel was placed.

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

/// A cel's opaque pixels use all 16 colours, leaving none for its
/// transparent colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoTransparentColour;

/// The view would be longer than [`MAX_RESOURCE_LEN`] bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// Why [`Encoder::finish`] gives no view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfinished {
    /// The view would be longer than [`MAX_RESOURCE_LEN`] bytes.
    TooLarge,
    /// A cel was skipped.
    Skipped,
    /// Not every cel was added or skipped.
    Missing,
}

/// A cel encoded on its own, ready to be placed in a view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedCel(Vec<u8>);

/// What has happened to a view being built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Every cel so far has been placed.
    Building,
    /// A cel was skipped, so the view will not be used, and its data is no
    /// longer kept; its length is still tracked.
    Skipped,
    /// The view is too large, and nothing more is tracked.
    TooLarge,
}

/// A view being built, cel by cel.
#[derive(Debug)]
pub struct Encoder {
    /// The view so far, while it is [`State::Building`].
    data: Vec<u8>,
    /// The length of the view so far, not counting skipped cels.
    len: usize,
    /// The number of cels in each loop.
    shape: Vec<u8>,
    /// The loop and cel of the next cel.
    next: (usize, usize),
    /// Where the current loop's cel table starts.
    loop_start: usize,
    state: State,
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
    pub fn new(shape: &[u8]) -> Result<Encoder, TooLarge> {
        assert!(
            (1..=255).contains(&shape.len()),
            "a view has 1 to 255 loops"
        );
        assert!(shape.iter().all(|&cels| cels > 0), "every loop has a cel");
        let header_len = HEADER_LEN + 2 * shape.len();
        let tables: usize = shape.iter().map(|&cels| 1 + 2 * usize::from(cels)).sum();
        if header_len + tables > MAX_RESOURCE_LEN {
            return Err(TooLarge);
        }
        let mut data = vec![1, 1, shape.len() as u8, 0, 0];
        data.resize(header_len, 0);
        Ok(Encoder {
            data,
            len: header_len,
            shape: shape.to_vec(),
            next: (0, 0),
            loop_start: 0,
            state: State::Building,
        })
    }

    /// Places the next cel, in loop and cel order.
    ///
    /// [`TooLarge`] is given once, for the cel, or the start of the loop's
    /// cel table, that would take the view past the limit. Cels after it
    /// are accepted and ignored, so the caller can go on checking frames.
    ///
    /// # Panics
    ///
    /// If every cel has already been added or skipped.
    pub fn push(&mut self, cel: EncodedCel) -> Result<(), TooLarge> {
        self.place(Some(&cel.0))
    }

    /// Skips the next cel, for a frame that could not be read or encoded,
    /// so that the cels after it keep their places. The view will not be
    /// finished, but the cels after it are still counted, so that a view
    /// that would be too large is still reported, as by [`push`](Self::push).
    ///
    /// # Panics
    ///
    /// If every cel has already been added or skipped.
    pub fn skip(&mut self) -> Result<(), TooLarge> {
        self.place(None)
    }

    /// The finished view, if every cel was placed and it fits.
    pub fn finish(self) -> Result<Vec<u8>, Unfinished> {
        match self.state {
            State::TooLarge => Err(Unfinished::TooLarge),
            State::Skipped => Err(Unfinished::Skipped),
            State::Building if self.next.0 < self.shape.len() => Err(Unfinished::Missing),
            State::Building => Ok(self.data),
        }
    }

    fn place(&mut self, cel: Option<&[u8]>) -> Result<(), TooLarge> {
        let (lp, index) = self.next;
        assert!(lp < self.shape.len(), "every cel has been added");
        let cels = usize::from(self.shape[lp]);
        self.next = if index + 1 == cels {
            (lp + 1, 0)
        } else {
            (lp, index + 1)
        };
        if self.state == State::TooLarge {
            return Ok(());
        }
        if index == 0 {
            // Start the loop's cel table.
            let start = self.len;
            self.grow(1 + 2 * cels)?;
            self.loop_start = start;
            if self.state == State::Building {
                let offset = narrow(start);
                self.data[HEADER_LEN + 2 * lp..][..2].copy_from_slice(&offset.to_le_bytes());
                self.data.push(cels as u8);
                self.data.resize(start + 1 + 2 * cels, 0);
            }
        }
        let start = self.len;
        let Some(cel) = cel else {
            self.state = State::Skipped;
            self.data = Vec::new();
            return Ok(());
        };
        self.grow(cel.len())?;
        if self.state == State::Building {
            let offset = narrow(start - self.loop_start);
            self.data[self.loop_start + 1 + 2 * index..][..2]
                .copy_from_slice(&offset.to_le_bytes());
            self.data.extend_from_slice(cel);
            debug_assert_eq!(self.data.len(), self.len);
        }
        Ok(())
    }

    /// Counts `len` more bytes, or finds the view too large.
    fn grow(&mut self, len: usize) -> Result<(), TooLarge> {
        match self.len.checked_add(len) {
            Some(end) if end <= MAX_RESOURCE_LEN => {
                self.len = end;
                Ok(())
            }
            _ => {
                self.state = State::TooLarge;
                self.data = Vec::new();
                Err(TooLarge)
            }
        }
    }
}

/// An offset within a view, which [`Encoder::grow`] has kept within
/// [`MAX_RESOURCE_LEN`], as a 16-bit value.
fn narrow(offset: usize) -> u16 {
    u16::try_from(offset).expect("offsets are within the view's length limit")
}

/// Encodes a cel: its header and its rows. The transparent colour is the
/// lowest colour none of its opaque pixels use, whether or not it has
/// transparent pixels, so that no visible colour is made transparent.
///
/// # Panics
///
/// If the cel's size is out of range, or its pixels do not match its size
/// or are not colours from 0 to 15.
pub fn encode_cel(cel: &Cel) -> Result<EncodedCel, NoTransparentColour> {
    assert!((1..=MAX_WIDTH).contains(&cel.width), "cel width");
    assert!((1..=MAX_HEIGHT).contains(&cel.height), "cel height");
    assert_eq!(
        cel.pixels.len(),
        usize::from(cel.width) * usize::from(cel.height)
    );
    let mut used = [false; COLOURS];
    for colour in cel.pixels.iter().flatten() {
        used[usize::from(*colour)] = true;
    }
    let transparent = used
        .iter()
        .position(|used| !used)
        .ok_or(NoTransparentColour)? as u8;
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
    Ok(EncodedCel(out))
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
            encoder.push(encode_cel(cel).unwrap()).unwrap();
        }
        encoder.finish().unwrap()
    }

    /// A cel whose encoding is `len` bytes: 168 rows of single-pixel runs
    /// of colours 0 and 1, from 0 to 160 runs each.
    fn cel_of_len(len: usize) -> EncodedCel {
        let runs = len - CEL_HEADER_LEN - 168;
        assert!(runs <= 168 * 160);
        let rows: Vec<String> = (0..168)
            .map(|row| {
                let n = runs / 168 + usize::from(row < runs % 168);
                let pixels: String = (0..n).map(|i| if i % 2 == 0 { '0' } else { '1' }).collect();
                format!("{pixels:.<160}")
            })
            .collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let encoded = encode_cel(&cel(&rows)).unwrap();
        assert_eq!(encoded.0.len(), len);
        encoded
    }

    /// The largest cel: 168 rows of 160 single-pixel runs.
    const FULL: usize = CEL_HEADER_LEN + 168 * 161;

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
        // A cel is checked on its own, without a view.
        assert_eq!(
            encode_cel(&cel(&["0123456789abcdef"])),
            Err(NoTransparentColour)
        );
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
    fn the_largest_view_fits_and_one_byte_more_does_not() {
        // One loop of three cels: a 7-byte header, a 7-byte cel table, and
        // cels making up the rest.
        for (len, fits) in [(MAX_RESOURCE_LEN, true), (MAX_RESOURCE_LEN + 1, false)] {
            let mut encoder = Encoder::new(&[3]).unwrap();
            encoder.push(cel_of_len(FULL)).unwrap();
            encoder.push(cel_of_len(FULL)).unwrap();
            let last = encoder.push(cel_of_len(len - 14 - 2 * FULL));
            if fits {
                assert_eq!(last, Ok(()));
                let data = encoder.finish().unwrap();
                assert_eq!(data.len(), MAX_RESOURCE_LEN);
                assert_eq!(validate(&data), Ok(()));
            } else {
                assert_eq!(last, Err(TooLarge));
                assert_eq!(encoder.finish(), Err(Unfinished::TooLarge));
            }
        }
    }

    #[test]
    fn oversized_views_are_rejected_before_narrowing() {
        // 100 loops of 100 cels, as two-digit frame names allow, each cel
        // one row of different colours: far more than a view holds.
        let wide = cel(&[&"0123456789abcde".repeat(10)]);
        let mut encoder = Encoder::new(&[100; 100]).unwrap();
        let mut added = 0;
        while encoder.push(encode_cel(&wide).unwrap()).is_ok() {
            added += 1;
            assert!(encoder.data.len() <= MAX_RESOURCE_LEN);
        }
        assert!(added > 0 && added < 10_000);
        // The rest are accepted and ignored, so that their frames can
        // still be checked, and the view is not given.
        for _ in added + 1..10_000 {
            assert_eq!(encoder.push(encode_cel(&wide).unwrap()), Ok(()));
        }
        assert!(encoder.data.is_empty());
        assert_eq!(encoder.finish(), Err(Unfinished::TooLarge));
        // As many cels in fewer loops, with smaller cel tables, fit, and
        // make a valid view.
        let shape: Vec<u8> = vec![100; added / 100]
            .into_iter()
            .chain((added % 100 > 0).then_some((added % 100) as u8))
            .collect();
        let mut encoder = Encoder::new(&shape).unwrap();
        for _ in 0..added {
            encoder.push(encode_cel(&wide).unwrap()).unwrap();
        }
        let data = encoder.finish().unwrap();
        assert_eq!(validate(&data), Ok(()));
    }

    #[test]
    fn a_cel_table_that_would_not_fit_is_rejected() {
        let mut encoder = Encoder::new(&[3, 100]).unwrap();
        encoder.push(cel_of_len(FULL)).unwrap();
        encoder.push(cel_of_len(FULL)).unwrap();
        encoder.push(cel_of_len(11_317)).unwrap();
        // The header, loop 0's cel table and its three cels.
        let len = 9 + 7 + 2 * FULL + 11_317;
        assert_eq!(encoder.data.len(), len);
        // Loop 1's cel table, 201 bytes, would not fit, even before its
        // first cel.
        assert!(len + 201 > MAX_RESOURCE_LEN);
        assert_eq!(encoder.push(cel_of_len(200)), Err(TooLarge));
        assert_eq!(encoder.finish(), Err(Unfinished::TooLarge));
    }

    #[test]
    fn oversized_cel_tables_are_rejected_at_once() {
        assert_eq!(Encoder::new(&[255; 255]).unwrap_err(), TooLarge);
        assert!(Encoder::new(&[100; 100]).is_ok());
    }

    #[test]
    fn unfinished_views_are_not_given() {
        let one = || encode_cel(&cel(&["1"])).unwrap();
        // Not every cel added.
        let mut encoder = Encoder::new(&[2, 1]).unwrap();
        assert_eq!(encoder.push(one()), Ok(()));
        assert_eq!(encoder.push(one()), Ok(()));
        assert_eq!(encoder.finish(), Err(Unfinished::Missing));
        // A cel skipped, as after `NoTransparentColour`, and the rest added.
        let mut encoder = Encoder::new(&[2, 1]).unwrap();
        assert_eq!(encoder.push(one()), Ok(()));
        assert_eq!(encoder.skip(), Ok(()));
        assert_eq!(encoder.push(one()), Ok(()));
        assert_eq!(encoder.finish(), Err(Unfinished::Skipped));
        // The first cel skipped.
        let mut encoder = Encoder::new(&[1]).unwrap();
        assert_eq!(encoder.skip(), Ok(()));
        assert_eq!(encoder.finish(), Err(Unfinished::Skipped));
    }

    #[test]
    fn a_view_with_skipped_cels_is_still_found_too_large() {
        // The skipped cel counts for nothing, but the cels after it are
        // still counted in their places: here the third full cel, in loop
        // 1, crosses the limit.
        let mut encoder = Encoder::new(&[2, 3]).unwrap();
        assert_eq!(encoder.push(cel_of_len(FULL)), Ok(()));
        assert_eq!(encoder.skip(), Ok(()));
        assert_eq!(encoder.push(cel_of_len(FULL)), Ok(()));
        assert_eq!(encoder.push(cel_of_len(FULL)), Err(TooLarge));
        assert_eq!(encoder.skip(), Ok(()));
        assert_eq!(encoder.finish(), Err(Unfinished::TooLarge));
    }

    #[test]
    #[should_panic(expected = "every cel has been added")]
    fn no_more_cels_than_the_shape() {
        let mut encoder = Encoder::new(&[1]).unwrap();
        let _ = encoder.skip();
        let _ = encoder.skip();
    }
}
