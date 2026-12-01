//! Validation of imported AGI picture resources.
//!
//! A picture file holds a raw, uncompressed AGI picture: a stream of drawing
//! commands, `F0` to `FA`, each followed by argument bytes below `F0`, and
//! ended by `FF`. It is checked strictly, following the import contract in
//! `docs/research/agi-resource-import.md`, because Sierra's interpreter's
//! handling of malformed pictures is undocumented. Valid files are packaged
//! unchanged.

use crate::diagnostic::Diagnostic;
use crate::game::Resource;

/// The largest x coordinate.
const MAX_X: u8 = 159;
/// The largest y coordinate.
const MAX_Y: u8 = 167;
use super::MAX_RESOURCE_LEN as MAX_LEN;

/// A problem found at a byte offset in a picture.
#[derive(Debug, PartialEq, Eq)]
pub struct Invalid {
    pub offset: usize,
    pub message: String,
}

impl Invalid {
    fn new(offset: usize, message: impl Into<String>) -> Self {
        Invalid {
            offset,
            message: message.into(),
        }
    }
}

/// Checks that a picture file is a valid AGI picture that fits in a
/// resource, reporting problems at the file's path.
///
/// The size is checked first, so that a large file is never scanned. The
/// file may have been read only up to just past [`MAX_LEN`].
pub fn check(picture: &Resource) -> Result<(), Diagnostic> {
    if picture.data.len() > MAX_LEN {
        return Err(Diagnostic::error(format!(
            "`{}` is too large for an AGI picture",
            picture.path
        ))
        .with_span(picture.path_span)
        .with_note(format!(
            "the file is larger than {MAX_LEN} bytes, the largest AGI resource"
        )));
    }
    let invalid = |note: String| {
        Diagnostic::error(format!("`{}` is not a valid AGI picture", picture.path))
            .with_span(picture.path_span)
            .with_note(note)
    };
    if let Err(error) = validate(&picture.data) {
        let mut diagnostic = invalid(format!(
            "at byte offset {} (0x{:X}): {}",
            error.offset, error.offset, error.message
        ));
        if let Some(format) = other_format(&picture.data) {
            diagnostic = diagnostic.with_note(format);
        }
        return Err(diagnostic);
    }
    Ok(())
}

/// Validates a raw AGI picture.
pub fn validate(data: &[u8]) -> Result<(), Invalid> {
    // Whether the pen draws a splatter pattern, which gives each plot an
    // extra pattern byte. Every picture starts with a solid pen.
    let mut splatter = false;
    let mut i = 0;
    loop {
        let Some(&command) = data.get(i) else {
            return Err(Invalid::new(i, "the picture has no end marker (`FF`)"));
        };
        match command {
            0xFF => {
                return match data.len() - (i + 1) {
                    0 => Ok(()),
                    extra => Err(Invalid::new(
                        i + 1,
                        format!(
                            "{extra} byte{} after the end marker (`FF`)",
                            if extra == 1 { "" } else { "s" }
                        ),
                    )),
                };
            }
            0xF0..=0xFA => {}
            0xFB..=0xFE => {
                return Err(Invalid::new(
                    i,
                    format!("unknown drawing command `{command:02X}`"),
                ));
            }
            _ => {
                return Err(Invalid::new(
                    i,
                    format!("expected a drawing command, found `{command:02X}`"),
                ));
            }
        }
        let start = i + 1;
        let len = data[start..].iter().take_while(|&&b| b < 0xF0).count();
        let args = Args {
            data: &data[start..start + len],
            start,
            command,
        };
        match command {
            // Change the visual or priority colour.
            0xF0 | 0xF2 => {
                let colour = args.single()?;
                if colour > 15 {
                    return Err(Invalid::new(
                        start,
                        format!("colour {colour} is out of range (0 to 15)"),
                    ));
                }
            }
            // Disable visual or priority drawing.
            0xF1 | 0xF3 => args.none()?,
            // Corner lines: a start point, then alternating coordinates,
            // starting with y for `F4` and with x for `F5`.
            0xF4 | 0xF5 => {
                if !args.data.is_empty() {
                    args.point(0)?;
                    let y_first = command == 0xF4;
                    for k in 2..args.data.len() {
                        let is_y = (k - 2).is_multiple_of(2) == y_first;
                        args.coordinate(k, is_y)?;
                    }
                }
            }
            // Absolute lines and fills: points.
            0xF6 | 0xF8 => {
                args.groups(2)?;
                for k in (0..args.data.len()).step_by(2) {
                    args.point(k)?;
                }
            }
            // Relative line: a start point, then displacements.
            0xF7 => {
                if !args.data.is_empty() {
                    args.point(0)?;
                    let (mut x, mut y) = (i16::from(args.data[0]), i16::from(args.data[1]));
                    for (k, &step) in args.data.iter().enumerate().skip(2) {
                        let magnitude = |bits: u8| i16::from(bits & 7);
                        let dx = magnitude(step >> 4);
                        let dy = magnitude(step);
                        x += if step & 0x80 != 0 { -dx } else { dx };
                        y += if step & 0x08 != 0 { -dy } else { dy };
                        if !(0..=i16::from(MAX_X)).contains(&x)
                            || !(0..=i16::from(MAX_Y)).contains(&y)
                        {
                            return Err(Invalid::new(
                                start + k,
                                format!(
                                    "relative line moves to ({x}, {y}), outside the picture \
                                     (0 to {MAX_X}, 0 to {MAX_Y})"
                                ),
                            ));
                        }
                    }
                }
            }
            // Pen size and style.
            0xF9 => {
                let pen = args.single()?;
                if pen & !0x37 != 0 {
                    return Err(Invalid::new(
                        start,
                        format!("pen setting `{pen:02X}` has undefined bits set"),
                    ));
                }
                splatter = pen & 0x20 != 0;
            }
            // Plot with the pen: points, each after a pattern byte when the
            // pen is a splatter.
            0xFA => {
                let size = if splatter { 3 } else { 2 };
                args.groups(size)?;
                for k in (0..args.data.len()).step_by(size) {
                    args.point(k + size - 2)?;
                }
            }
            _ => unreachable!("command checked above"),
        }
        i = start + len;
    }
}

/// The argument bytes of one command.
struct Args<'a> {
    data: &'a [u8],
    /// The offset of the first argument in the picture.
    start: usize,
    command: u8,
}

impl Args<'_> {
    fn none(&self) -> Result<(), Invalid> {
        match self.data.first() {
            None => Ok(()),
            Some(_) => Err(Invalid::new(
                self.start,
                format!("command `{:02X}` takes no arguments", self.command),
            )),
        }
    }

    fn single(&self) -> Result<u8, Invalid> {
        match self.data {
            [value] => Ok(*value),
            [] => Err(Invalid::new(
                self.start,
                format!("command `{:02X}` is missing its argument", self.command),
            )),
            [_, ..] => Err(Invalid::new(
                self.start + 1,
                format!("command `{:02X}` takes one argument", self.command),
            )),
        }
    }

    /// Checks that the arguments form complete groups of `size` bytes.
    fn groups(&self, size: usize) -> Result<(), Invalid> {
        match self.data.len() % size {
            0 => Ok(()),
            partial => Err(Invalid::new(
                self.start + self.data.len() - partial,
                format!(
                    "command `{:02X}` ends with an incomplete group of arguments",
                    self.command
                ),
            )),
        }
    }

    /// Checks the point whose x coordinate is argument `k`.
    fn point(&self, k: usize) -> Result<(), Invalid> {
        if k + 1 >= self.data.len() {
            return Err(Invalid::new(
                self.start + k,
                format!(
                    "command `{:02X}` ends with an incomplete point",
                    self.command
                ),
            ));
        }
        self.coordinate(k, false)?;
        self.coordinate(k + 1, true)
    }

    fn coordinate(&self, k: usize, is_y: bool) -> Result<(), Invalid> {
        let value = self.data[k];
        let (axis, max) = if is_y { ("y", MAX_Y) } else { ("x", MAX_X) };
        if value > max {
            return Err(Invalid::new(
                self.start + k,
                format!("{axis} coordinate {value} is out of range (0 to {max})"),
            ));
        }
        Ok(())
    }
}

const RAW_EXPORT: &str = "use a raw picture export, such as WinAGI's `.agp` files or \
                          AGI Studio's `PICTURE.NNN` files";

/// Identifies a file that is not a valid raw picture but is recognisably in
/// a related format, explaining how to get a raw export instead. Only
/// called once native validation has failed.
fn other_format(data: &[u8]) -> Option<String> {
    if let [0x12, 0x34, _, low, high, rest @ ..] = data
        && usize::from(u16::from_le_bytes([*low, *high])) == rest.len()
    {
        return Some(format!(
            "the file starts with a 5-byte `VOL` resource header, as AGDS writes; \
             remove the header or {RAW_EXPORT}"
        ));
    }
    let text = data.trim_ascii();
    if text.starts_with(b"{") && text.ends_with(b"}") {
        return Some(format!(
            "the file looks like JSON, such as an Agikit 0.8 picture; {RAW_EXPORT}"
        ));
    }
    if unpack_agi3(data).is_some_and(|unpacked| validate(&unpacked).is_ok()) {
        return Some(format!(
            "the file looks like an AGI 3 picture with packed colour numbers; \
             {RAW_EXPORT}, which unpack them"
        ));
    }
    None
}

/// Unpacks an AGI 3 picture whose `F0` and `F2` colour arguments are stored
/// as single nibbles, shifting the rest of the stream by half a byte.
/// Returns `None` unless the stream ends with `FF` in its last byte.
fn unpack_agi3(data: &[u8]) -> Option<Vec<u8>> {
    let nibble = |n: usize| {
        let byte = data[n / 2];
        if n.is_multiple_of(2) {
            byte >> 4
        } else {
            byte & 0x0F
        }
    };
    let total = data.len() * 2;
    let mut n = 0;
    let mut out = Vec::new();
    while n + 2 <= total {
        let byte = (nibble(n) << 4) | nibble(n + 1);
        n += 2;
        out.push(byte);
        match byte {
            0xFF => return (total - n <= 1).then_some(out),
            0xF0 | 0xF2 if n < total => {
                out.push(nibble(n));
                n += 1;
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Span;

    fn error(data: &[u8]) -> (usize, String) {
        let error = validate(data).unwrap_err();
        (error.offset, error.message)
    }

    #[test]
    fn valid_pictures() {
        let pictures: &[&[u8]] = &[
            &[0xFF],
            // Visual and priority colours, and disabling them.
            &[0xF0, 15, 0xF2, 4, 0xF1, 0xF3, 0xFF],
            // Corner lines, absolute and relative lines, fills.
            &[0xF4, 0, 0, 167, 159, 0, 0xFF],
            &[0xF5, 159, 167, 0, 0, 0xFF],
            &[0xF6, 0, 0, 159, 167, 10, 20, 0xFF],
            &[0xF7, 10, 10, 0x77, 0xF7, 10, 10, 0xEF, 0xFF],
            &[0xF8, 1, 1, 159, 167, 0xFF],
            // Commands with no points do nothing.
            &[0xF4, 0xF5, 0xF6, 0xF7, 0xF8, 0xFA, 0xFF],
            // A solid pen plots points; a splatter pen adds a pattern byte.
            &[
                0xF9, 0x17, 0xFA, 159, 167, 0xF9, 0x20, 0xFA, 0xEF, 1, 2, 0xFF,
            ],
        ];
        for picture in pictures {
            assert_eq!(validate(picture), Ok(()), "{picture:02X?}");
        }
    }

    #[test]
    fn structure_errors() {
        let cases: &[(&[u8], usize, &str)] = &[
            (&[], 0, "the picture has no end marker (`FF`)"),
            (&[0xF0, 1], 2, "the picture has no end marker (`FF`)"),
            (&[0xFF, 0], 1, "1 byte after the end marker (`FF`)"),
            (
                &[0xFF, 0xFF, 0xFF],
                1,
                "2 bytes after the end marker (`FF`)",
            ),
            (&[0x01, 0xFF], 0, "expected a drawing command, found `01`"),
            (&[0xF0, 1, 0xFB, 0xFF], 2, "unknown drawing command `FB`"),
            (&[0xFE, 0xFF], 0, "unknown drawing command `FE`"),
        ];
        for &(data, offset, message) in cases {
            assert_eq!(error(data), (offset, message.to_string()), "{data:02X?}");
        }
    }

    #[test]
    fn argument_errors() {
        let cases: &[(&[u8], usize, &str)] = &[
            (&[0xF0, 0xFF], 1, "command `F0` is missing its argument"),
            (&[0xF2, 1, 2, 0xFF], 2, "command `F2` takes one argument"),
            (&[0xF0, 16, 0xFF], 1, "colour 16 is out of range (0 to 15)"),
            (&[0xF1, 0, 0xFF], 1, "command `F1` takes no arguments"),
            (&[0xF3, 0, 0xFF], 1, "command `F3` takes no arguments"),
            (
                &[0xF9, 0x08, 0xFF],
                1,
                "pen setting `08` has undefined bits set",
            ),
            (
                &[0xF9, 0x40, 0xFF],
                1,
                "pen setting `40` has undefined bits set",
            ),
            (
                &[0xF6, 1, 2, 3, 0xFF],
                3,
                "command `F6` ends with an incomplete group of arguments",
            ),
            (
                &[0xF8, 1, 0xFF],
                1,
                "command `F8` ends with an incomplete group of arguments",
            ),
            (
                &[0xF4, 1, 0xFF],
                1,
                "command `F4` ends with an incomplete point",
            ),
            (
                &[0xF7, 1, 0xFF],
                1,
                "command `F7` ends with an incomplete point",
            ),
            // A splatter pen needs a pattern byte before each point.
            (
                &[0xF9, 0x20, 0xFA, 1, 2, 0xFF],
                3,
                "command `FA` ends with an incomplete group of arguments",
            ),
        ];
        for &(data, offset, message) in cases {
            assert_eq!(error(data), (offset, message.to_string()), "{data:02X?}");
        }
    }

    #[test]
    fn coordinate_errors() {
        let x = "x coordinate 160 is out of range (0 to 159)";
        let y = "y coordinate 168 is out of range (0 to 167)";
        let cases: &[(&[u8], usize, &str)] = &[
            (&[0xF6, 160, 0, 0xFF], 1, x),
            (&[0xF6, 0, 0, 0, 168, 0xFF], 4, y),
            (&[0xF8, 0, 168, 0xFF], 2, y),
            (&[0xFA, 160, 0, 0xFF], 1, x),
            // The pattern byte of a splatter plot is not a coordinate.
            (&[0xF9, 0x20, 0xFA, 0xE0, 160, 0, 0xFF], 4, x),
            // F4 alternates y, x after its start point; F5 x, y.
            (&[0xF4, 0, 0, 168, 0xFF], 3, y),
            (&[0xF4, 0, 0, 167, 160, 0xFF], 4, x),
            (&[0xF5, 0, 0, 160, 0xFF], 3, x),
            (&[0xF5, 0, 0, 159, 168, 0xFF], 4, y),
        ];
        for &(data, offset, message) in cases {
            assert_eq!(error(data), (offset, message.to_string()), "{data:02X?}");
        }
    }

    #[test]
    fn relative_line_end_points_stay_inside() {
        // +7 in x from 153 reaches 160; -7 in y from 6 reaches -1.
        assert_eq!(
            error(&[0xF7, 153, 10, 0x70, 0xFF]),
            (
                3,
                "relative line moves to (160, 10), outside the picture (0 to 159, 0 to 167)"
                    .to_string()
            )
        );
        assert_eq!(error(&[0xF7, 10, 6, 0x0F, 0xFF]).0, 3);
        // Each step is checked, even if a later one returns inside.
        assert_eq!(error(&[0xF7, 0, 0, 0x90, 0x10, 0xFF]).0, 3);
        assert_eq!(validate(&[0xF7, 152, 160, 0x77, 0xFF]), Ok(()));
    }

    fn picture(data: &[u8]) -> Resource {
        Resource {
            name: "p".to_string(),
            path: "p.agp".to_string(),
            path_span: Span::new(10, 17),
            data: data.to_vec(),
            used: true,
        }
    }

    fn notes(data: &[u8]) -> Vec<String> {
        let diagnostic = check(&picture(data)).unwrap_err();
        assert_eq!(diagnostic.message, "`p.agp` is not a valid AGI picture");
        assert_eq!(diagnostic.span, Some(Span::new(10, 17)));
        diagnostic.notes.into_iter().map(|n| n.message).collect()
    }

    #[test]
    fn diagnostics_give_the_offset() {
        assert_eq!(
            notes(&[0xF0, 1, 0xFB, 0xFF]),
            ["at byte offset 2 (0x2): unknown drawing command `FB`"]
        );
        assert_eq!(check(&picture(&[0xF0, 1, 0xFF])), Ok(()));
    }

    #[test]
    fn too_large() {
        let mut data = vec![0xF6];
        while data.len() < MAX_LEN {
            data.extend([0, 0]);
        }
        data.push(0xFF);
        assert_eq!(validate(&data), Ok(()));
        let diagnostic = check(&picture(&data)).unwrap_err();
        assert_eq!(
            diagnostic.message,
            "`p.agp` is too large for an AGI picture"
        );
        // Size comes first: a large file that is not a picture at all is
        // reported as too large, without being scanned.
        let diagnostic = check(&picture(&vec![0x12; MAX_LEN + 1])).unwrap_err();
        assert_eq!(
            diagnostic.message,
            "`p.agp` is too large for an AGI picture"
        );
        assert_eq!(diagnostic.notes.len(), 1);
    }

    #[test]
    fn identifies_a_vol_header() {
        let found = notes(&[0x12, 0x34, 0, 3, 0, 0xF0, 1, 0xFF]);
        assert!(
            found[1].contains("5-byte `VOL` resource header"),
            "{found:?}"
        );
        // A length that does not match is not identified.
        assert_eq!(notes(&[0x12, 0x34, 0, 4, 0, 0xF0, 1, 0xFF]).len(), 1);
    }

    #[test]
    fn identifies_json() {
        let found = notes(b" {\"commands\": []}\n");
        assert!(found[1].contains("looks like JSON"), "{found:?}");
        assert_eq!(notes(b"{\"commands\"").len(), 1);
    }

    #[test]
    fn identifies_packed_agi3_pictures() {
        // F0 1 F6 0 0 1 1 FF, with the colour packed into a nibble: every
        // byte after it is shifted by half a byte.
        let packed = [0xF0, 0x1F, 0x60, 0x00, 0x00, 0x10, 0x1F, 0xF0];
        assert_eq!(
            unpack_agi3(&packed),
            Some(vec![0xF0, 1, 0xF6, 0, 0, 1, 1, 0xFF])
        );
        let found = notes(&packed);
        assert!(found[1].contains("AGI 3 picture"), "{found:?}");
        // Packed data that does not form a valid picture is not identified.
        assert_eq!(notes(&[0xF0, 0x1F, 0x60, 0x00]).len(), 1);
    }
}
