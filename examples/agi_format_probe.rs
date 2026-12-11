//! Writes a small AGI 2 game for checking how interpreters format message
//! text: the `%v`, `|`, `%s` and `\` sequences that string interpolation
//! uses on AGI (see `docs/research/agi-interpolation.md`).
//!
//! ```text
//! cargo run --example agi_format_probe -- OUTPUT_DIR
//! ```
//!
//! The game has one room, which sets some variables, flags and strings and
//! prints one message after another, each labelled with a letter and, where
//! it is short enough, the text it should show. Its logic and messages are
//! written here by hand, rather than compiled from Questive, so that they
//! can use any sequence. Only the game's own files are written: run it with
//! an interpreter's files copied in beside them.

use questive::agi::{logic, lower, v2};
use std::{env, fs, path::Path, process};

/// A one-room game whose room logic is replaced below.
const SKELETON: &str = r#"
object ego { location = probe; }
room probe { on enter { print("placeholder"); } }
"#;

/// Messages 1 and 2, which `set.string` copies.
const TRUE: u8 = 1;
const FALSE: u8 = 2;

/// The messages printed while the values set by `setup` hold.
const FIRST: &[&str] = &[
    r"A: zero=%v40 max=%v41 seven=%v42 x=%v43.",
    r"B: %v42th visit; x%v43y; (%v42)",
    r"C: escaped digit %v42\5 apples (want 75).",
    r"D: adjacent %v42%v43 (want 742), repeat %v42 %v42 %v42.",
    r"E: pipe %v42|3 (want 007); escaped pipe a%v42\|b (want a7|b).",
    r"F: ready=%s1 done=%s2 (want true, false).",
    r"G: %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 %v41 end.",
    r"H: dollar $5 and $score stay literal.",
    r"I: v255=%v255 v0=%v0.",
    // Sequence boundaries.
    r"L: string then digit %s1\5 (want true5); %s1|3 (want true|3).",
    r"M: string then string %s1%s2 (want truefalse); value then string %v42%s1 (want 7true).",
    r"N: digit before 5%v42 (want 57); at end %v42",
    // Backslashes, displayed through both stages.
    r"O: back\\slash, \\%v42 (want \\7), %v42\\ (want 7\\), two \\\\ (want \\\\).",
    r"P: ends with a backslash \\",
];

/// The messages printed after `change` has given new values.
const SECOND: &[&str] = &[r"J: changed: x=%v43 ready=%s1 (want 200, false)."];

/// Long messages, by number of displayed characters, without spaces: the
/// formatter's buffer holds 600 bytes and wraps at 30 characters.
const LONG: &[(char, &str, usize)] = &[
    // 18 full lines and a part: 19 lines, the most a window shows.
    ('Q', "x", 560),
    // 450 characters from 150 substitutions of `%v41`, 600 bytes stored.
    ('R', "%v41", 150),
    // More than 19 lines: the interpreter says the message is too verbose.
    ('S', "x", 575),
    // With their labels, 569, 570 and 571 characters. A line that fills
    // the window is always followed by a newline, so 570 characters make a
    // twentieth, empty line, and 569 is the most a message shows.
    ('V', "x", 567),
    ('W', "x", 568),
    ('X', "x", 569),
];

/// A message long enough, without spaces, for the formatter to write past
/// the end of its buffer, if the source is right: 20 lines of 30
/// characters and a newline, and a terminating zero, before it stops and
/// finds the message too verbose. Printed last of all.
const OVERFLOW: (char, &str, usize) = ('U', "x", 640);

/// Hazards: an unescaped digit after `%vN` and `%sN`.
const HAZARDS: &[&str] = &[
    r"K: unescaped digit %v425 (hazard).",
    r"T: unescaped digit %s15 (hazard).",
];

fn main() {
    let Some(out) = env::args().nth(1) else {
        eprintln!("usage: agi_format_probe OUTPUT_DIR");
        process::exit(2);
    };
    let mut read = |_: &std::path::Path, path: &str| -> std::io::Result<Vec<u8>> {
        unreachable!("the skeleton reads no file, not even {path}")
    };
    let (game, report) = questive::check_source("probe.qv", SKELETON.as_bytes(), &mut read);
    let game = game.unwrap_or_else(|| panic!("the skeleton does not check: {report:?}"));
    let mut resources = lower::lower(&game, &[]).expect("the skeleton compiles");

    let mut messages: Vec<Vec<u8>> = vec![b"true".to_vec(), b"false".to_vec()];
    let mut add = |text: Vec<u8>| -> u8 {
        messages.push(text);
        u8::try_from(messages.len()).expect("at most 255 messages")
    };
    let first: Vec<u8> = FIRST.iter().map(|m| add(m.as_bytes().to_vec())).collect();
    let second: Vec<u8> = SECOND.iter().map(|m| add(m.as_bytes().to_vec())).collect();
    let long: Vec<u8> = LONG
        .iter()
        .map(|&(label, unit, count)| {
            let mut text = format!("{label}:");
            text.push_str(&unit.repeat(count));
            add(text.into_bytes())
        })
        .collect();
    let hazards: Vec<u8> = HAZARDS.iter().map(|m| add(m.as_bytes().to_vec())).collect();
    let (label, unit, count) = OVERFLOW;
    let overflow = add(format!("{label}:{}", unit.repeat(count)).into_bytes());

    let mut body = setup();
    body.extend(first.iter().flat_map(|&m| print(m)));
    body.extend(change());
    body.extend(second.iter().flat_map(|&m| print(m)));
    body.extend(long.iter().flat_map(|&m| print(m)));
    body.extend(hazards.iter().flat_map(|&m| print(m)));
    body.extend(print(overflow));

    // Everything runs once, when the room is entered.
    let mut code = vec![0xFF, 0x07, 5, 0xFF];
    code.extend(u16::try_from(body.len()).expect("short").to_le_bytes());
    code.extend(body);
    code.push(0x00);
    resources.logics[1] = logic::resource(&code, &messages).expect("the logic fits");

    let out = Path::new(&out);
    fs::create_dir_all(out).expect("create the output directory");
    for file in v2::files(&resources).expect("the game fits") {
        fs::write(out.join(file.name), file.data).expect("write a game file");
    }
}

/// `print(m)`.
fn print(message: u8) -> [u8; 2] {
    [0x65, message]
}

/// `assignn(v, n)`.
fn assign(var: u8, value: u8) -> [u8; 3] {
    [0x03, var, value]
}

/// Copies flag `flag` into string `string` as `true` or `false`:
/// `if (isset(flag)) { set.string(string, TRUE); } else { set.string(string, FALSE); }`.
fn flag_string(flag: u8, string: u8) -> [u8; 15] {
    [
        0xFF, 0x07, flag, 0xFF, 6, 0, 0x72, string, TRUE, 0xFE, 3, 0, 0x72, string, FALSE,
    ]
}

/// v40 = 0, v41 = 255, v42 = 7, v43 = 42, v255 = 99, f40 set and f41
/// reset, copied into s1 and s2.
fn setup() -> Vec<u8> {
    let mut code = Vec::new();
    for (var, value) in [(40, 0), (41, 255), (42, 7), (43, 42), (255, 99)] {
        code.extend(assign(var, value));
    }
    code.extend([0x0C, 40, 0x0D, 41]);
    code.extend(flag_string(40, 1));
    code.extend(flag_string(41, 2));
    code
}

/// v43 = 200 and f40 reset, copied into s1 again.
fn change() -> Vec<u8> {
    let mut code = assign(43, 200).to_vec();
    code.extend([0x0D, 40]);
    code.extend(flag_string(40, 1));
    code
}
