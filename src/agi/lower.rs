//! Lowers a checked [`Game`] to AGI resources.
//!
//! Each room becomes a logic, numbered from 1 in declaration order. Each
//! picture that a room uses is numbered from 0 in declaration order, and so
//! is `ego`'s view; unused pictures and views are left out. Nothing shows
//! `ego`'s view yet. Logic 0 is the main logic, which the interpreter
//! runs every cycle:
//!
//! ```text
//! if (!isset(f_started)) {       // first cycle of a new game
//!     set(f_started);
//!     new.room(START_ROOM);      // ends this cycle
//! }
//! call.v(v0);                    // run the current room's logic
//! return();
//! ```
//!
//! A room logic runs its `on enter` handler when the interpreter's new room
//! flag (f5) is set, which is during the first cycle in that room. A room
//! with a picture first draws and shows it:
//!
//! ```text
//! if (isset(f5)) {
//!     assignn(v200, PICTURE);    // picture commands take a variable
//!     load.pic(v200);
//!     draw.pic(v200);
//!     discard.pic(v200);
//!     show.pic();
//!     ...
//! }
//! return();
//! ```

use crate::diagnostic::Diagnostic;
use crate::game::{Game, Stmt};
use crate::source::Span;

use super::logic::{self, Cond, Instr};

/// Set by the interpreter during the first cycle after `new.room`.
const NEW_ROOM_FLAG: u8 = 5;
/// The current room number, set by `new.room`.
const ROOM_VAR: u8 = 0;
/// Set once the game has started. Flags are cleared on restart, which
/// starts the game again.
const STARTED_FLAG: u8 = 200;
/// Holds the number of the picture being drawn.
const PICTURE_VAR: u8 = 200;
/// The highest logic number.
const MAX_LOGIC: usize = 255;

/// Encoded AGI resources, each indexed by its resource number.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Resources {
    pub logics: Vec<Vec<u8>>,
    /// Picture files, packaged unchanged.
    pub pictures: Vec<Vec<u8>>,
    /// View files, packaged unchanged.
    pub views: Vec<Vec<u8>>,
}

/// Lowers a game to encoded resources. Pictures and views must already have
/// been validated.
pub fn lower(game: &Game) -> Result<Resources, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    if game.rooms.len() > MAX_LOGIC {
        let extra = &game.rooms[MAX_LOGIC];
        diagnostics.push(
            Diagnostic::error("too many rooms for AGI")
                .with_span(extra.span)
                .with_note(format!("AGI supports at most {MAX_LOGIC} rooms")),
        );
        return Err(diagnostics);
    }

    let start = u8::try_from(game.start_room + 1).expect("room count checked");
    let main = [
        Instr::If(
            Cond::Not(Box::new(Cond::IsSet(STARTED_FLAG))),
            vec![Instr::Set(STARTED_FLAG), Instr::NewRoom(start)],
        ),
        Instr::CallV(ROOM_VAR),
        Instr::Return,
    ];
    let mut logics = vec![logic::resource(&logic::encode(&main).unwrap(), &[]).unwrap()];

    // Only rooms use pictures, so there are at most as many as rooms.
    let mut pictures = Vec::new();
    let numbers: Vec<Option<u8>> = game
        .pictures
        .iter()
        .map(|picture| {
            picture.used.then(|| {
                pictures.push(picture.data.clone());
                u8::try_from(pictures.len() - 1).expect("room count checked")
            })
        })
        .collect();

    for room in &game.rooms {
        let mut messages = Messages::default();
        let mut on_enter = Vec::new();
        if let Some(index) = room.picture {
            let number = numbers[index].expect("a room's picture is used");
            on_enter.extend([
                Instr::AssignN(PICTURE_VAR, number),
                Instr::LoadPic(PICTURE_VAR),
                Instr::DrawPic(PICTURE_VAR),
                Instr::DiscardPic(PICTURE_VAR),
                Instr::ShowPic,
            ]);
        }
        for stmt in &room.on_enter {
            match stmt {
                Stmt::Print { text, span } => {
                    let errors = check_repertoire(text, *span);
                    if !errors.is_empty() {
                        diagnostics.extend(errors);
                        continue;
                    }
                    match messages.number(escape(text)) {
                        Some(number) => on_enter.push(Instr::Print(number)),
                        None => diagnostics.push(
                            Diagnostic::error("too many different messages in one room for AGI")
                                .with_span(*span)
                                .with_note("an AGI logic holds at most 255 messages"),
                        ),
                    }
                }
                Stmt::Quit { .. } => on_enter.push(Instr::Quit(1)),
            }
        }
        let code = [
            Instr::If(Cond::IsSet(NEW_ROOM_FLAG), on_enter),
            Instr::Return,
        ];
        let resource = logic::encode(&code)
            .and_then(|code| logic::resource(&code, &messages.0))
            .map_err(|_| {
                Diagnostic::error(format!(
                    "room `{}` is too large for an AGI logic",
                    room.name
                ))
                .with_span(room.span)
                .with_note("an AGI logic resource is limited to 64 KiB")
            });
        match resource {
            Ok(resource) => logics.push(resource),
            Err(diagnostic) => diagnostics.push(diagnostic),
        }
    }

    if diagnostics.is_empty() {
        // Only `ego` uses a view, so there is at most one.
        let views = game
            .views
            .iter()
            .filter(|view| view.used)
            .map(|view| view.data.clone())
            .collect();
        Ok(Resources {
            logics,
            pictures,
            views,
        })
    } else {
        Err(diagnostics)
    }
}

/// A logic's message table, without duplicates.
#[derive(Default)]
struct Messages(Vec<Vec<u8>>);

impl Messages {
    /// The 1-based number of a message, adding it if it is new.
    fn number(&mut self, text: Vec<u8>) -> Option<u8> {
        let index = match self.0.iter().position(|m| *m == text) {
            Some(index) => index,
            None => {
                self.0.push(text);
                self.0.len() - 1
            }
        };
        u8::try_from(index + 1).ok()
    }
}

/// Checks that message text can be displayed literally by the AGI 2
/// interpreter. `span` is the string literal, including its quotes.
///
/// M1 supports printable ASCII (U+0020 to U+007E), except `%`. The original
/// 2.936 interpreter formats the displayed text a second time, after AGI's
/// own `%` substitutions and `\` escapes, so even an escaped `%` can be
/// replaced by a number or read past the end of the message. See
/// `docs/agi-backend.md`.
fn check_repertoire(text: &str, span: Span) -> Vec<Diagnostic> {
    // String literals have no escapes yet, so text maps directly to source.
    let char_span = |index: usize, c: char| {
        let start = span.start + 1 + index;
        Span::new(start, start + c.len_utf8())
    };
    let mut diagnostics = Vec::new();

    let mut unsupported = text
        .char_indices()
        .filter(|&(_, c)| !(' '..='~').contains(&c));
    if let Some((index, c)) = unsupported.next() {
        let mut diagnostic = Diagnostic::error(format!(
            "character U+{:04X} cannot be used in a message",
            c as u32
        ))
        .with_span(char_span(index, c))
        .with_note(
            "messages may only contain printable ASCII characters (U+0020 to U+007E) so far",
        );
        let more = unsupported.count();
        if more > 0 {
            diagnostic = diagnostic.with_note(format!(
                "this message contains {more} more unsupported character{}",
                if more == 1 { "" } else { "s" }
            ));
        }
        diagnostics.push(diagnostic);
    }

    if let Some(index) = text.find('%') {
        diagnostics.push(
            Diagnostic::error("`%` cannot be used in an AGI 2 message")
                .with_span(char_span(index, '%'))
                .with_note(
                    "the original AGI 2 interpreter treats `%` in displayed text as \
                     formatting, even when escaped, so it cannot be shown reliably",
                )
                .with_note("this is a limitation of the AGI 2 target, not of Questive strings"),
        );
    }
    diagnostics
}

/// Encodes message text for AGI `print`, which treats `\` as an escape for
/// the next character, so each backslash is doubled. Text containing `%` is
/// rejected by [`check_repertoire`] before encoding.
fn escape(text: &str) -> Vec<u8> {
    debug_assert!(!text.contains('%'));
    let mut out = Vec::with_capacity(text.len());
    for byte in text.bytes() {
        if byte == b'\\' {
            out.push(b'\\');
        }
        out.push(byte);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Resource, Room};

    fn room(name: &str, on_enter: Vec<Stmt>) -> Room {
        Room {
            name: name.to_string(),
            span: Span::new(0, 0),
            picture: None,
            on_enter,
        }
    }

    fn print(text: &str, start: usize) -> Stmt {
        Stmt::Print {
            text: text.to_string(),
            span: Span::new(start, start + text.len() + 2),
        }
    }

    fn quit() -> Stmt {
        Stmt::Quit {
            span: Span::new(0, 0),
        }
    }

    /// Decodes a logic resource into its bytecode and decrypted messages.
    fn decode(resource: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
        let code_len = u16::from_le_bytes([resource[0], resource[1]]) as usize;
        let code = resource[2..2 + code_len].to_vec();
        let section = &resource[2 + code_len..];
        let count = section[0] as usize;
        let table = &section[3..3 + 2 * count];
        let mut text = section[3 + 2 * count..].to_vec();
        logic::xor(&mut text);
        let text_start = 2 + 2 * count;
        let messages = table
            .chunks(2)
            .map(|offset| {
                let offset = u16::from_le_bytes([offset[0], offset[1]]) as usize;
                let start = offset - text_start;
                let end = start + text[start..].iter().position(|&b| b == 0).unwrap();
                text[start..end].to_vec()
            })
            .collect();
        (code, messages)
    }

    #[test]
    fn hello_world() {
        let game = Game {
            rooms: vec![room("hello", vec![print("Hello, World!", 0), quit()])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        let logics = lower(&game).unwrap().logics;
        assert_eq!(logics.len(), 2);

        let (main, messages) = decode(&logics[0]);
        assert_eq!(
            main,
            [
                0xFF, 0xFD, 0x07, 200, 0xFF, 4, 0, 0x0C, 200, 0x12, 1, 0x17, 0, 0x00
            ]
        );
        assert!(messages.is_empty());

        let (code, messages) = decode(&logics[1]);
        assert_eq!(code, [0xFF, 0x07, 5, 0xFF, 4, 0, 0x65, 1, 0x86, 1, 0x00]);
        assert_eq!(messages, [b"Hello, World!"]);
    }

    fn picture(name: &str, used: bool) -> Resource {
        Resource {
            name: name.to_string(),
            path: format!("{name}.agp"),
            path_span: Span::new(0, 0),
            data: vec![0xF0, name.len() as u8, 0xFF],
            used,
        }
    }

    #[test]
    fn only_used_views_are_packaged() {
        let view = |name: &str, used| Resource {
            data: name.as_bytes().to_vec(),
            ..picture(name, used)
        };
        let game = Game {
            rooms: vec![room("r", vec![])],
            pictures: Vec::new(),
            views: vec![view("unused", false), view("ego", true)],
            start_room: 0,
            ego_view: Some(1),
            ego_position: None,
        };
        assert_eq!(lower(&game).unwrap().views, [b"ego"]);
    }

    #[test]
    fn rooms_draw_their_pictures() {
        let mut beach = room("beach", vec![print("Hi", 0)]);
        beach.picture = Some(2);
        let mut cove = room("cove", vec![]);
        cove.picture = Some(0);
        let game = Game {
            rooms: vec![beach, room("plain", vec![]), cove],
            pictures: vec![
                picture("a", true),
                picture("unused", false),
                picture("ccc", true),
            ],
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        let resources = lower(&game).unwrap();
        // Used pictures are numbered from 0 in declaration order.
        assert_eq!(
            resources.pictures,
            [vec![0xF0, 1, 0xFF], vec![0xF0, 3, 0xFF]]
        );

        let (code, _) = decode(&resources.logics[1]);
        assert_eq!(
            code,
            [
                0xFF, 0x07, 5, 0xFF, 12, 0, // if (isset(f5)) {
                0x03, 200, 1, // assignn(v200, 1);
                0x18, 200, 0x19, 200, 0x1B, 200, 0x1A, // load, draw, discard, show
                0x65, 1, // print(m1);
                0x00,
            ]
        );
        let (code, _) = decode(&resources.logics[3]);
        assert_eq!(&code[6..9], &[0x03, 200, 0]);
        // A room without a picture is unchanged from M1.
        let (code, _) = decode(&resources.logics[2]);
        assert_eq!(code, [0xFF, 0x07, 5, 0xFF, 0, 0, 0x00]);
    }

    #[test]
    fn rooms_are_numbered_from_one_in_order() {
        let game = Game {
            rooms: vec![room("a", vec![]), room("b", vec![]), room("c", vec![])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 2,
            ego_view: None,
            ego_position: None,
        };
        let logics = lower(&game).unwrap().logics;
        assert_eq!(logics.len(), 4);
        let (main, _) = decode(&logics[0]);
        assert_eq!(&main[9..11], &[0x12, 3]);
    }

    #[test]
    fn messages_are_shared_within_a_room() {
        let game = Game {
            rooms: vec![room("r", vec![print("a", 0), print("b", 0), print("a", 0)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        let (code, messages) = decode(&lower(&game).unwrap().logics[1]);
        assert_eq!(messages, [b"a", b"b"]);
        assert_eq!(&code[6..12], &[0x65, 1, 0x65, 2, 0x65, 1]);
    }

    #[test]
    fn backslashes_are_escaped() {
        assert_eq!(escape("a\\b\\"), b"a\\\\b\\\\");
        assert_eq!(escape("plain"), b"plain");
    }

    #[test]
    fn percent_is_rejected() {
        for (text, index) in [("%v42", 0), ("100%", 3), ("a %x b %", 2)] {
            let game = Game {
                rooms: vec![room("r", vec![print(text, 10)])],
                pictures: Vec::new(),
                views: Vec::new(),
                start_room: 0,
                ego_view: None,
                ego_position: None,
            };
            let errors = lower(&game).unwrap_err();
            assert_eq!(errors.len(), 1, "{text}");
            assert_eq!(errors[0].message, "`%` cannot be used in an AGI 2 message");
            assert_eq!(errors[0].span, Some(Span::new(11 + index, 12 + index)));
        }
        // Both problems are reported.
        let game = Game {
            rooms: vec![room("r", vec![print("é%", 0)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        assert_eq!(lower(&game).unwrap_err().len(), 2);
    }

    #[test]
    fn unsupported_characters_are_source_located() {
        // The literal "café…" starts at offset 10, so `é` is at 14.
        let game = Game {
            rooms: vec![room("r", vec![print("café…", 10)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        let errors = lower(&game).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "character U+00E9 cannot be used in a message"
        );
        assert_eq!(errors[0].span, Some(Span::new(14, 16)));
        assert_eq!(
            errors[0].notes[1].message,
            "this message contains 1 more unsupported character"
        );

        for text in ["tab\there", "\u{7f}"] {
            let game = Game {
                rooms: vec![room("r", vec![print(text, 0)])],
                pictures: Vec::new(),
                views: Vec::new(),
                start_room: 0,
                ego_view: None,
                ego_position: None,
            };
            assert!(lower(&game).is_err(), "{text:?}");
        }
    }

    #[test]
    fn printable_ascii_is_accepted() {
        let all: String = (' '..='~').filter(|&c| c != '%').collect();
        let game = Game {
            rooms: vec![room("r", vec![print(&all, 0)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        assert!(lower(&game).is_ok());
    }

    #[test]
    fn too_many_messages() {
        let prints = (0..256).map(|n| print(&n.to_string(), 0)).collect();
        let game = Game {
            rooms: vec![room("r", prints)],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        let errors = lower(&game).unwrap_err();
        assert_eq!(
            errors[0].message,
            "too many different messages in one room for AGI"
        );
    }

    #[test]
    fn too_many_rooms() {
        let game = Game {
            rooms: (0..256).map(|n| room(&format!("r{n}"), vec![])).collect(),
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_position: None,
        };
        assert_eq!(
            lower(&game).unwrap_err()[0].message,
            "too many rooms for AGI"
        );
    }
}
