//! Validation of imported AGI view resources.
//!
//! A view file holds a raw, uncompressed AGI view. Its 5-byte header gives
//! two bytes the interpreter does not use, the number of loops and the
//! offset of an optional description, and is followed by the offsets of the
//! loops. Each loop is a cel count and the offsets of its cels, relative to
//! the loop. Each cel is a width, a height, a byte holding its transparent
//! colour (bits 0–3), a source loop number (bits 4–6) and a mirror flag
//! (bit 7), then run-length-encoded rows: each byte is a colour (high
//! nibble) and a count of 1 to 15 pixels (low nibble), and `00` ends a row.
//! A row may leave out trailing transparent pixels. The description is text
//! ended by `00`. All offsets are 16-bit, little-endian, from the start of
//! the view.
//!
//! The view is checked strictly, following the import contract in
//! `docs/research/agi-resource-import.md`. The header, the cel tables of the
//! loops, the cels and the description are separate structures: they must
//! not overlap, though two loops may share a cel table and two cel tables
//! may share a cel. Each cel may use the bytes up to the start of the next
//! structure, or the end of the file.
//!
//! ## Mirrored cels
//!
//! Two loops can share their cels, with the cels flagged as mirrored: one
//! loop shows them as stored, the other flipped. Sierra's interpreter flips
//! a mirrored cel in place when it is shown in a loop other than its source
//! loop, then records that loop as the source. The flipped data must fit in
//! the bytes the cel already occupies, or the interpreter overwrites
//! whatever follows. [`flip`] models the flip routine recovered from an
//! older Sierra interpreter (`MirrorCell` in `CMOBJSBR.ASM`); 2.936 has not
//! yet been shown to behave the same. Each cel shared by more than one loop
//! is flipped repeatedly, as the interpreter would when the player turns
//! back and forth, until an encoding repeats. Every flipped encoding must
//! fit both in the cel's storage and in the 2,048-byte buffer the routine
//! builds it in. The older interpreter keeps only 2 bits of the source loop
//! number, so mirrored cels are provisionally limited to loops 0 to 3.

use std::collections::{BTreeMap, BTreeSet, HashSet};

pub mod encode;
pub mod frames;

use super::{Invalid, vol_header};
use crate::diagnostic::Diagnostic;
use crate::game::Resource;

/// The widest cel, the width of the screen.
const MAX_WIDTH: u8 = 160;
/// The tallest cel, the height of the picture area.
const MAX_HEIGHT: u8 = 168;
/// The size of the fixed part of the view header.
const HEADER_LEN: usize = 5;
/// The size of a cel's header: width, height and flags.
const CEL_HEADER_LEN: usize = 3;
/// The mirror flag in a cel's flags byte.
const MIRRORED: u8 = 0x80;
/// The size of the buffer Sierra's flip routine builds a flipped cel in.
const FLIP_BUFFER_LEN: usize = 2048;
/// The highest loop that may show a mirrored cel, until 2.936's handling
/// of higher loop numbers is known.
const MAX_MIRROR_LOOP: usize = 3;

/// Bounds on the simulation of mirrored cels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most flips simulated for one cel.
    pub flips_per_cel: usize,
    /// The most flips simulated for the whole view.
    pub flips_per_view: usize,
}

/// The limits used when compiling. Each flip of a valid cel restores, or
/// settles into, a repeating encoding within a few flips; these leave a
/// wide margin.
pub const LIMITS: Limits = Limits {
    flips_per_cel: 16,
    flips_per_view: 4096,
};

/// What lowering needs to know about a valid view, found while checking it
/// so that it need not be validated again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The width and height of cel 0 of loop 0: the cel an object is first
    /// drawn with.
    pub first_cel: (u8, u8),
    /// The number of loops.
    pub loops: u8,
    /// The narrowest and widest cels of each walking loop, the loops chosen
    /// from an object's direction as it walks (see
    /// [`walking_loops`]), or `None` past the last. Loop 0 is always one,
    /// and is the only one ever shown as an object walks right.
    pub walking_widths: [Option<(u8, u8)>; 4],
    /// The width of the widest cel of loop 0, and the height of the
    /// tallest, which an object cycling through loop 0 may show.
    pub loop_0_size: (u8, u8),
    /// The same for every walking loop, which an object that walks may show.
    pub walking_size: (u8, u8),
    /// The number of cels in loop 0.
    pub loop_0_cels: u8,
    /// Whether `ego`, showing the view, can turn to a loop with another
    /// number of cels as it walks. A view of one loop never turns.
    pub turns_unevenly: bool,
    /// The widest cel of any loop, and the tallest: the first in loop and
    /// cel order if several are as wide or as tall.
    pub widest: Largest,
    pub tallest: Largest,
}

/// A cel that is at least as wide, or as tall, as any other in its view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Largest {
    /// Its width or height.
    pub pixels: u8,
    pub lp: u8,
    pub cel: u8,
}

/// Checks that a view file is a valid AGI view that fits in a resource,
/// reporting problems at the file's path.
pub fn check(view: &Resource) -> Result<Checked, Diagnostic> {
    super::check_import(view, "view", validate, other_format)?;
    Ok(Checked {
        first_cel: first_cel_size(&view.data),
        loops: view.data[2],
        walking_widths: walking_widths(&view.data),
        loop_0_size: size_of_loops(&view.data, 1),
        walking_size: size_of_loops(&view.data, walking_loops(view.data[2])),
        loop_0_cels: loop_0_cels(&view.data),
        turns_unevenly: turns_unevenly(&view.data),
        widest: largest(&view.data, 0),
        tallest: largest(&view.data, 1),
    })
}

/// Validates a raw AGI view with the usual [`LIMITS`].
pub fn validate(data: &[u8]) -> Result<(), Invalid> {
    validate_with(data, LIMITS)
}

/// A structure within a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The fixed header and the table of loop offsets.
    Header,
    /// The cel table of a loop, named by the first loop that uses it.
    Loop(usize),
    /// A cel, named by the first loop and position that refer to it.
    Cel {
        lp: usize,
        cel: usize,
    },
    Description,
}

impl Part {
    fn describe(self) -> String {
        match self {
            Part::Header => "the view header".to_string(),
            Part::Loop(lp) => format!("the cel table of loop {lp}"),
            Part::Cel { lp, cel } => format!("cel {cel} of loop {lp}"),
            Part::Description => "the view description".to_string(),
        }
    }

    fn same_kind(self, other: Part) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

/// Records that `part` starts at `start`. Two structures of the same kind
/// may share a start, and are then one structure; different kinds may not.
fn add(starts: &mut BTreeMap<usize, Part>, start: usize, part: Part) -> Result<(), Invalid> {
    match starts.get(&start) {
        Some(&existing) if existing.same_kind(part) => Ok(()),
        Some(&existing) => Err(Invalid::new(
            start,
            format!(
                "{} starts at the same offset as {}",
                part.describe(),
                existing.describe()
            ),
        )),
        None => {
            starts.insert(start, part);
            Ok(())
        }
    }
}

/// A decoded cel.
struct Cel {
    part: Part,
    start: usize,
    width: u8,
    height: u8,
    flags: u8,
    /// The end of its encoded rows.
    end: usize,
    /// The end of the bytes it may use: the next structure's start.
    storage_end: usize,
}

/// The width and height of cel 0 of loop 0 of a valid view.
fn first_cel_size(data: &[u8]) -> (u8, u8) {
    let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    let first_loop = word(HEADER_LEN);
    let cel = first_loop + word(first_loop + 1);
    (data[cel], data[cel + 1])
}

/// The number of walking loops in a view of `loops` loops: those chosen
/// from `ego`'s direction as it walks. The interpreter chooses among loops
/// 0 and 1 of two or three, and all four of four (`twoLoop` and `fourLoop`
/// in Sierra's `ANIMATE.C`). Interpreters differ on a view of five or more,
/// so the main logic chooses among its first four, as if it had four. The
/// loop of a view of one never changes.
pub fn walking_loops(loops: u8) -> usize {
    match loops {
        2 | 3 => 2,
        4.. => 4,
        _ => 1,
    }
}

/// The narrowest and widest cels of each walking loop of a valid view.
fn walking_widths(data: &[u8]) -> [Option<(u8, u8)>; 4] {
    let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    let mut found = [None; 4];
    for (lp, widths) in found.iter_mut().enumerate().take(walking_loops(data[2])) {
        let start = word(HEADER_LEN + 2 * lp);
        let cels = (0..usize::from(data[start])).map(|cel| data[start + word(start + 1 + 2 * cel)]);
        let narrowest = cels.clone().min().expect("a valid loop has cels");
        *widths = Some((narrowest, cels.max().expect("a valid loop has cels")));
    }
    found
}

/// Whether the loops of a valid view that turns have different numbers of
/// cels. Loop 2 of a view of three counts, though walking never chooses it:
/// `ego` may show it, given the view while showing loop 2 of another, and
/// turn from it. The loops past the fourth do not: they are never chosen,
/// and special animations may have any number of cels.
fn turns_unevenly(data: &[u8]) -> bool {
    let cels = |lp: usize| {
        let at = HEADER_LEN + 2 * lp;
        data[usize::from(u16::from_le_bytes([data[at], data[at + 1]]))]
    };
    (1..usize::from(data[2]).min(4)).any(|lp| cels(lp) != cels(0))
}

/// The width of the widest cel of the first `loops` loops of a valid view,
/// and the height of the tallest.
fn size_of_loops(data: &[u8], loops: usize) -> (u8, u8) {
    let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    (0..loops)
        .map(|lp| word(HEADER_LEN + 2 * lp))
        .flat_map(|start| {
            (0..usize::from(data[start])).map(move |cel| start + word(start + 1 + 2 * cel))
        })
        .fold((0, 0), |(width, height), cel| {
            (width.max(data[cel]), height.max(data[cel + 1]))
        })
}

/// The first cel, in loop and cel order, of a valid view whose width, if
/// `dimension` is 0, or height, if it is 1, is the largest.
fn largest(data: &[u8], dimension: usize) -> Largest {
    let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    let mut found = Largest {
        pixels: 0,
        lp: 0,
        cel: 0,
    };
    for lp in 0..data[2] {
        let start = word(HEADER_LEN + 2 * usize::from(lp));
        for cel in 0..data[start] {
            let pixels = data[start + word(start + 1 + 2 * usize::from(cel)) + dimension];
            if pixels > found.pixels {
                found = Largest { pixels, lp, cel };
            }
        }
    }
    found
}

/// The number of cels in loop 0 of a valid view.
fn loop_0_cels(data: &[u8]) -> u8 {
    let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    data[word(HEADER_LEN)]
}

/// Validates a raw AGI view, simulating mirrored cels within `limits`.
pub fn validate_with(data: &[u8], limits: Limits) -> Result<(), Invalid> {
    let len = data.len();
    if len < HEADER_LEN {
        return Err(Invalid::new(
            len,
            format!("the view header is cut short; it needs {HEADER_LEN} bytes"),
        ));
    }
    let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    let loops = usize::from(data[2]);
    if loops == 0 {
        return Err(Invalid::new(2, "the view has no loops"));
    }
    let header_end = HEADER_LEN + 2 * loops;
    if header_end > len {
        return Err(Invalid::new(
            len,
            format!("the offsets of the {loops} loops run past the end of the file"),
        ));
    }

    // Find where every structure starts before decoding any cel, so that
    // each cel's storage ends at the next structure.
    let mut starts = BTreeMap::new();
    add(&mut starts, 0, Part::Header)?;
    let loop_starts: Vec<usize> = (0..loops).map(|lp| word(HEADER_LEN + 2 * lp)).collect();
    // The loops that show each cel, by the cel's start.
    let mut users: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (lp, &start) in loop_starts.iter().enumerate() {
        if let Some(problem) = misplaced(start, header_end, len) {
            return Err(Invalid::new(
                HEADER_LEN + 2 * lp,
                format!("loop {lp} starts at offset {start}, {problem}"),
            ));
        }
        add(&mut starts, start, Part::Loop(lp))?;
        let count = usize::from(data[start]);
        if count == 0 {
            return Err(Invalid::new(start, format!("loop {lp} has no cels")));
        }
        if start + 1 + 2 * count > len {
            return Err(Invalid::new(
                start,
                format!("the cel table of loop {lp} runs past the end of the file"),
            ));
        }
        for cel in 0..count {
            let entry = start + 1 + 2 * cel;
            let cel_start = start + word(entry);
            if let Some(problem) = misplaced(cel_start, header_end, len) {
                return Err(Invalid::new(
                    entry,
                    format!("cel {cel} of loop {lp} starts at offset {cel_start}, {problem}"),
                ));
            }
            add(&mut starts, cel_start, Part::Cel { lp, cel })?;
            users.entry(cel_start).or_default().insert(lp);
        }
    }
    let description = word(3);
    if description != 0 {
        if let Some(problem) = misplaced(description, header_end, len) {
            return Err(Invalid::new(
                3,
                format!("the view description starts at offset {description}, {problem}"),
            ));
        }
        add(&mut starts, description, Part::Description)?;
    }

    // Check each structure's extent against the next one's start, decoding
    // cels within their storage.
    let starts: Vec<(usize, Part)> = starts.into_iter().collect();
    let mut decoded = Vec::new();
    for (i, &(start, part)) in starts.iter().enumerate() {
        let next = starts.get(i + 1).copied();
        let limit = next.map_or(len, |(next_start, _)| next_start);
        let overlap = |end: usize| match next {
            Some((next_start, next_part)) if end > next_start => Err(Invalid::new(
                next_start,
                format!("{} overlaps {}", part.describe(), next_part.describe()),
            )),
            _ => Ok(()),
        };
        match part {
            Part::Header => overlap(header_end)?,
            Part::Loop(_) => overlap(start + 1 + 2 * usize::from(data[start]))?,
            Part::Description => {
                let Some(nul) = data[start..].iter().position(|&b| b == 0) else {
                    return Err(Invalid::new(
                        start,
                        "the view description is not ended by a `00` byte",
                    ));
                };
                overlap(start + nul + 1)?;
            }
            Part::Cel { .. } => decoded.push(decode(data, start, part, limit, next)?),
        }
    }

    let mut flips = 0;
    for cel in &decoded {
        if cel.flags & MIRRORED != 0 {
            mirrored(
                data,
                cel,
                &loop_starts,
                &users[&cel.start],
                limits,
                &mut flips,
            )?;
        }
    }
    Ok(())
}

/// Describes why a structure cannot start at `start`, in a view of `len`
/// bytes whose header ends at `header_end`. Other overlaps are found once
/// every structure's start is known.
fn misplaced(start: usize, header_end: usize, len: usize) -> Option<&'static str> {
    if start < header_end {
        Some("inside the view header")
    } else if start >= len {
        Some("past the end of the file")
    } else {
        None
    }
}

/// Decodes the cel at `start`, which may use the bytes up to `limit`, where
/// `next` starts.
fn decode(
    data: &[u8],
    start: usize,
    part: Part,
    limit: usize,
    next: Option<(usize, Part)>,
) -> Result<Cel, Invalid> {
    let name = part.describe();
    let cut_short = |at: usize| {
        Invalid::new(
            at,
            match next {
                Some((_, next_part)) => format!("{name} runs into {}", next_part.describe()),
                None => format!("{name} runs past the end of the file"),
            },
        )
    };
    if start + CEL_HEADER_LEN > limit {
        return Err(cut_short(limit));
    }
    let (width, height, flags) = (data[start], data[start + 1], data[start + 2]);
    if !(1..=MAX_WIDTH).contains(&width) {
        return Err(Invalid::new(
            start,
            format!("{name} is {width} pixels wide; cels are 1 to {MAX_WIDTH} pixels wide"),
        ));
    }
    if !(1..=MAX_HEIGHT).contains(&height) {
        return Err(Invalid::new(
            start + 1,
            format!("{name} is {height} pixels high; cels are 1 to {MAX_HEIGHT} pixels high"),
        ));
    }
    let mut at = start + CEL_HEADER_LEN;
    for row in 0..height {
        let mut pixels = 0;
        loop {
            if at >= limit {
                return Err(cut_short(at));
            }
            let run = data[at];
            if run == 0 {
                break;
            }
            let count = run & 0x0F;
            if count == 0 {
                return Err(Invalid::new(
                    at,
                    format!("{name} has a run of no pixels (`{run:02X}`)"),
                ));
            }
            pixels += usize::from(count);
            if pixels > usize::from(width) {
                return Err(Invalid::new(
                    at,
                    format!("row {row} of {name} is wider than the cel's {width} pixels"),
                ));
            }
            at += 1;
        }
        at += 1;
    }
    Ok(Cel {
        part,
        start,
        width,
        height,
        flags,
        end: at,
        storage_end: limit,
    })
}

/// Checks a mirrored cel shown in the loops `users`, whose cel tables start
/// at `loop_starts`: its source loop must be one of them, and every flip the
/// interpreter can make must fit.
///
/// The interpreter keeps a mirrored cel's rows and the number of the loop
/// they are currently oriented for, and flips the rows when the cel is drawn
/// in another loop. The cel may be shown in at most two loops, its source
/// loop and one other, sharing one cel table, so every flip toggles the
/// stored loop between the two: after `k` flips the rows are the original
/// rows flipped `k` times, and the stored loop is the source loop exactly
/// when `k` is even. Which loops a game draws decides only how
/// far along this one sequence the cel gets, never which flip comes next,
/// and reloading the view starts it again. `flip` depends only on the rows
/// and on the cel's width, height and transparent colour, which never
/// change, so once an encoding repeats, the encodings that follow repeat
/// ones already checked. The stored loop adds nothing to the state that is
/// tracked, as it follows from the number of flips, and each flip mirrors
/// the cel's pixels, so the source loop always shows the cel as stored and
/// the other loop always shows it mirrored. With a third loop the stored
/// loop would no longer follow from the number of flips, and drawing loops
/// 0, 1, 2 and 0 again would flip the cel three times and show loop 0
/// mirrored, which is why that is rejected.
fn mirrored(
    data: &[u8],
    cel: &Cel,
    loop_starts: &[usize],
    users: &BTreeSet<usize>,
    limits: Limits,
    flips: &mut usize,
) -> Result<(), Invalid> {
    let name = cel.part.describe();
    let flags_at = cel.start + 2;
    let loops = loop_starts.len();
    let source = usize::from((cel.flags >> 4) & 0x07);
    if source >= loops {
        return Err(Invalid::new(
            flags_at,
            format!(
                "{name} is mirrored from loop {source}, but the view has only {loops} loop{}",
                if loops == 1 { "" } else { "s" }
            ),
        ));
    }
    if !users.contains(&source) {
        return Err(Invalid::new(
            flags_at,
            format!("{name} is mirrored from loop {source}, which does not share this cel"),
        ));
    }
    if let Some(&other) = users
        .iter()
        .find(|&&lp| loop_starts[lp] != loop_starts[source])
    {
        return Err(Invalid::new(
            HEADER_LEN + 2 * other,
            format!(
                "{name} is mirrored from loop {source} and also listed by loop {other}, which \
                 has its own cel table; loops showing a mirrored cel must share a cel table"
            ),
        ));
    }
    // The source loop is one of the users, so this covers it too.
    if let Some(&high) = users.iter().find(|&&lp| lp > MAX_MIRROR_LOOP) {
        return Err(Invalid::new(
            flags_at,
            format!(
                "{name} is mirrored and shown in loop {high}; mirrored cels are limited to \
                 loops 0 to {MAX_MIRROR_LOOP} until higher loops are verified on interpreter 2.936"
            ),
        ));
    }
    if users.len() > 2 {
        let shown: Vec<String> = users.iter().map(usize::to_string).collect();
        let (last, rest) = shown.split_last().expect("more than two loops");
        return Err(Invalid::new(
            flags_at,
            format!(
                "{name} is mirrored and shown in loops {} and {last}; a mirrored cel is \
                 limited to its source loop and one other until sharing among more loops is \
                 verified on interpreter 2.936",
                rest.join(", ")
            ),
        ));
    }
    if users.len() < 2 {
        // Only its source loop shows it, so it is never flipped.
        return Ok(());
    }

    let room = cel.storage_end - (cel.start + CEL_HEADER_LEN);
    let mut rows = data[cel.start + CEL_HEADER_LEN..cel.end].to_vec();
    let mut seen = HashSet::from([rows.clone()]);
    for _ in 0..limits.flips_per_cel {
        if *flips >= limits.flips_per_view {
            return Err(Invalid::new(
                cel.start,
                format!(
                    "could not establish that flipping {name} is safe within the limit of \
                     {} flips for a view",
                    limits.flips_per_view
                ),
            ));
        }
        *flips += 1;
        rows = flip(&rows, cel.width, cel.height, cel.flags & 0x0F);
        if rows.len() > FLIP_BUFFER_LEN {
            return Err(Invalid::new(
                cel.start,
                format!(
                    "flipping {name} produces {} bytes of cel data, more than the \
                     {FLIP_BUFFER_LEN}-byte buffer the interpreter flips cels in",
                    rows.len()
                ),
            ));
        }
        if rows.len() > room {
            return Err(Invalid::new(
                cel.start,
                format!(
                    "flipping {name} takes {} bytes of cel data, but it has room for {room}; \
                     the interpreter flips mirrored cels in place, so they need padding",
                    rows.len()
                ),
            ));
        }
        if !seen.insert(rows.clone()) {
            // The flips now repeat encodings that have all been checked.
            return Ok(());
        }
    }
    Err(Invalid::new(
        cel.start,
        format!(
            "could not establish that flipping {name} is safe within the limit of {} flips \
             for a cel",
            limits.flips_per_cel
        ),
    ))
}

/// Flips a cel's encoded rows as Sierra's flip routine does. The rows must
/// be valid for a cel of the given size and transparent colour.
///
/// For each row, the leading transparent runs are dropped. The remaining
/// runs are written in reverse order, preceded by transparent runs of at
/// most 15 pixels making up the pixels the row left out at its end. A row
/// with only transparent runs becomes empty.
pub fn flip(rows: &[u8], width: u8, height: u8, transparent: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(rows.len());
    let mut at = 0;
    for _ in 0..height {
        let mut pixels = 0;
        while rows[at] != 0 && rows[at] >> 4 == transparent {
            pixels += usize::from(rows[at] & 0x0F);
            at += 1;
        }
        let first = at;
        while rows[at] != 0 {
            pixels += usize::from(rows[at] & 0x0F);
            at += 1;
        }
        let runs = &rows[first..at];
        at += 1;
        if !runs.is_empty() {
            let mut leading = usize::from(width) - pixels;
            while leading > 15 {
                out.push(transparent << 4 | 0x0F);
                leading -= 15;
            }
            if leading > 0 {
                out.push(transparent << 4 | leading as u8);
            }
            out.extend(runs.iter().rev());
        }
        out.push(0);
    }
    out
}

const RAW_EXPORT: &str = "use a raw view export, such as WinAGI's `.agv` files or \
                          AGI Studio's `VIEW.NNN` files";

/// Identifies a file that is not a valid raw view but is recognisably in a
/// related format, explaining how to get a raw export instead. Only called
/// once native validation has failed.
fn other_format(data: &[u8]) -> Option<String> {
    if vol_header(data) && validate(&data[5..]).is_ok() {
        return Some(format!(
            "the file starts with a 5-byte `VOL` resource header, as AGDS writes; \
             remove the header or {RAW_EXPORT}"
        ));
    }
    if data.starts_with(&[0x0F, 0xF0]) {
        return Some(format!(
            "the file starts with `0F F0`, like an AGI256 view, which needs a modified \
             interpreter; make a 16-colour view and {RAW_EXPORT}"
        ));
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

    /// A test view, assembled with every structure in order: the header,
    /// each loop's cel table followed by its cels, then the description.
    /// Loops given as `Shared(n)` use loop `n`'s cel table.
    enum Loop<'a> {
        Cels(&'a [TestCel<'a>]),
        Shared(usize),
    }

    struct TestCel<'a> {
        width: u8,
        height: u8,
        flags: u8,
        rows: &'a [u8],
        /// Extra `00` bytes after the rows.
        padding: usize,
    }

    const fn cel(width: u8, height: u8, rows: &[u8]) -> TestCel<'_> {
        TestCel {
            width,
            height,
            flags: 0,
            rows,
            padding: 0,
        }
    }

    fn build(loops: &[Loop], description: Option<&[u8]>) -> Vec<u8> {
        let mut out = vec![1, 1, loops.len() as u8, 0, 0];
        out.resize(HEADER_LEN + 2 * loops.len(), 0);
        let mut loop_starts = Vec::new();
        for (lp, spec) in loops.iter().enumerate() {
            let start = match spec {
                Loop::Shared(other) => loop_starts[*other],
                Loop::Cels(cels) => {
                    let start = out.len();
                    out.push(cels.len() as u8);
                    out.resize(start + 1 + 2 * cels.len(), 0);
                    for (i, cel) in cels.iter().enumerate() {
                        let offset = (out.len() - start) as u16;
                        out[start + 1 + 2 * i..][..2].copy_from_slice(&offset.to_le_bytes());
                        out.extend([cel.width, cel.height, cel.flags]);
                        out.extend_from_slice(cel.rows);
                        out.resize(out.len() + cel.padding, 0);
                    }
                    start
                }
            };
            loop_starts.push(start);
            out[HEADER_LEN + 2 * lp..][..2].copy_from_slice(&(start as u16).to_le_bytes());
        }
        if let Some(text) = description {
            let start = out.len() as u16;
            out[3..5].copy_from_slice(&start.to_le_bytes());
            out.extend_from_slice(text);
        }
        out
    }

    /// One loop with one 1 × 1 cel of colour 4, starting at offset 10.
    const MINIMAL: [u8; 15] = [1, 1, 1, 0, 0, 7, 0, 1, 3, 0, 1, 1, 0, 0x41, 0];

    #[test]
    fn valid_views() {
        assert_eq!(
            build(&[Loop::Cels(&[cel(1, 1, &[0x41, 0])])], None),
            MINIMAL
        );
        assert_eq!(validate(&MINIMAL), Ok(()));
        // Rows may leave out trailing transparency, or be empty.
        let rows = [0x02, 0x41, 0, 0, 0x23, 0];
        let one = [cel(3, 3, &rows)];
        assert_eq!(validate(&build(&[Loop::Cels(&one)], None)), Ok(()));
        // The largest cel.
        let mut rows = Vec::new();
        for _ in 0..MAX_HEIGHT {
            rows.extend([0x4F; 10]);
            rows.extend([0x4A, 0]);
        }
        let big = [cel(MAX_WIDTH, MAX_HEIGHT, &rows)];
        assert_eq!(validate(&build(&[Loop::Cels(&big)], None)), Ok(()));
        // Several loops and cels, a shared loop and a description.
        let two = [cel(1, 1, &[0x41, 0]), cel(2, 1, &[0x52, 0])];
        let view = build(
            &[Loop::Cels(&two), Loop::Cels(&one), Loop::Shared(0)],
            Some(b"A view.\n\0"),
        );
        assert_eq!(validate(&view), Ok(()));
        // Two loops listing the same cel.
        let mut view = MINIMAL.to_vec();
        view[2] = 2;
        view.splice(7..7, [7 + 2, 0]);
        view[5] = 9;
        assert_eq!(validate(&view), Ok(()));
        // Unreferenced bytes between and after structures are allowed.
        let mut view = MINIMAL.to_vec();
        view.extend([0xAA, 0xBB]);
        assert_eq!(validate(&view), Ok(()));
    }

    #[test]
    fn header_errors() {
        assert_eq!(
            error(&[1, 1, 1, 0]),
            (
                4,
                "the view header is cut short; it needs 5 bytes".to_string()
            )
        );
        assert_eq!(error(&[1, 1, 0, 0, 0]).1, "the view has no loops");
        assert_eq!(
            error(&[1, 1, 2, 0, 0, 7, 0]).1,
            "the offsets of the 2 loops run past the end of the file"
        );
        let mut view = MINIMAL;
        view[5] = 15;
        assert_eq!(
            error(&view),
            (
                5,
                "loop 0 starts at offset 15, past the end of the file".to_string()
            )
        );
        let mut view = MINIMAL;
        view[7] = 0;
        assert_eq!(error(&view), (7, "loop 0 has no cels".to_string()));
        let mut view = MINIMAL;
        view[7] = 4;
        assert_eq!(
            error(&view).1,
            "the cel table of loop 0 runs past the end of the file"
        );
        let mut view = MINIMAL;
        view[8] = 8;
        assert_eq!(
            error(&view),
            (
                8,
                "cel 0 of loop 0 starts at offset 15, past the end of the file".to_string()
            )
        );
        let mut view = MINIMAL;
        view[3] = 15;
        assert_eq!(
            error(&view).1,
            "the view description starts at offset 15, past the end of the file"
        );
        let view = build(&[Loop::Cels(&[cel(1, 1, &[0x41, 0])])], Some(b"no end"));
        assert_eq!(
            error(&view),
            (
                15,
                "the view description is not ended by a `00` byte".to_string()
            )
        );
    }

    #[test]
    fn cel_errors() {
        let one = |width, height, rows: &[u8]| {
            error(&build(&[Loop::Cels(&[cel(width, height, rows)])], None))
        };
        assert_eq!(
            one(0, 1, &[0]),
            (
                10,
                "cel 0 of loop 0 is 0 pixels wide; cels are 1 to 160 pixels wide".to_string()
            )
        );
        assert_eq!(
            one(161, 1, &[0]).1,
            "cel 0 of loop 0 is 161 pixels wide; cels are 1 to 160 pixels wide"
        );
        assert_eq!(
            one(1, 0, &[]).1,
            "cel 0 of loop 0 is 0 pixels high; cels are 1 to 168 pixels high"
        );
        assert_eq!(
            one(1, 169, &[0; 169]),
            (
                11,
                "cel 0 of loop 0 is 169 pixels high; cels are 1 to 168 pixels high".to_string()
            )
        );
        assert_eq!(
            one(2, 1, &[0x40, 0]),
            (
                13,
                "cel 0 of loop 0 has a run of no pixels (`40`)".to_string()
            )
        );
        assert_eq!(
            one(2, 2, &[0x42, 0, 0x41, 0x41, 0x41, 0]),
            (
                17,
                "row 1 of cel 0 of loop 0 is wider than the cel's 2 pixels".to_string()
            )
        );
        assert_eq!(
            one(1, 2, &[0x41, 0]),
            (
                15,
                "cel 0 of loop 0 runs past the end of the file".to_string()
            )
        );
        assert_eq!(
            error(&MINIMAL[..12]),
            (
                12,
                "cel 0 of loop 0 runs past the end of the file".to_string()
            )
        );
        // A cel that runs into the description.
        let view = build(&[Loop::Cels(&[cel(1, 2, &[0x41, 0])])], Some(b"\0"));
        assert_eq!(
            error(&view),
            (
                15,
                "cel 0 of loop 0 runs into the view description".to_string()
            )
        );
    }

    #[test]
    fn overlapping_structures() {
        // Structures that start inside the header.
        let mut view = MINIMAL;
        view[5] = 4;
        assert_eq!(
            error(&view),
            (
                5,
                "loop 0 starts at offset 4, inside the view header".to_string()
            )
        );
        let mut view = MINIMAL;
        view[3] = 1;
        assert_eq!(
            error(&view),
            (
                3,
                "the view description starts at offset 1, inside the view header".to_string()
            )
        );
        // A description inside a cel's rows.
        let mut view = MINIMAL;
        view[3] = 14;
        assert_eq!(
            error(&view),
            (
                14,
                "cel 0 of loop 0 runs into the view description".to_string()
            )
        );
        // A description where the cel starts.
        let mut view = MINIMAL;
        view[3] = 10;
        assert_eq!(
            error(&view),
            (
                10,
                "the view description starts at the same offset as cel 0 of loop 0".to_string()
            )
        );
        // A description that runs into a cel.
        let mut view = MINIMAL.to_vec();
        view.splice(10..10, *b"xy");
        view[8] = 5;
        view[3] = 10;
        assert_eq!(
            error(&view),
            (
                12,
                "the view description overlaps cel 0 of loop 0".to_string()
            )
        );
        // A second loop whose cel table starts inside the first's.
        let mut view = MINIMAL.to_vec();
        view[2] = 2;
        view.splice(7..7, [8, 0]);
        view[5] = 9;
        view[10] = 5;
        assert!(validate(&view).is_err());
        // A cel table that overlaps its first cel.
        let mut view = MINIMAL;
        view[8] = 2;
        assert_eq!(
            error(&view),
            (
                9,
                "the cel table of loop 0 overlaps cel 0 of loop 0".to_string()
            )
        );
    }

    /// A cel flagged as mirrored from loop `source`, with transparent
    /// colour 0.
    const fn mirrored(
        width: u8,
        height: u8,
        source: u8,
        rows: &[u8],
        padding: usize,
    ) -> TestCel<'_> {
        TestCel {
            width,
            height,
            flags: MIRRORED | source << 4,
            rows,
            padding,
        }
    }

    #[test]
    fn first_cel_size_is_loop_0_cel_0() {
        assert_eq!(first_cel_size(&MINIMAL), (1, 1));
        let first = [cel(3, 2, &[0x43, 0, 0x43, 0]), cel(1, 1, &[0x41, 0])];
        let second = [cel(5, 1, &[0x45, 0])];
        let view = build(&[Loop::Cels(&first), Loop::Cels(&second)], None);
        assert_eq!(validate(&view), Ok(()));
        assert_eq!(first_cel_size(&view), (3, 2));
    }

    #[test]
    fn flips_rows_like_sierra() {
        // Leading transparency is dropped, the left-out end becomes leading
        // transparency, and the runs are reversed.
        assert_eq!(flip(&[0x02, 0x41, 0x52, 0], 8, 1, 0), [0x03, 0x52, 0x41, 0]);
        // Explicit trailing transparency is kept, reversed, as runs.
        assert_eq!(flip(&[0x41, 0x02, 0], 3, 1, 0), [0x02, 0x41, 0]);
        // ... and dropped on the next flip, as it is now leading.
        assert_eq!(flip(&[0x02, 0x41, 0], 3, 1, 0), [0x41, 0]);
        // Rows of only transparency become empty.
        assert_eq!(flip(&[0x03, 0, 0], 3, 2, 0), [0, 0]);
        // The transparent colour is the cel's.
        assert_eq!(
            flip(&[0x52, 0x01, 0, 0x01, 0], 4, 2, 5),
            [0x51, 0x01, 0, 0x53, 0x01, 0]
        );
        // Long leading transparency is split into runs of 15.
        assert_eq!(flip(&[0x41, 0], 40, 1, 0), [0x0F, 0x0F, 0x09, 0x41, 0]);
        assert_eq!(flip(&[0x41, 0], 16, 1, 0), [0x0F, 0x41, 0]);
        assert_eq!(flip(&[0x41, 0], 31, 1, 0), [0x0F, 0x0F, 0x41, 0]);
    }

    #[test]
    fn mirrored_cels() {
        // Loops 0 and 1 share a cel, mirrored from loop 0. Flipped, it needs
        // one more byte: `41 00` becomes `03 41 00`.
        let rows = [0x41, 0];
        let unpadded = [mirrored(4, 1, 0, &rows, 0)];
        let view = build(&[Loop::Cels(&unpadded), Loop::Shared(0)], None);
        assert_eq!(
            error(&view),
            (
                12,
                "flipping cel 0 of loop 0 takes 3 bytes of cel data, but it has room for 2; \
                 the interpreter flips mirrored cels in place, so they need padding"
                    .to_string()
            )
        );
        let padded = [mirrored(4, 1, 0, &rows, 1)];
        assert_eq!(
            validate(&build(&[Loop::Cels(&padded), Loop::Shared(0)], None)),
            Ok(())
        );
        // A description right after the cel takes away its room.
        let view = build(&[Loop::Cels(&unpadded), Loop::Shared(0)], Some(b"\0"));
        assert!(error(&view).1.contains("has room for 2"));
        // A mirrored cel only its source loop shows is never flipped.
        let view = build(&[Loop::Cels(&unpadded)], None);
        assert_eq!(validate(&view), Ok(()));
        // A full-width cel needs no padding.
        let full = [mirrored(2, 1, 1, &[0x41, 0x51, 0], 0)];
        assert_eq!(
            validate(&build(&[Loop::Cels(&full), Loop::Shared(0)], None)),
            Ok(())
        );
        // Explicit trailing transparency grows on the first flip, to
        // `02 02 41 00`, then settles to `41 00` and `04 41 00`.
        let trailing = [mirrored(5, 1, 0, &[0x41, 0x02, 0], 0)];
        let view = build(&[Loop::Cels(&trailing), Loop::Shared(0)], None);
        assert!(error(&view).1.contains("takes 4 bytes"));
        let trailing = [mirrored(5, 1, 0, &[0x41, 0x02, 0], 1)];
        assert_eq!(
            validate(&build(&[Loop::Cels(&trailing), Loop::Shared(0)], None)),
            Ok(())
        );
    }

    #[test]
    fn mirror_sources() {
        let view = |source: u8, loops: &[Loop]| {
            let mut data = build(loops, None);
            // The first cel's flags, after the header and a one-entry cel
            // table.
            data[HEADER_LEN + 2 * loops.len() + 3 + 2] = MIRRORED | source << 4;
            data
        };
        let cels = [cel(1, 1, &[0x41, 0])];
        assert_eq!(
            error(&view(2, &[Loop::Cels(&cels), Loop::Shared(0)])),
            (
                14,
                "cel 0 of loop 0 is mirrored from loop 2, but the view has only 2 loops"
                    .to_string()
            )
        );
        let other = [cel(1, 1, &[0x41, 0])];
        assert_eq!(
            error(&view(1, &[Loop::Cels(&cels), Loop::Cels(&other)])).1,
            "cel 0 of loop 0 is mirrored from loop 1, which does not share this cel"
        );
        // Loops above 3 cannot show mirrored cels yet.
        let mut loops = vec![Loop::Cels(&cels)];
        loops.extend((1..5).map(|_| Loop::Shared(0)));
        assert_eq!(
            error(&view(0, &loops)).1,
            "cel 0 of loop 0 is mirrored and shown in loop 4; mirrored cels are limited \
             to loops 0 to 3 until higher loops are verified on interpreter 2.936"
        );
        assert!(error(&view(4, &loops)).1.contains("shown in loop 4"));
        // Loop 3 can be the source of a cel loop 0 also shows.
        let loops = [
            Loop::Cels(&cels),
            Loop::Cels(&other),
            Loop::Cels(&other),
            Loop::Shared(0),
        ];
        assert_eq!(validate(&view(3, &loops)), Ok(()));
    }

    #[test]
    fn mirrored_cels_are_shown_in_two_loops_at_most() {
        let rows = [0x41, 0];
        let cels = [mirrored(1, 1, 0, &rows, 0)];
        let three = [Loop::Cels(&cels), Loop::Shared(0), Loop::Shared(0)];
        assert_eq!(
            error(&build(&three, None)),
            (
                16,
                "cel 0 of loop 0 is mirrored and shown in loops 0, 1 and 2; a mirrored cel \
                 is limited to its source loop and one other until sharing among more loops \
                 is verified on interpreter 2.936"
                    .to_string()
            )
        );
        let four = [
            Loop::Cels(&cels),
            Loop::Shared(0),
            Loop::Shared(0),
            Loop::Shared(0),
        ];
        assert!(
            error(&build(&four, None))
                .1
                .contains("loops 0, 1, 2 and 3;")
        );
        // Any number of loops can share a cel that is not mirrored.
        let plain = [cel(1, 1, &rows)];
        let three = [Loop::Cels(&plain), Loop::Shared(0), Loop::Shared(0)];
        assert_eq!(validate(&build(&three, None)), Ok(()));
    }

    #[test]
    fn mirrored_cels_need_a_shared_cel_table() {
        // Loops 0 and 1 have separate cel tables, at offsets 9 and 12, that
        // both list the cel at offset 15.
        let view = |flags: u8| {
            vec![
                1, 1, 2, 0, 0, 9, 0, 12, 0, //
                1, 6, 0, //
                1, 3, 0, //
                4, 1, flags, 0x41, 0, 0,
            ]
        };
        assert_eq!(validate(&view(0)), Ok(()));
        assert_eq!(
            error(&view(MIRRORED)),
            (
                7,
                "cel 0 of loop 0 is mirrored from loop 0 and also listed by loop 1, which has \
                 its own cel table; loops showing a mirrored cel must share a cel table"
                    .to_string()
            )
        );
        // The same cel, with the loops sharing one table, is valid.
        let shared = [mirrored(4, 1, 0, &[0x41, 0], 1)];
        assert_eq!(
            validate(&build(&[Loop::Cels(&shared), Loop::Shared(0)], None)),
            Ok(())
        );
    }

    /// Decodes `rows` into each row's pixels.
    fn pixels(rows: &[u8], width: u8, transparent: u8) -> Vec<Vec<u8>> {
        rows.split(|&b| b == 0)
            .map(|row| {
                let mut out: Vec<u8> = row
                    .iter()
                    .flat_map(|&run| std::iter::repeat_n(run >> 4, usize::from(run & 0x0F)))
                    .collect();
                out.resize(usize::from(width), transparent);
                out
            })
            .collect()
    }

    #[test]
    fn flipping_mirrors_the_pixels() {
        // Each flip mirrors every row within the cel's width, so the stored
        // loop number, not the encoding, decides which way the cel faces.
        let cases: [(&[u8], u8, u8, u8); 5] = [
            (&[0x02, 0x41, 0x52, 0], 8, 1, 0),
            (&[0x41, 0x02, 0], 5, 1, 0),
            (&[0x03, 0, 0x13, 0], 3, 2, 0),
            (&[0x52, 0x01, 0, 0x01, 0], 4, 2, 5),
            (&[0x41, 0x0F, 0x0F, 0x0F, 0x23, 0], 50, 1, 0),
        ];
        for (rows, width, height, transparent) in cases {
            let mut current = rows.to_vec();
            let original = pixels(&current, width, transparent);
            let mirror: Vec<Vec<u8>> = original
                .iter()
                .map(|row| row.iter().rev().copied().collect())
                .collect();
            for k in 1..=4 {
                current = flip(&current, width, height, transparent);
                let expected = if k % 2 == 1 { &mirror } else { &original };
                assert_eq!(
                    &pixels(&current, width, transparent),
                    expected,
                    "{rows:02X?}"
                );
            }
        }
    }

    #[test]
    fn flip_buffer_limit() {
        // One pixel at the left of each full-width row: each flipped row
        // takes 11 runs of transparency, the pixel and the end of the row.
        let rows: Vec<u8> = [0x41, 0].repeat(usize::from(MAX_HEIGHT));
        let cels = [mirrored(MAX_WIDTH, MAX_HEIGHT, 0, &rows, 2000)];
        let view = build(&[Loop::Cels(&cels), Loop::Shared(0)], None);
        assert_eq!(
            error(&view).1,
            "flipping cel 0 of loop 0 produces 2184 bytes of cel data, more than the \
             2048-byte buffer the interpreter flips cels in"
        );
        let short = &rows[..2 * 157];
        let cels = [mirrored(MAX_WIDTH, 157, 0, short, 2000)];
        let view = build(&[Loop::Cels(&cels), Loop::Shared(0)], None);
        assert_eq!(validate(&view), Ok(()));
    }

    #[test]
    fn simulation_limits() {
        let cels = [mirrored(5, 1, 0, &[0x41, 0x02, 0], 1)];
        let view = build(&[Loop::Cels(&cels), Loop::Shared(0)], None);
        // These rows take four flips to repeat an encoding.
        let limits = |per_cel, per_view| {
            validate_with(
                &view,
                Limits {
                    flips_per_cel: per_cel,
                    flips_per_view: per_view,
                },
            )
        };
        assert_eq!(limits(4, 4), Ok(()));
        assert_eq!(
            limits(3, 100).unwrap_err().message,
            "could not establish that flipping cel 0 of loop 0 is safe within the limit \
             of 3 flips for a cel"
        );
        assert_eq!(
            limits(100, 3).unwrap_err().message,
            "could not establish that flipping cel 0 of loop 0 is safe within the limit \
             of 3 flips for a view"
        );
    }

    fn resource(data: &[u8]) -> Resource {
        Resource {
            name: "v".to_string(),
            path: "v.agv".to_string(),
            path_span: Span::new(10, 17),
            data: data.to_vec(),
            frames: None,
            walk_from: 0,
            used: true,
        }
    }

    fn notes(data: &[u8]) -> Vec<String> {
        let diagnostic = check(&resource(data)).unwrap_err();
        assert_eq!(diagnostic.message, "`v.agv` is not a valid AGI view");
        assert_eq!(diagnostic.span, Some(Span::new(10, 17)));
        diagnostic.notes.into_iter().map(|n| n.message).collect()
    }

    #[test]
    fn diagnostics() {
        assert_eq!(
            check(&resource(&MINIMAL)),
            Ok(Checked {
                turns_unevenly: false,
                first_cel: (1, 1),
                loops: 1,
                walking_widths: [Some((1, 1)), None, None, None],
                loop_0_size: (1, 1),
                walking_size: (1, 1),
                loop_0_cels: 1,
                widest: Largest {
                    pixels: 1,
                    lp: 0,
                    cel: 0
                },
                tallest: Largest {
                    pixels: 1,
                    lp: 0,
                    cel: 0
                },
            })
        );
        // The widths are of loop 0's cels only.
        let data = build(
            &[
                Loop::Cels(&[
                    cel(2, 1, &[0x42, 0]),
                    cel(5, 2, &[0x45, 0, 0x45, 0]),
                    cel(1, 1, &[0x41, 0]),
                ]),
                Loop::Cels(&[cel(9, 1, &[0x49, 0])]),
            ],
            None,
        );
        let checked = check(&resource(&data)).unwrap();
        assert_eq!(checked.first_cel, (2, 1));
        // Loops 0 and 1 of two are both walking loops.
        assert_eq!(
            checked.walking_widths,
            [Some((1, 5)), Some((9, 9)), None, None]
        );
        // The widest and the tallest cels of loop 0, which need not be the
        // same cel, and not loop 1's wider one.
        assert_eq!(checked.loop_0_size, (5, 2));
        assert_eq!(checked.loop_0_cels, 3);
        // Of every loop, the first widest and the first tallest: loop 1's
        // cel is wider, and loop 0's cel 1 the first of the tallest.
        assert_eq!(
            (checked.widest, checked.tallest),
            (
                Largest {
                    pixels: 9,
                    lp: 1,
                    cel: 0
                },
                Largest {
                    pixels: 2,
                    lp: 0,
                    cel: 1
                }
            )
        );
        assert_eq!(
            notes(&MINIMAL[..14]),
            ["at byte offset 14 (0xE): cel 0 of loop 0 runs past the end of the file"]
        );
        let diagnostic = check(&resource(&vec![0; crate::agi::MAX_RESOURCE_LEN + 1])).unwrap_err();
        assert_eq!(diagnostic.message, "`v.agv` is too large for an AGI view");
    }

    #[test]
    fn identifies_other_formats() {
        let mut agds = vec![0x12, 0x34, 0, MINIMAL.len() as u8, 0];
        agds.extend(MINIMAL);
        let found = notes(&agds);
        assert!(
            found[1].contains("5-byte `VOL` resource header"),
            "{found:?}"
        );
        // A header whose contents are not a view is not identified.
        agds.truncate(agds.len() - 1);
        agds[3] -= 1;
        assert_eq!(notes(&agds).len(), 1);

        let found = notes(&[0x0F, 0xF0, 0, 0, 0]);
        assert!(found[1].contains("AGI256"), "{found:?}");
        assert_eq!(notes(&[0x0F, 0, 0, 0, 0]).len(), 1);
    }
}
