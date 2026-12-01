//! Semantic checks for the M1 language subset, producing a [`Game`].
//!
//! The checker collects multiple independent semantic errors rather than
//! stopping at the first. It may skip invalid subtrees, such as a duplicate
//! handler or an unsupported object, to avoid cascading diagnostics.

use std::collections::HashMap;

use crate::ast::{Call, Expr, Ident, Item, ObjectDecl, Program};
use crate::diagnostic::Diagnostic;
use crate::game::{Game, Room, Stmt};
use crate::source::Span;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Object,
    Room,
}

const START_NOTE: &str = "the game starts in the room named by `ego`'s `location` property";

/// Checks a parsed program. The game is `None` if any diagnostic is an
/// error; warnings do not prevent it.
pub fn check(program: &Program) -> (Option<Game>, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let names = declare(program, &mut diagnostics);

    let mut ego = None;
    for item in &program.items {
        let Item::Object(object) = item else { continue };
        if object.name.name == "ego" {
            ego.get_or_insert(object);
        } else {
            diagnostics.push(
                Diagnostic::error(format!(
                    "object `{}` is not supported yet",
                    object.name.name
                ))
                .with_span(object.name.span)
                .with_note("only the `ego` object is supported so far"),
            );
        }
    }
    let start = match ego {
        Some(ego) => start_room(ego, &names, &mut diagnostics),
        None => {
            diagnostics
                .push(Diagnostic::error("no `ego` object is declared").with_note(START_NOTE));
            None
        }
    };

    let rooms: Vec<Room> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Room(room) => Some(room),
            Item::Object(_) => None,
        })
        .map(|room| {
            let mut first_enter: Option<Span> = None;
            let mut on_enter = Vec::new();
            for handler in &room.handlers {
                let handler_span = handler.on.to(handler.event.span);
                if handler.event.name != "enter" {
                    diagnostics.push(
                        Diagnostic::error(format!("unknown event `{}`", handler.event.name))
                            .with_span(handler.event.span)
                            .with_note("only `on enter` is supported so far"),
                    );
                    continue;
                }
                if let Some(first) = first_enter {
                    diagnostics.push(
                        Diagnostic::error(format!(
                            "room `{}` has more than one `on enter` handler",
                            room.name.name
                        ))
                        .with_span(handler_span)
                        .with_note_at(first, "first handler is here"),
                    );
                    continue;
                }
                first_enter = Some(handler_span);
                on_enter.extend(
                    handler
                        .body
                        .iter()
                        .filter_map(|call| statement(call, &mut diagnostics)),
                );
            }
            Room {
                name: room.name.name.clone(),
                span: room.name.span,
                on_enter,
            }
        })
        .collect();

    if diagnostics.iter().any(Diagnostic::is_error) {
        return (None, diagnostics);
    }
    let start = start.expect("a start room when there are no errors");
    let start_room = rooms
        .iter()
        .position(|room| room.name == start)
        .expect("start room is declared");
    (Some(Game { rooms, start_room }), diagnostics)
}

/// Collects named declarations, reporting names declared more than once.
fn declare<'a>(
    program: &'a Program,
    diagnostics: &mut Vec<Diagnostic>,
) -> HashMap<&'a str, (Kind, Span)> {
    let mut names = HashMap::new();
    for item in &program.items {
        let (kind, name): (Kind, &Ident) = match item {
            Item::Object(object) => (Kind::Object, &object.name),
            Item::Room(room) => (Kind::Room, &room.name),
        };
        match names.get(name.name.as_str()) {
            Some(&(first_kind, first_span)) => {
                let mut diagnostic =
                    Diagnostic::error(format!("`{}` is declared more than once", name.name))
                        .with_span(name.span)
                        .with_note_at(first_span, "first declared here");
                if first_kind == kind {
                    diagnostic =
                        diagnostic.with_note("reopening declarations is not supported yet");
                }
                diagnostics.push(diagnostic);
            }
            None => {
                names.insert(name.name.as_str(), (kind, name.span));
            }
        }
    }
    names
}

/// Checks `ego`'s properties and returns the name of its starting room.
fn start_room<'a>(
    ego: &'a ObjectDecl,
    names: &HashMap<&str, (Kind, Span)>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a str> {
    let mut location = None;
    for property in &ego.properties {
        if property.name.name != "location" {
            diagnostics.push(
                Diagnostic::error(format!(
                    "property `{}` is not supported yet",
                    property.name.name
                ))
                .with_span(property.name.span)
                .with_note("only `location` is supported on `ego` so far"),
            );
        } else if let Some(first) = location.replace(property) {
            location = Some(first);
            diagnostics.push(
                Diagnostic::error("`location` is set more than once")
                    .with_span(property.name.span)
                    .with_note_at(first.name.span, "first set here"),
            );
        }
    }

    let Some(location) = location else {
        diagnostics.push(
            Diagnostic::error("`ego` has no `location`")
                .with_span(ego.name.span)
                .with_note(START_NOTE),
        );
        return None;
    };
    let not_a_room = |span| {
        Diagnostic::error("`location` must name a room")
            .with_span(span)
            .with_note(START_NOTE)
    };
    match &location.value {
        Expr::Name(room) => match names.get(room.name.as_str()) {
            Some((Kind::Room, _)) => return Some(&room.name),
            Some((Kind::Object, declared)) => diagnostics.push(
                not_a_room(room.span)
                    .with_label(format!("`{}` is an object", room.name))
                    .with_note_at(*declared, "declared here"),
            ),
            None => diagnostics.push(
                Diagnostic::error(format!("cannot find room `{}`", room.name))
                    .with_span(room.span)
                    .with_note(START_NOTE),
            ),
        },
        Expr::Str { span, .. } => {
            diagnostics.push(not_a_room(*span).with_label("this is a string literal"));
        }
    }
    None
}

/// Checks a call to a built-in function and converts it to a statement.
fn statement(call: &Call, diagnostics: &mut Vec<Diagnostic>) -> Option<Stmt> {
    let name = call.callee.name.as_str();
    let expected = match name {
        "print" => 1,
        "quit" => 0,
        _ => {
            diagnostics.push(
                Diagnostic::error(format!("cannot find function `{name}`"))
                    .with_span(call.callee.span)
                    .with_note("the available functions are `print` and `quit`"),
            );
            return None;
        }
    };
    let given = call.args.len();
    if given != expected {
        diagnostics.push(
            Diagnostic::error(format!(
                "`{name}` takes {expected} argument{} but {given} {} given",
                if expected == 1 { "" } else { "s" },
                if given == 1 { "was" } else { "were" },
            ))
            .with_span(call.span),
        );
        return None;
    }
    match (name, call.args.first()) {
        ("print", Some(Expr::Str { value, span })) => Some(Stmt::Print {
            text: value.clone(),
            span: *span,
        }),
        ("print", Some(other)) => {
            diagnostics.push(
                Diagnostic::error("`print` requires a string literal")
                    .with_span(other.span())
                    .with_note("printing other values is not supported yet"),
            );
            None
        }
        _ => Some(Stmt::Quit { span: call.span }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    use crate::parser::parse;
    use crate::source::SourceFile;

    fn check_text(text: &str) -> Result<Game, Vec<Diagnostic>> {
        let file = SourceFile::new("t.qv", text);
        let tokens = lex(&file).unwrap();
        match check(&parse(&file, &tokens).unwrap()) {
            (Some(game), diagnostics) if diagnostics.is_empty() => Ok(game),
            (None, diagnostics) => Err(diagnostics),
            (Some(_), diagnostics) => panic!("unexpected warnings: {diagnostics:?}"),
        }
    }

    fn messages(text: &str) -> Vec<String> {
        check_text(text)
            .unwrap_err()
            .into_iter()
            .map(|d| d.message)
            .collect()
    }

    const HELLO: &str = "object ego { location = hello; }\n\
                         room hello { on enter { print(\"Hello, World!\"); quit(); } }";

    #[test]
    fn hello_world() {
        let game = check_text(HELLO).unwrap();
        assert_eq!(game.start_room, 0);
        assert_eq!(game.rooms.len(), 1);
        let room = &game.rooms[0];
        assert_eq!(room.name, "hello");
        assert!(matches!(
            room.on_enter.as_slice(),
            [Stmt::Print { text, .. }, Stmt::Quit { .. }] if text == "Hello, World!"
        ));
    }

    #[test]
    fn start_room_may_be_declared_later_and_need_not_be_first() {
        let game = check_text(
            "room other {}\nobject ego { location = start; }\nroom start { on enter { quit(); } }",
        )
        .unwrap();
        assert_eq!(game.start_room, 1);
        assert_eq!(game.rooms[1].name, "start");
        assert!(game.rooms[0].on_enter.is_empty());
    }

    #[test]
    fn room_without_handlers() {
        let game = check_text("object ego { location = r; } room r {}").unwrap();
        assert!(game.rooms[0].on_enter.is_empty());
    }

    #[test]
    fn ego_errors() {
        assert_eq!(messages("room r {}"), ["no `ego` object is declared"]);
        assert_eq!(
            messages("object ego {} room r {}"),
            ["`ego` has no `location`"]
        );
        assert_eq!(
            messages("object ego { location = r; location = r; } room r {}"),
            ["`location` is set more than once"]
        );
        assert_eq!(
            messages("object ego { location = nowhere; }"),
            ["cannot find room `nowhere`"]
        );
        assert_eq!(
            messages("object ego { location = \"r\"; } room r {}"),
            ["`location` must name a room"]
        );
        assert_eq!(
            messages("object ego { location = ego; }"),
            ["`location` must name a room"]
        );
        assert_eq!(
            messages("object ego { location = r; view = v; } room r {}"),
            ["property `view` is not supported yet"]
        );
    }

    #[test]
    fn declaration_errors() {
        assert_eq!(
            messages("object ego { location = r; } room r {} room r {}"),
            ["`r` is declared more than once"]
        );
        let errors = check_text("object ego { location = r; } room r {} room r {}").unwrap_err();
        assert_eq!(
            errors[0].notes[1].message,
            "reopening declarations is not supported yet"
        );
        let errors = check_text("object ego { location = r; } room r {} object r {}").unwrap_err();
        assert_eq!(errors[0].notes.len(), 1);
        assert_eq!(
            messages("object ego { location = r; } object key {} room r {}"),
            ["object `key` is not supported yet"]
        );
    }

    #[test]
    fn handler_errors() {
        assert_eq!(
            messages("object ego { location = r; } room r { on exit {} }"),
            ["unknown event `exit`"]
        );
        assert_eq!(
            messages("object ego { location = r; } room r { on enter {} on enter {} }"),
            ["room `r` has more than one `on enter` handler"]
        );
    }

    #[test]
    fn call_errors() {
        let room = |body: &str| {
            format!("object ego {{ location = r; }} room r {{ on enter {{ {body} }} }}")
        };
        assert_eq!(
            messages(&room("prnt(\"x\");")),
            ["cannot find function `prnt`"]
        );
        assert_eq!(
            messages(&room("print();")),
            ["`print` takes 1 argument but 0 were given"]
        );
        assert_eq!(
            messages(&room("print(\"a\", \"b\");")),
            ["`print` takes 1 argument but 2 were given"]
        );
        assert_eq!(
            messages(&room("quit(\"now\");")),
            ["`quit` takes 0 arguments but 1 was given"]
        );
        assert_eq!(
            messages(&room("print(r);")),
            ["`print` requires a string literal"]
        );
    }

    #[test]
    fn collects_multiple_errors() {
        assert_eq!(
            messages("object key {} room r { on exit { f(); } on enter { g(); } }"),
            [
                "object `key` is not supported yet",
                "no `ego` object is declared",
                "unknown event `exit`",
                "cannot find function `g`",
            ]
        );
    }
}
