//! Building views from PNG frames.
//!
//! A view declared with `directory` has one PNG file per cel, found and
//! ordered by the checker. Each frame is read, checked and turned into a
//! cel here, then encoded, one at a time in loop and cel order, so that at
//! most one decoded image is held. The rules are in "Views from PNG frames"
//! in `docs/agi-backend.md`:
//!
//! - a frame is a still PNG of at most [`MAX_FRAME_LEN`] bytes, with a bit
//!   depth of 8 or less, 2 to 320 pixels wide and 1 to 168 high, checked
//!   from its header before it is decoded;
//! - colours are the sample values stored in the file, with no gamma or
//!   colour-space conversion;
//! - every pixel is transparent (alpha 0) or opaque (alpha 255);
//! - the width is even, and the pixels of each pair, columns 0 and 1, 2 and
//!   3 and so on, are identical, as they make one AGI pixel;
//! - every opaque colour is one of the 16 EGA colours, or with `palette =
//!   normalize`, is mapped to the nearest, with a warning for each frame
//!   that has such colours. Pairs are checked before mapping.
//!
//! Every frame is checked, even once the view is known to be unusable, so
//! that every bad frame is reported at once.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::Cursor;

use super::encode::{self, Cel, Encoder, Unfinished};
use crate::check::{FileKind, Files};
use crate::diagnostic::Diagnostic;
use crate::game::{Frames, Palette, Resource};
use crate::source::Span;

/// The largest frame file, in bytes.
pub const MAX_FRAME_LEN: usize = 1 << 20;
/// The widest frame image: two image pixels for each of the 160 pixels of
/// the widest cel.
const MAX_IMAGE_WIDTH: u32 = 320;
/// The tallest frame image, the height of the tallest cel.
const MAX_IMAGE_HEIGHT: u32 = 168;
/// The most memory the PNG decoder may allocate for one frame, which is
/// far more than a valid frame needs.
const DECODER_LIMIT: usize = 4 << 20;

/// The EGA palette, whose index is the AGI colour.
const EGA: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0x00, 0x00, 0xAA],
    [0x00, 0xAA, 0x00],
    [0x00, 0xAA, 0xAA],
    [0xAA, 0x00, 0x00],
    [0xAA, 0x00, 0xAA],
    [0xAA, 0x55, 0x00],
    [0xAA, 0xAA, 0xAA],
    [0x55, 0x55, 0x55],
    [0x55, 0x55, 0xFF],
    [0x55, 0xFF, 0x55],
    [0x55, 0xFF, 0xFF],
    [0xFF, 0x55, 0x55],
    [0xFF, 0x55, 0xFF],
    [0xFF, 0xFF, 0x55],
    [0xFF, 0xFF, 0xFF],
];

/// The names of the EGA colours, by index.
const NAMES: [&str; 16] = [
    "black",
    "blue",
    "green",
    "cyan",
    "red",
    "magenta",
    "brown",
    "light grey",
    "dark grey",
    "light blue",
    "light green",
    "light cyan",
    "light red",
    "light magenta",
    "yellow",
    "white",
];

/// The most colours outside the palette listed for one frame.
const MAX_COLOURS_LISTED: usize = 4;

/// Builds the raw view for `view`, which has `frames`, reading them with
/// `files`. Problems, and colours mapped by `palette = normalize`, are
/// reported at the directory's string literal. The view is `None` if any
/// diagnostic is an error.
pub fn build(
    view: &Resource,
    frames: &Frames,
    files: &mut dyn Files,
) -> (Option<Vec<u8>>, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let shape: Vec<u8> = frames
        .loops
        .iter()
        .map(|cels| u8::try_from(cels.len()).expect("at most 100 cels in a loop"))
        .collect();
    let mut encoder = match Encoder::new(&shape) {
        Ok(encoder) => Some(encoder),
        Err(encode::TooLarge) => {
            diagnostics.push(too_large(view, None));
            None
        }
    };
    for name in frames.loops.iter().flatten() {
        let path = Frames::path(&view.path, name);
        let at = |message: String| Diagnostic::error(message).with_span(view.path_span);
        let cel = files
            .read(view.path_span, &path, FileKind::Frame)
            .map_err(|error| {
                vec![
                    at(format!("cannot read `{path}`"))
                        .with_label(error.to_string())
                        .with_note("the path is relative to the directory of this source file"),
                ]
            })
            .and_then(|data| cel(&path, &data, frames.palette, view.path_span))
            .map(|(cel, mapped)| {
                diagnostics.extend(mapped);
                cel
            });
        let encoded = cel.and_then(|cel| {
            encode::encode_cel(&cel).map_err(|encode::NoTransparentColour| {
                vec![
                    at(format!("`{path}` uses all 16 colours"))
                        .with_note(
                            "an AGI cel needs a colour it does not use as its transparent \
                             colour, even if it has no transparent pixels",
                        )
                        .with_note("use at most 15 colours in each frame"),
                ]
            })
        });
        let Some(encoder) = &mut encoder else {
            diagnostics.extend(encoded.err().into_iter().flatten());
            continue;
        };
        let placed = match encoded {
            Ok(encoded) => encoder.push(encoded),
            Err(errors) => {
                diagnostics.extend(errors);
                encoder.skip()
            }
        };
        if placed.is_err() {
            diagnostics.push(too_large(view, Some(&path)));
        }
    }
    let data = match encoder.map(Encoder::finish) {
        Some(Ok(data)) if !diagnostics.iter().any(Diagnostic::is_error) => Some(data),
        Some(Ok(_) | Err(Unfinished::TooLarge | Unfinished::Skipped)) | None => None,
        Some(Err(Unfinished::Missing)) => unreachable!("every frame is placed or skipped"),
    };
    (data, diagnostics)
}

/// The error for a view that is too large, naming the frame that took it
/// past the limit, if it was one.
fn too_large(view: &Resource, frame: Option<&str>) -> Diagnostic {
    let diagnostic = Diagnostic::error(format!("view `{}` is too large for AGI", view.name))
        .with_span(view.path_span)
        .with_note(format!(
            "an AGI view is at most {} bytes",
            crate::agi::MAX_RESOURCE_LEN
        ));
    match frame {
        Some(frame) => diagnostic.with_note(format!("`{frame}` takes it past the limit")),
        None => diagnostic,
    }
}

/// An image decoded to 8-bit RGBA.
struct Image {
    width: usize,
    height: usize,
    rgba: Vec<[u8; 4]>,
}

/// Reads the frame `path`, whose contents are `data`, as a cel, matching its
/// colours with the palette as `palette` says. Problems are reported at
/// `span`, the directory's string literal. With `palette = normalize`, a
/// warning listing the colours mapped comes with the cel, if any were.
fn cel(
    path: &str,
    data: &[u8],
    palette: Palette,
    span: Span,
) -> Result<(Cel, Option<Diagnostic>), Vec<Diagnostic>> {
    let at = |message: String| Diagnostic::error(message).with_span(span);
    let image = decode(path, data, at).map_err(|error| vec![error])?;
    let mut errors = Vec::new();
    let pixel = |x: usize, y: usize| image.rgba[y * image.width + x];

    let partial = Pixels::find(&image, |x, y| !matches!(pixel(x, y)[3], 0 | 255));
    if let Some(partial) = partial {
        let [.., alpha] = pixel(partial.x, partial.y);
        errors.push(
            at(format!("`{path}` has pixels that are partly transparent"))
                .with_note(format!(
                    "the first is at {}, with alpha {alpha}{}",
                    partial.at(),
                    partial.more()
                ))
                .with_note(
                    "every pixel must be fully transparent (alpha 0) or fully opaque \
                     (alpha 255), so that soft edges are not made hard silently",
                ),
        );
        return Err(errors);
    }

    let opaque = |x, y| pixel(x, y)[3] == 255;
    let same = |x, y| {
        let (a, b) = (pixel(x, y), pixel(x + 1, y));
        a[3] == b[3] && (a[3] == 0 || a == b)
    };
    if let Some(pairs) = Pixels::find(&image, |x, y| x % 2 == 0 && !same(x, y)) {
        errors.push(
            at(format!("`{path}` has pixel pairs that differ"))
                .with_note(format!(
                    "the first pair starts at {}{}",
                    pairs.at(),
                    pairs.more()
                ))
                .with_note(
                    "AGI pixels are twice as wide as they are high: draw each as two identical \
                     pixels side by side, in columns 0 and 1, 2 and 3, and so on",
                ),
        );
    }

    // Colours outside the palette, in the order they are first found, and
    // each one's index in that list.
    let mut unknown: Vec<([u8; 3], Pixels)> = Vec::new();
    let mut index: HashMap<[u8; 3], usize> = HashMap::new();
    for y in 0..image.height {
        for x in 0..image.width {
            let [r, g, b, _] = pixel(x, y);
            let rgb = [r, g, b];
            if !opaque(x, y) || EGA.contains(&rgb) {
                continue;
            }
            match index.entry(rgb) {
                Entry::Occupied(at) => unknown[*at.get()].1.count += 1,
                Entry::Vacant(at) => {
                    at.insert(unknown.len());
                    unknown.push((rgb, Pixels { x, y, count: 1 }));
                }
            }
        }
    }
    // Each colour outside the palette, listed with where it is found, and
    // with `palette = normalize`, what it becomes.
    let listed = |mut diagnostic: Diagnostic, becomes: &dyn Fn([u8; 3]) -> String| {
        for (rgb, pixels) in unknown.iter().take(MAX_COLOURS_LISTED) {
            let count = match pixels.count {
                1 => "1 pixel".to_string(),
                n => format!("{n} pixels"),
            };
            diagnostic = diagnostic.with_note(format!(
                "{} in {count}, the first at {}{}",
                hex(*rgb),
                pixels.at(),
                becomes(*rgb)
            ));
        }
        if unknown.len() > MAX_COLOURS_LISTED {
            diagnostic = diagnostic.with_note(format!(
                "and {} other colours",
                unknown.len() - MAX_COLOURS_LISTED
            ));
        }
        diagnostic
    };
    let mut mapped = None;
    if !unknown.is_empty() {
        match palette {
            Palette::Strict => errors.push(
                listed(
                    at(format!(
                        "`{path}` uses colours that are not in the EGA palette"
                    )),
                    &|_| String::new(),
                )
                .with_note(
                    "with `palette = strict`, every opaque pixel must be exactly one of the 16 \
                     EGA colours, such as #000000 (black) or #AA5500 (brown)",
                ),
            ),
            Palette::Normalize if errors.is_empty() => {
                let warning = Diagnostic::warning(format!(
                    "`{path}` has colours that are not in the EGA palette, which were mapped to \
                     the nearest"
                ))
                .with_span(span);
                mapped = Some(
                    listed(warning, &|rgb| {
                        let index = nearest(rgb);
                        format!(", became {} ({})", hex(EGA[index]), NAMES[index])
                    })
                    .with_note(
                        "with `palette = normalize`, the nearest is the EGA colour at the \
                         smallest squared distance in RGB, the lower-numbered if two are as near",
                    ),
                );
            }
            Palette::Normalize => {}
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let width = image.width / 2;
    let pixels = (0..image.height)
        .flat_map(|y| (0..width).map(move |x| (2 * x, y)))
        .map(|(x, y)| {
            let [r, g, b, alpha] = pixel(x, y);
            (alpha == 255).then(|| nearest([r, g, b]) as u8)
        })
        .collect();
    let cel = Cel {
        width: u8::try_from(width).expect("checked against the largest image"),
        height: u8::try_from(image.height).expect("checked against the largest image"),
        pixels,
    };
    Ok((cel, mapped))
}

/// Decodes a frame, checking its size and format first.
fn decode(path: &str, data: &[u8], at: impl Fn(String) -> Diagnostic) -> Result<Image, Diagnostic> {
    if data.len() > MAX_FRAME_LEN {
        return Err(at(format!("`{path}` is too large for a frame"))
            .with_note(format!("a frame is at most {MAX_FRAME_LEN} bytes (1 MiB)")));
    }
    let invalid = |error: png::DecodingError| {
        at(format!("`{path}` is not a valid PNG file")).with_note(error.to_string())
    };
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(data),
        png::Limits {
            bytes: DECODER_LIMIT,
        },
    );
    // Expand palettes and low bit depths to 8 bits, and `tRNS` to alpha.
    // No other transformation, such as gamma, is applied.
    decoder.set_transformations(png::Transformations::EXPAND);
    // Colour profiles and text are never used, so they are not decompressed.
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_ignore_text_chunk(true);
    let header = decoder.read_header_info().map_err(invalid)?;
    if header.bit_depth == png::BitDepth::Sixteen {
        return Err(at(format!("`{path}` has 16 bits per channel"))
            .with_note("save it with 8 bits per channel, so that its colours can be compared exactly with the target's"));
    }
    let (width, height) = (header.width, header.height);
    if !(2..=MAX_IMAGE_WIDTH).contains(&width) || !(1..=MAX_IMAGE_HEIGHT).contains(&height) {
        return Err(
            at(format!("`{path}` is {width} × {height} pixels")).with_note(format!(
                "a frame is 2 to {MAX_IMAGE_WIDTH} pixels wide, two for each AGI pixel, and 1 to \
             {MAX_IMAGE_HEIGHT} high"
            )),
        );
    }
    if width % 2 != 0 {
        return Err(
            at(format!("`{path}` is {width} pixels wide, an odd number")).with_note(
                "AGI pixels are twice as wide as they are high, so each is drawn as two pixels \
             side by side, and a frame's width is even",
            ),
        );
    }
    let mut reader = decoder.read_info().map_err(invalid)?;
    if reader.info().animation_control.is_some() {
        return Err(at(format!("`{path}` is an animated PNG")).with_note(
            "each frame is one still image, one cel; draw each cel of a loop in its own file",
        ));
    }
    let mut buffer = vec![
        0;
        reader
            .output_buffer_size()
            .expect("small images fit in memory")
    ];
    let output = reader.next_frame(&mut buffer).map_err(invalid)?;
    // Read the rest of the file, up to `IEND`, so that a file cut short or
    // with malformed chunks after the image is rejected.
    reader.finish().map_err(invalid)?;
    debug_assert_eq!(output.bit_depth, png::BitDepth::Eight);
    let samples = &buffer[..output.buffer_size()];
    let rgba = match output.color_type {
        png::ColorType::Grayscale => samples.iter().map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::GrayscaleAlpha => samples
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[v, alpha]| [v, v, v, alpha])
            .collect(),
        png::ColorType::Rgb => samples
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        png::ColorType::Rgba => samples.as_chunks::<4>().0.to_vec(),
        png::ColorType::Indexed => unreachable!("palettes are expanded"),
    };
    Ok(Image {
        width: width as usize,
        height: height as usize,
        rgba,
    })
}

/// The pixels of an image with some property: the first, in rows from the
/// top, and how many there are.
struct Pixels {
    x: usize,
    y: usize,
    count: usize,
}

impl Pixels {
    /// The pixels at which `test` holds, if any.
    fn find(image: &Image, test: impl Fn(usize, usize) -> bool) -> Option<Pixels> {
        let mut found: Option<Pixels> = None;
        for y in 0..image.height {
            for x in 0..image.width {
                if !test(x, y) {
                    continue;
                }
                match &mut found {
                    Some(pixels) => pixels.count += 1,
                    None => found = Some(Pixels { x, y, count: 1 }),
                }
            }
        }
        found
    }

    /// Where the first is, counted from x = 0, y = 0 at the top left.
    fn at(&self) -> String {
        format!("x = {}, y = {}", self.x, self.y)
    }

    /// How many more there are, if any, to follow [`at`](Self::at).
    fn more(&self) -> String {
        match self.count - 1 {
            0 => String::new(),
            more => format!(", and {more} more"),
        }
    }
}

/// The index of the EGA colour nearest `rgb`: the one at the smallest
/// squared distance in RGB, the lowest index if several are as near. A
/// colour in the palette is its own nearest.
fn nearest(rgb: [u8; 3]) -> usize {
    let distance = |colour: &[u8; 3]| -> u32 {
        (0..3)
            .map(|i| (i32::from(rgb[i]) - i32::from(colour[i])).pow(2) as u32)
            .sum()
    };
    // `min_by_key` keeps the first of equal keys.
    (0..EGA.len())
        .min_by_key(|&i| distance(&EGA[i]))
        .expect("the palette has colours")
}

/// A colour as `#RRGGBB`.
fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;
    use crate::source::Span;

    /// Frame files by path.
    struct Files(HashMap<String, Vec<u8>>);

    impl crate::check::Files for Files {
        fn read(&mut self, _: Span, path: &str, _: FileKind) -> io::Result<Vec<u8>> {
            self.0
                .get(path)
                .cloned()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))
        }
    }

    const BROWN: [u8; 4] = [0xAA, 0x55, 0x00, 255];
    const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];

    /// Writes a PNG, letting `setup` change the encoder.
    fn png_with(
        width: u32,
        height: u32,
        colour: png::ColorType,
        depth: png::BitDepth,
        data: &[u8],
        setup: impl FnOnce(&mut png::Encoder<&mut Vec<u8>>),
    ) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(colour);
        encoder.set_depth(depth);
        setup(&mut encoder);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
        out
    }

    /// An 8-bit RGBA PNG of rows of pixels.
    fn rgba(rows: &[&[[u8; 4]]]) -> Vec<u8> {
        let data: Vec<u8> = rows
            .iter()
            .flat_map(|row| row.iter().flatten())
            .copied()
            .collect();
        png_with(
            rows[0].len() as u32,
            rows.len() as u32,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &data,
            |_| {},
        )
    }

    /// Builds a view from `loops` of frame files, named `LL-CC.png`, in
    /// `art/`, with `palette = strict`: the view, which must come with no
    /// warnings, or the diagnostics.
    fn build_view(loops: &[&[Vec<u8>]]) -> Result<Vec<u8>, Vec<Diagnostic>> {
        match build_with(loops, Palette::Strict) {
            (Some(data), diagnostics) => {
                assert!(diagnostics.is_empty(), "{diagnostics:?}");
                Ok(data)
            }
            (None, diagnostics) => Err(diagnostics),
        }
    }

    /// Builds a view as [`build_view`] does, with `palette`.
    fn build_with(loops: &[&[Vec<u8>]], palette: Palette) -> (Option<Vec<u8>>, Vec<Diagnostic>) {
        let mut files = HashMap::new();
        let mut names = Vec::new();
        for (lp, cels) in loops.iter().enumerate() {
            let mut loop_names = Vec::new();
            for (cel, data) in cels.iter().enumerate() {
                let name = format!("{lp:02}-{cel:02}.png");
                files.insert(format!("art/{name}"), data.clone());
                loop_names.push(name);
            }
            names.push(loop_names);
        }
        let view = Resource {
            name: "v".to_string(),
            path: "art/".to_string(),
            path_span: Span::new(10, 16),
            data: Vec::new(),
            frames: None,
            walk_from: 0,
            used: true,
        };
        let frames = Frames {
            loops: names,
            palette,
        };
        build(&view, &frames, &mut Files(files))
    }

    /// The error messages and notes from building a view of one frame.
    fn errors(frame: Vec<u8>) -> Vec<(String, Vec<String>)> {
        build_view(&[&[frame]])
            .unwrap_err()
            .into_iter()
            .map(|d| {
                assert_eq!(d.span, Some(Span::new(10, 16)));
                (d.message, d.notes.into_iter().map(|n| n.message).collect())
            })
            .collect()
    }

    fn messages(frame: Vec<u8>) -> Vec<String> {
        errors(frame)
            .into_iter()
            .map(|(message, _)| message)
            .collect()
    }

    /// The view the encoder makes of `loops` of cels.
    fn encoded(loops: &[&[Cel]]) -> Vec<u8> {
        let shape: Vec<u8> = loops.iter().map(|cels| cels.len() as u8).collect();
        let mut encoder = Encoder::new(&shape).unwrap();
        for cel in loops.iter().copied().flatten() {
            encoder.push(encode::encode_cel(cel).unwrap()).unwrap();
        }
        encoder.finish().unwrap()
    }

    /// A 2 × 2 cel: brown and transparent, then white and brown.
    fn cel() -> Cel {
        Cel {
            width: 2,
            height: 2,
            pixels: vec![Some(6), None, Some(15), Some(6)],
        }
    }

    /// `cel()` as an RGBA image, each pixel drawn twice.
    fn frame() -> Vec<u8> {
        rgba(&[&[BROWN, BROWN, CLEAR, CLEAR], &[WHITE, WHITE, BROWN, BROWN]])
    }

    #[test]
    fn frames_become_cels_in_loop_and_cel_order() {
        let one = Cel {
            width: 1,
            height: 1,
            pixels: vec![Some(15)],
        };
        let data = build_view(&[&[frame(), rgba(&[&[WHITE, WHITE]])], &[frame()]]).unwrap();
        assert_eq!(data, encoded(&[&[cel(), one], &[cel()]]));
        assert_eq!(super::super::validate(&data), Ok(()));
    }

    #[test]
    fn every_colour_type_and_depth_is_read_as_colours() {
        let expected = encoded(&[&[cel()]]);
        // Indexed, with transparency from `tRNS`, at 8 and 2 bits.
        let palette = [0xAA, 0x55, 0x00, 0x12, 0x34, 0x56, 0xFF, 0xFF, 0xFF];
        let indexed = |depth, data: &[u8]| {
            png_with(4, 2, png::ColorType::Indexed, depth, data, |e| {
                e.set_palette(palette.to_vec());
                e.set_trns(vec![255, 0, 255]);
            })
        };
        let frames = [
            indexed(png::BitDepth::Eight, &[0, 0, 1, 1, 2, 2, 0, 0]),
            indexed(png::BitDepth::Two, &[0b0000_0101, 0b1010_0000]),
        ];
        for frame in frames {
            assert_eq!(build_view(&[&[frame]]), Ok(expected.clone()));
        }
        // Grey, at 8 and 1 bits, with transparency from `tRNS` or alpha.
        let grey = Cel {
            width: 2,
            height: 1,
            pixels: vec![Some(0), Some(15)],
        };
        let expected = encoded(&[&[grey]]);
        let frames = [
            png_with(
                4,
                1,
                png::ColorType::Grayscale,
                png::BitDepth::Eight,
                &[0, 0, 255, 255],
                |_| {},
            ),
            png_with(
                4,
                1,
                png::ColorType::Grayscale,
                png::BitDepth::One,
                &[0b0011_0000],
                |_| {},
            ),
            png_with(
                4,
                1,
                png::ColorType::GrayscaleAlpha,
                png::BitDepth::Eight,
                &[0, 255, 0, 255, 255, 255, 255, 255],
                |_| {},
            ),
            png_with(
                4,
                1,
                png::ColorType::Rgb,
                png::BitDepth::Eight,
                &[0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255],
                |_| {},
            ),
        ];
        for frame in frames {
            assert_eq!(build_view(&[&[frame]]), Ok(expected.clone()));
        }
        // Grey with a transparent grey from `tRNS`.
        let frame = png_with(
            4,
            1,
            png::ColorType::Grayscale,
            png::BitDepth::Eight,
            &[7, 7, 255, 255],
            |e| {
                e.set_trns(vec![0, 7]);
            },
        );
        let clear = Cel {
            width: 2,
            height: 1,
            pixels: vec![None, Some(15)],
        };
        assert_eq!(build_view(&[&[frame]]), Ok(encoded(&[&[clear]])));
    }

    #[test]
    fn colour_management_is_ignored() {
        let data: Vec<u8> = [BROWN, BROWN].iter().flatten().copied().collect();
        let brown = Cel {
            width: 1,
            height: 1,
            pixels: vec![Some(6)],
        };
        let expected = Ok(encoded(&[&[brown]]));
        let managed = png_with(
            2,
            1,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &data,
            |e| {
                e.set_source_gamma(png::ScaledFloat::new(1.0 / 1.8));
                e.set_source_chromaticities(png::SourceChromaticities::new(
                    (0.3127, 0.3290),
                    (0.64, 0.33),
                    (0.30, 0.60),
                    (0.15, 0.06),
                ));
            },
        );
        assert_eq!(build_view(&[&[managed]]), expected);
        let srgb = png_with(
            2,
            1,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &data,
            |e| {
                e.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
            },
        );
        assert_eq!(build_view(&[&[srgb]]), expected);
        // An embedded profile, which would change the colours if applied.
        let mut info = png::Info::with_size(2, 1);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Eight;
        info.icc_profile = Some(std::borrow::Cow::Owned(vec![0x42; 600]));
        let mut out = Vec::new();
        let mut writer = png::Encoder::with_info(&mut out, info)
            .unwrap()
            .write_header()
            .unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        assert!(out.windows(4).any(|w| w == b"iCCP"));
        assert_eq!(build_view(&[&[out]]), expected);
    }

    #[test]
    fn frames_must_be_still_pngs_of_8_bits_or_less() {
        let data: Vec<u8> = [BROWN; 2].iter().flatten().copied().collect();
        let mut animated = Vec::new();
        let mut encoder = png::Encoder::new(&mut animated, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_animated(2, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        assert_eq!(messages(animated), ["`art/00-00.png` is an animated PNG"]);

        let deep = png_with(
            2,
            1,
            png::ColorType::Rgb,
            png::BitDepth::Sixteen,
            &[0; 12],
            |_| {},
        );
        assert_eq!(messages(deep), ["`art/00-00.png` has 16 bits per channel"]);

        assert_eq!(
            errors(b"not a PNG".to_vec())[0].0,
            "`art/00-00.png` is not a valid PNG file"
        );
        let mut cut = frame();
        cut.truncate(cut.len() - 20);
        assert_eq!(messages(cut), ["`art/00-00.png` is not a valid PNG file"]);

        let mut huge = frame();
        huge.resize(MAX_FRAME_LEN + 1, 0);
        assert_eq!(messages(huge), ["`art/00-00.png` is too large for a frame"]);
    }

    #[test]
    fn frame_sizes_are_checked_before_decoding() {
        let grey = |width, height| {
            let data = vec![0; (width * height) as usize];
            png_with(
                width,
                height,
                png::ColorType::Grayscale,
                png::BitDepth::Eight,
                &data,
                |_| {},
            )
        };
        assert!(build_view(&[&[grey(320, 168)]]).is_ok());
        assert!(build_view(&[&[grey(2, 1)]]).is_ok());
        assert_eq!(
            messages(grey(322, 1)),
            ["`art/00-00.png` is 322 × 1 pixels"]
        );
        assert_eq!(
            messages(grey(2, 169)),
            ["`art/00-00.png` is 2 × 169 pixels"]
        );
        assert_eq!(messages(grey(1, 1)), ["`art/00-00.png` is 1 × 1 pixels"]);
        assert_eq!(
            messages(grey(3, 1)),
            ["`art/00-00.png` is 3 pixels wide, an odd number"]
        );
        // A header claiming a huge image is rejected without decoding it.
        let mut lying = grey(2, 1);
        lying[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
        let crc = crc(&lying[12..29]);
        lying[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(messages(lying), ["`art/00-00.png` is 65536 × 65536 pixels"]);
    }

    /// The CRC of a PNG chunk's type and data.
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    crc >> 1 ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn pixels_are_transparent_or_opaque() {
        let half = [0xAA, 0x55, 0x00, 128];
        let found = errors(rgba(&[
            &[BROWN, BROWN, half, half],
            &[half, half, CLEAR, CLEAR],
        ]));
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].0,
            "`art/00-00.png` has pixels that are partly transparent"
        );
        assert_eq!(
            found[0].1[0],
            "the first is at x = 2, y = 0, with alpha 128, and 3 more"
        );
    }

    #[test]
    fn pixels_come_in_identical_pairs() {
        // Transparent pixels match whatever colour they store.
        let other_clear = [1, 2, 3, 0];
        assert!(build_view(&[&[rgba(&[&[CLEAR, other_clear]])]]).is_ok());
        let found = errors(rgba(&[
            &[BROWN, WHITE, BROWN, BROWN],
            &[CLEAR, BROWN, WHITE, WHITE],
            &[WHITE, WHITE, WHITE, CLEAR],
        ]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "`art/00-00.png` has pixel pairs that differ");
        assert_eq!(
            found[0].1[0],
            "the first pair starts at x = 0, y = 0, and 2 more"
        );
        let found = errors(rgba(&[&[WHITE, WHITE, BROWN, WHITE]]));
        assert_eq!(found[0].1[0], "the first pair starts at x = 2, y = 0");
    }

    #[test]
    fn colours_must_be_in_the_palette() {
        let near_black = [1, 1, 0, 255];
        let found = errors(rgba(&[
            &[BROWN, BROWN, near_black, near_black],
            &[near_black, near_black, near_black, near_black],
        ]));
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].0,
            "`art/00-00.png` uses colours that are not in the EGA palette"
        );
        assert_eq!(
            found[0].1[0],
            "#010100 in 6 pixels, the first at x = 2, y = 0"
        );
        // At most four colours are listed.
        let row: Vec<[u8; 4]> = (1..=6).flat_map(|v| [[v, 0, 0, 255]; 2]).collect();
        let found = errors(rgba(&[&row]));
        let notes = &found[0].1;
        assert_eq!(notes[0], "#010000 in 2 pixels, the first at x = 0, y = 0");
        assert_eq!(notes[3], "#040000 in 2 pixels, the first at x = 6, y = 0");
        assert_eq!(notes[4], "and 2 other colours");
        // Pairs and colours are both reported.
        let found = errors(rgba(&[&[near_black, BROWN]]));
        let messages: Vec<_> = found.iter().map(|(m, _)| m.as_str()).collect();
        assert_eq!(
            messages,
            [
                "`art/00-00.png` has pixel pairs that differ",
                "`art/00-00.png` uses colours that are not in the EGA palette"
            ]
        );
    }

    #[test]
    fn a_cel_needs_a_colour_for_transparency() {
        let all: Vec<[u8; 4]> = EGA
            .iter()
            .flat_map(|&[r, g, b]| [[r, g, b, 255]; 2])
            .collect();
        assert_eq!(
            messages(rgba(&[&all])),
            ["`art/00-00.png` uses all 16 colours"]
        );
        assert!(build_view(&[&[rgba(&[&all[2..]])]]).is_ok());
    }

    #[test]
    fn every_bad_frame_is_reported() {
        let bad = rgba(&[&[BROWN, WHITE]]);
        let found: Vec<_> = build_view(&[&[frame(), bad.clone()], &[b"x".to_vec(), bad]])
            .unwrap_err()
            .into_iter()
            .map(|d| d.message)
            .collect();
        assert_eq!(
            found,
            [
                "`art/00-01.png` has pixel pairs that differ",
                "`art/01-00.png` is not a valid PNG file",
                "`art/01-01.png` has pixel pairs that differ",
            ]
        );
    }

    #[test]
    fn unreadable_frames_are_reported() {
        let view = Resource {
            name: "v".to_string(),
            path: "art".to_string(),
            path_span: Span::new(10, 15),
            data: Vec::new(),
            frames: None,
            walk_from: 0,
            used: true,
        };
        let frames = Frames {
            loops: vec![vec!["00-00.png".to_string()]],
            palette: Palette::Strict,
        };
        let (data, found) = build(&view, &frames, &mut Files(HashMap::new()));
        assert!(data.is_none());
        assert_eq!(found[0].message, "cannot read `art/00-00.png`");
        assert_eq!(found[0].label.as_deref(), Some("not found"));
    }

    #[test]
    fn a_view_too_large_names_the_frame_and_goes_on_checking() {
        // Each frame is a cel of 168 rows of 160 single-pixel runs, 27,051
        // bytes, so the third takes the view past the limit.
        let row: Vec<[u8; 4]> = (0..160)
            .flat_map(|x| [[0, 0, if x % 2 == 0 { 0 } else { 0xAA }, 255]; 2])
            .collect();
        let rows: Vec<&[[u8; 4]]> = vec![&row; 168];
        let big = rgba(&rows);
        let bad = rgba(&[&[BROWN, WHITE]]);
        let found = build_view(&[&[big.clone(), big.clone(), big.clone(), bad]]).unwrap_err();
        let messages: Vec<_> = found.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "view `v` is too large for AGI",
                "`art/00-03.png` has pixel pairs that differ"
            ]
        );
        assert_eq!(
            found[0].notes[1].message,
            "`art/00-02.png` takes it past the limit"
        );
    }

    /// Splits a PNG into its signature and chunks, each with its type.
    fn chunks(png: &[u8]) -> Vec<(&[u8], &[u8])> {
        let mut out = vec![(&b"sig"[..], &png[..8])];
        let mut at = 8;
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            out.push((&png[at + 4..at + 8], &png[at..at + 12 + len]));
            at += 12 + len;
        }
        out
    }

    /// A PNG chunk of type `kind` holding `data`.
    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend(kind);
        out.extend(data);
        out.extend(crc(&out[4..]).to_be_bytes());
        out
    }

    #[test]
    fn a_frame_must_end_with_iend() {
        let whole = frame();
        let kinds: Vec<_> = chunks(&whole)
            .iter()
            .map(|(kind, _)| kind.to_vec())
            .collect();
        assert_eq!(kinds.last().unwrap(), b"IEND");
        // The image data is all there; only `IEND` is missing.
        let cut: Vec<u8> = chunks(&whole)
            .into_iter()
            .filter(|(kind, _)| *kind != b"IEND")
            .flat_map(|(_, bytes)| bytes.to_vec())
            .collect();
        assert_eq!(cut.len(), whole.len() - 12);
        assert_eq!(messages(cut), ["`art/00-00.png` is not a valid PNG file"]);
        // So is a damaged `IEND`.
        let mut bad = whole.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        assert_eq!(messages(bad), ["`art/00-00.png` is not a valid PNG file"]);
    }

    #[test]
    fn unused_metadata_is_not_decompressed() {
        // Compressed metadata that inflates to far more than the decoder's
        // allocation limit.
        let bomb = {
            use std::io::Write;
            let mut encoder =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
            encoder.write_all(&vec![0; 4 * DECODER_LIMIT]).unwrap();
            encoder.finish().unwrap()
        };
        let mut iccp = b"profile\0\0".to_vec();
        iccp.extend(&bomb);
        let mut ztxt = b"Comment\0\0".to_vec();
        ztxt.extend(&bomb);
        let mut itxt = b"Comment\0\x01\0\0\0".to_vec();
        itxt.extend(&bomb);
        let brown = Cel {
            width: 1,
            height: 1,
            pixels: vec![Some(6)],
        };
        let expected = Ok(encoded(&[&[brown]]));
        let plain = rgba(&[&[BROWN, BROWN]]);
        for (kind, data) in [(b"iCCP", &iccp), (b"zTXt", &ztxt), (b"iTXt", &itxt)] {
            let mut png = plain.clone();
            // After `IHDR`, before the image data.
            png.splice(33..33, chunk(kind, data));
            assert_eq!(
                build_view(&[&[png]]),
                expected,
                "{}",
                String::from_utf8_lossy(kind)
            );
        }
    }

    #[test]
    fn many_colours_are_counted_quickly() {
        // Every pixel pair a different colour outside the palette.
        let rows: Vec<Vec<[u8; 4]>> = (0..168u32)
            .map(|y| {
                (0..160u32)
                    .flat_map(|x| {
                        let v = y * 160 + x + 1;
                        [[1, (v >> 8) as u8, v as u8, 255]; 2]
                    })
                    .collect()
            })
            .collect();
        let rows: Vec<&[[u8; 4]]> = rows.iter().map(Vec::as_slice).collect();
        let found = errors(rgba(&rows));
        let notes = &found[0].1;
        assert_eq!(notes[0], "#010001 in 2 pixels, the first at x = 0, y = 0");
        assert_eq!(notes[3], "#010004 in 2 pixels, the first at x = 6, y = 0");
        assert_eq!(notes[4], format!("and {} other colours", 160 * 168 - 4));
    }

    /// The view and diagnostics, as messages and notes, from building a
    /// view of one frame with `palette = normalize`.
    /// A diagnostic: whether it is an error, its message and its notes.
    type Found = (bool, String, Vec<String>);

    fn normalized(frame: Vec<u8>) -> (Option<Vec<u8>>, Vec<Found>) {
        let (data, diagnostics) = build_with(&[&[frame]], Palette::Normalize);
        let found = diagnostics
            .into_iter()
            .map(|d| {
                assert_eq!(d.span, Some(Span::new(10, 16)));
                let error = d.is_error();
                let notes = d.notes.into_iter().map(|n| n.message).collect();
                (error, d.message, notes)
            })
            .collect();
        (data, found)
    }

    #[test]
    fn normalize_maps_colours_to_the_nearest_with_a_warning() {
        let near_black = [1, 1, 0, 255];
        let off_brown = [0xA0, 0x50, 0x08, 255];
        let (data, found) = normalized(rgba(&[
            &[near_black, near_black, BROWN, BROWN],
            &[off_brown, off_brown, near_black, near_black],
        ]));
        let expected = Cel {
            width: 2,
            height: 2,
            pixels: vec![Some(0), Some(6), Some(6), Some(0)],
        };
        assert_eq!(data, Some(encoded(&[&[expected]])));
        assert_eq!(
            found,
            [(
                false,
                "`art/00-00.png` has colours that are not in the EGA palette, which were mapped \
                 to the nearest"
                    .to_string(),
                vec![
                    "#010100 in 4 pixels, the first at x = 0, y = 0, became #000000 (black)"
                        .to_string(),
                    "#A05008 in 2 pixels, the first at x = 0, y = 1, became #AA5500 (brown)"
                        .to_string(),
                    "with `palette = normalize`, the nearest is the EGA colour at the smallest \
                     squared distance in RGB, the lower-numbered if two are as near"
                        .to_string(),
                ]
            )]
        );
        // A frame already in the palette gives no warning.
        assert_eq!(normalized(frame()), (Some(encoded(&[&[cel()]])), vec![]));
    }

    #[test]
    fn normalize_breaks_ties_by_the_lower_index() {
        // #000055 is exactly as near black (0) as blue (1). #D4D480 is
        // nearer light grey (7) and #D5D580 nearer yellow (14).
        assert_eq!(nearest([0x00, 0x00, 0x55]), 0);
        assert_eq!(nearest([0x55, 0x55, 0x55]), 8);
        assert_eq!(nearest([0xAA, 0xAA, 0x80]), 7);
        assert_eq!(nearest([0xD4, 0xD4, 0x80]), 7);
        assert_eq!(nearest([0xD5, 0xD5, 0x80]), 14);
        for (index, colour) in EGA.iter().enumerate() {
            assert_eq!(nearest(*colour), index);
        }
        let (data, found) = normalized(rgba(&[&[[0, 0, 0x55, 255]; 2]]));
        let black = Cel {
            width: 1,
            height: 1,
            pixels: vec![Some(0)],
        };
        assert_eq!(data, Some(encoded(&[&[black]])));
        assert_eq!(
            found[0].2[0],
            "#000055 in 2 pixels, the first at x = 0, y = 0, became #000000 (black)"
        );
    }

    #[test]
    fn normalize_relaxes_nothing_but_colours() {
        let near_black = [1, 1, 0, 255];
        let other_black = [2, 0, 1, 255];
        // Two colours that map to the same index still differ as a pair.
        let (data, found) = normalized(rgba(&[&[near_black, other_black]]));
        assert!(data.is_none());
        let messages: Vec<_> = found.iter().map(|(e, m, _)| (*e, m.as_str())).collect();
        assert_eq!(
            messages,
            [(true, "`art/00-00.png` has pixel pairs that differ")]
        );
        // Partial transparency is still an error.
        let (data, found) = normalized(rgba(&[&[[1, 1, 0, 128]; 2]]));
        assert!(data.is_none());
        assert_eq!(
            found[0].1,
            "`art/00-00.png` has pixels that are partly transparent"
        );
        // So is a cel that comes to use all 16 colours.
        let mut all: Vec<[u8; 4]> = EGA[..15]
            .iter()
            .flat_map(|&[r, g, b]| [[r, g, b, 255]; 2])
            .collect();
        all.extend([[0xFE, 0xFE, 0xFE, 255]; 2]);
        let (data, found) = normalized(rgba(&[&all]));
        assert!(data.is_none());
        let messages: Vec<_> = found.iter().map(|(e, m, _)| (*e, m.as_str())).collect();
        assert_eq!(
            messages,
            [
                (
                    false,
                    "`art/00-00.png` has colours that are not in the EGA palette, which were \
                     mapped to the nearest"
                ),
                (true, "`art/00-00.png` uses all 16 colours"),
            ]
        );
    }

    #[test]
    fn normalize_lists_at_most_four_colours() {
        let row: Vec<[u8; 4]> = (1..=6).flat_map(|v| [[v, 0, 0, 255]; 2]).collect();
        let (data, found) = normalized(rgba(&[&row]));
        assert!(data.is_some());
        let notes = &found[0].2;
        assert_eq!(
            notes[0],
            "#010000 in 2 pixels, the first at x = 0, y = 0, became #000000 (black)"
        );
        assert_eq!(notes[4], "and 2 other colours");
    }
}
