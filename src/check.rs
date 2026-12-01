//! Semantic checks for the implemented language subset, producing a
//! [`Game`].
//!
//! The checker collects multiple independent semantic errors rather than
//! stopping at the first. It may skip invalid subtrees, such as a duplicate
//! handler or an unsupported object, to avoid cascading diagnostics.
//!
//! Resource files are read here, through a caller-supplied function, so that
//! a missing file is reported at its path like other semantic errors. Their
//! contents are left to the target to validate.

use std::collections::HashMap;
use std::io;

use crate::ast::{Call, Expr, Ident, Item, ObjectDecl, Program, Property, ResourceDecl};
use crate::diagnostic::Diagnostic;
use crate::game::{Game, Resource, Room, Stmt};
use crate::source::Span;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Object,
    Room,
    Picture,
}

impl Kind {
    fn noun(self) -> &'static str {
        match self {
            Kind::Object => "object",
            Kind::Room => "room",
            Kind::Picture => "picture",
        }
    }

    /// Whether declarations of this kind are imported resources, which are
    /// not open declarations.
    fn is_resource(self) -> bool {
        matches!(self, Kind::Picture)
    }

    fn article(self) -> &'static str {
        match self {
            Kind::Object => "an",
            Kind::Room | Kind::Picture => "a",
        }
    }
}

type Names<'a> = HashMap<&'a str, (Kind, Span)>;

/// Reads a resource file, given its path as written in the source. The
/// caller resolves the path, which has already been checked to be a plain
/// relative path using `/` separators.
pub type ReadFile<'a> = dyn FnMut(&str) -> io::Result<Vec<u8>> + 'a;

const START_NOTE: &str = "the game starts in the room named by `ego`'s `location` property";

/// Checks a parsed program, reading resource files with `read`. The game is
/// `None` if any diagnostic is an error; warnings do not prevent it.
pub fn check(program: &Program, read: &mut ReadFile) -> (Option<Game>, Vec<Diagnostic>) {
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

    // Pictures by name. A duplicate keeps the first declaration's index; the
    // duplicate itself has already been reported.
    let mut pictures = Vec::new();
    let mut picture_index = HashMap::new();
    for item in &program.items {
        let Item::Picture(decl) = item else { continue };
        picture_index
            .entry(decl.name.name.as_str())
            .or_insert(pictures.len());
        pictures.push(resource(decl, Kind::Picture, read, &mut diagnostics));
    }

    let rooms: Vec<Room> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Room(room) => Some(room),
            Item::Object(_) | Item::Picture(_) => None,
        })
        .map(|room| {
            let mut picture = None;
            let mut picture_set: Option<&Property> = None;
            for property in &room.properties {
                if property.name.name != "picture" {
                    diagnostics.push(
                        Diagnostic::error(format!(
                            "property `{}` is not supported yet",
                            property.name.name
                        ))
                        .with_span(property.name.span)
                        .with_note("only `picture` is supported on rooms so far"),
                    );
                    continue;
                }
                if let Some(first) = picture_set {
                    diagnostics.push(repeated(property, first));
                    continue;
                }
                picture_set = Some(property);
                match resolve(&property.value, "picture", Kind::Picture, &names) {
                    Ok(name) => {
                        let index = picture_index[name];
                        pictures[index].used = true;
                        picture = Some(index);
                    }
                    Err(diagnostic) => diagnostics.push(diagnostic),
                }
            }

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
                picture,
                on_enter,
            }
        })
        .collect();

    for (decl, picture) in program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Picture(decl) => Some(decl),
            _ => None,
        })
        .zip(&pictures)
    {
        if !picture.used {
            diagnostics.push(
                Diagnostic::warning(format!("picture `{}` is never used", decl.name.name))
                    .with_span(decl.name.span)
                    .with_note("it is still checked, but not included in the game"),
            );
        }
    }

    if diagnostics.iter().any(Diagnostic::is_error) {
        return (None, diagnostics);
    }
    let start = start.expect("a start room when there are no errors");
    let start_room = rooms
        .iter()
        .position(|room| room.name == start)
        .expect("start room is declared");
    (
        Some(Game {
            rooms,
            pictures,
            start_room,
        }),
        diagnostics,
    )
}

/// Collects named declarations, reporting names declared more than once.
fn declare<'a>(program: &'a Program, diagnostics: &mut Vec<Diagnostic>) -> Names<'a> {
    let mut names = HashMap::new();
    for item in &program.items {
        let (kind, name): (Kind, &Ident) = match item {
            Item::Object(object) => (Kind::Object, &object.name),
            Item::Room(room) => (Kind::Room, &room.name),
            Item::Picture(picture) => (Kind::Picture, &picture.name),
        };
        match names.get(name.name.as_str()) {
            Some(&(first_kind, first_span)) => {
                let mut diagnostic =
                    Diagnostic::error(format!("`{}` is declared more than once", name.name))
                        .with_span(name.span)
                        .with_note_at(first_span, "first declared here");
                // Resources are not open declarations, so they can never be
                // reopened.
                if first_kind == kind && !kind.is_resource() {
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

/// A property set a second time.
fn repeated(property: &Property, first: &Property) -> Diagnostic {
    Diagnostic::error(format!("`{}` is set more than once", property.name.name))
        .with_span(property.name.span)
        .with_note_at(first.name.span, "first set here")
}

/// Resolves a property value that must name a declaration of kind `want`.
fn resolve<'a>(
    value: &'a Expr,
    property: &str,
    want: Kind,
    names: &Names,
) -> Result<&'a str, Diagnostic> {
    let wrong_kind = |span| {
        Diagnostic::error(format!(
            "`{property}` must name {} {}",
            want.article(),
            want.noun()
        ))
        .with_span(span)
    };
    match value {
        Expr::Name(name) => match names.get(name.name.as_str()) {
            Some(&(kind, _)) if kind == want => Ok(&name.name),
            Some(&(kind, declared)) => Err(wrong_kind(name.span)
                .with_label(format!(
                    "`{}` is {} {}",
                    name.name,
                    kind.article(),
                    kind.noun()
                ))
                .with_note_at(declared, "declared here")),
            None => Err(
                Diagnostic::error(format!("cannot find {} `{}`", want.noun(), name.name))
                    .with_span(name.span),
            ),
        },
        Expr::Str { span, .. } => Err(wrong_kind(*span).with_label("this is a string literal")),
    }
}

/// Checks `ego`'s properties and returns the name of its starting room.
fn start_room<'a>(
    ego: &'a ObjectDecl,
    names: &Names,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a str> {
    let mut location: Option<&Property> = None;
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
        } else if let Some(first) = location {
            diagnostics.push(repeated(property, first));
        } else {
            location = Some(property);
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
    match resolve(&location.value, "location", Kind::Room, names) {
        Ok(room) => Some(room),
        Err(diagnostic) => {
            diagnostics.push(diagnostic.with_note(START_NOTE));
            None
        }
    }
}

/// Checks a resource declaration of kind `kind` and reads its file. The
/// resource's data is empty if the file could not be read; that is reported
/// as an error.
fn resource(
    decl: &ResourceDecl,
    kind: Kind,
    read: &mut ReadFile,
    diagnostics: &mut Vec<Diagnostic>,
) -> Resource {
    let noun = kind.noun();
    let file_note = || {
        format!(
            "{} {noun}'s only property is `file`, the path of its file",
            kind.article()
        )
    };
    let mut file: Option<&Property> = None;
    for property in &decl.properties {
        if property.name.name != "file" {
            diagnostics.push(
                Diagnostic::error(format!("unknown {noun} property `{}`", property.name.name))
                    .with_span(property.name.span)
                    .with_note(file_note()),
            );
        } else if let Some(first) = file {
            diagnostics.push(repeated(property, first));
        } else {
            file = Some(property);
        }
    }

    let mut resource = Resource {
        name: decl.name.name.clone(),
        path: String::new(),
        path_span: decl.name.span,
        data: Vec::new(),
        used: false,
    };
    let Some(file) = file else {
        diagnostics.push(
            Diagnostic::error(format!("{noun} `{}` has no `file`", decl.name.name))
                .with_span(decl.name.span)
                .with_note(file_note()),
        );
        return resource;
    };
    let Expr::Str { value, span } = &file.value else {
        diagnostics.push(
            Diagnostic::error("`file` must be a string literal")
                .with_span(file.value.span())
                .with_note("the path is relative to the directory of this source file"),
        );
        return resource;
    };
    resource.path = value.clone();
    resource.path_span = *span;
    if let Some(diagnostic) = path_problem(value) {
        diagnostics.push(diagnostic.with_span(*span));
        return resource;
    }
    match read(value) {
        Ok(data) => resource.data = data,
        Err(error) => diagnostics.push(
            Diagnostic::error(format!("cannot read `{value}`"))
                .with_span(*span)
                .with_label(error.to_string())
                .with_note("the path is relative to the directory of this source file"),
        ),
    }
    resource
}

/// Reports a resource path that is not a plain relative path, judged the
/// same way on every host. Backslashes cannot occur: string literals reject
/// them. A drive prefix is rejected in any component, not only the first,
/// so that no component can redirect the path when it is joined on Windows.
fn path_problem(path: &str) -> Option<Diagnostic> {
    let drive = |part: &str| matches!(part.as_bytes(), [d, b':', ..] if d.is_ascii_alphabetic());
    let reason = match path.as_bytes() {
        [] => return Some(Diagnostic::error("resource path is empty")),
        [b'/', b'/', ..] => "this is a network (UNC) path",
        [b'/', ..] => "this path starts at the root directory",
        _ if drive(path) => "this path has a drive prefix",
        _ if path.split('/').any(drive) => "a name in this path starts like a drive prefix",
        _ => return None,
    };
    Some(
        Diagnostic::error("resource path must be relative")
            .with_label(reason)
            .with_note(
                "paths are relative to the directory of this source file and use `/` \
                 as the separator, on every platform",
            ),
    )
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

    /// Checks `text` with resource files read from `files`, recording the
    /// paths read.
    fn check_files(text: &str, files: &[(&str, &[u8])]) -> (Option<Game>, Vec<Diagnostic>) {
        let file = SourceFile::new("t.qv", text);
        let tokens = lex(&file).unwrap();
        let mut read = |path: &str| match files.iter().find(|(name, _)| *name == path) {
            Some((_, data)) => Ok(data.to_vec()),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "not found")),
        };
        check(&parse(&file, &tokens).unwrap(), &mut read)
    }

    fn check_text(text: &str) -> Result<Game, Vec<Diagnostic>> {
        match check_files(text, &[("p.agp", b"picture data")]) {
            (Some(game), diagnostics) if diagnostics.is_empty() => Ok(game),
            (None, diagnostics) => Err(diagnostics),
            (Some(_), diagnostics) => panic!("unexpected warnings: {diagnostics:?}"),
        }
    }

    /// The error messages from checking `text`, which must fail.
    fn messages(text: &str) -> Vec<String> {
        check_text(text)
            .unwrap_err()
            .into_iter()
            .filter(Diagnostic::is_error)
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
        assert_eq!(
            messages("object ego { location = p; } picture p { file = \"p.agp\"; }"),
            ["`location` must name a room"]
        );
    }

    const EGO: &str = "object ego { location = r; }\n";

    #[test]
    fn room_picture() {
        let game = check_text(&format!(
            "{EGO}room r {{ picture = p; }} room s {{}} picture p {{ file = \"p.agp\"; }}"
        ))
        .unwrap();
        assert_eq!(game.rooms[0].picture, Some(0));
        assert_eq!(game.rooms[1].picture, None);
        let picture = &game.pictures[0];
        assert_eq!(picture.name, "p");
        assert_eq!(picture.path, "p.agp");
        assert_eq!(picture.data, b"picture data");
        assert!(picture.used);
    }

    #[test]
    fn pictures_are_shared_and_ordered() {
        let files: &[(&str, &[u8])] = &[("a.agp", b"a"), ("../b/c.agp", b"c")];
        let (game, diagnostics) = check_files(
            &format!(
                "{EGO}room r {{ picture = c; }} room s {{ picture = c; }}\n\
                 picture a {{ file = \"a.agp\"; }} picture c {{ file = \"../b/c.agp\"; }}"
            ),
            files,
        );
        let game = game.unwrap();
        assert_eq!(game.rooms[0].picture, Some(1));
        assert_eq!(game.rooms[1].picture, Some(1));
        assert_eq!(game.pictures[1].data, b"c");
        // The unused picture is read, and reported with a warning.
        assert_eq!(game.pictures[0].data, b"a");
        assert!(!game.pictures[0].used);
        assert_eq!(diagnostics.len(), 1);
        assert!(!diagnostics[0].is_error());
        assert_eq!(diagnostics[0].message, "picture `a` is never used");
    }

    #[test]
    fn picture_reference_errors() {
        let room = |value: &str| {
            format!("{EGO}room r {{ picture = {value}; }} picture p {{ file = \"p.agp\"; }}")
        };
        assert_eq!(
            messages(&room("nowhere")),
            ["cannot find picture `nowhere`"]
        );
        let errors = check_text(&room("r")).unwrap_err();
        assert_eq!(errors[0].message, "`picture` must name a picture");
        assert_eq!(errors[0].label.as_deref(), Some("`r` is a room"));
        assert_eq!(
            check_text(&room("ego")).unwrap_err()[0].label.as_deref(),
            Some("`ego` is an object")
        );
        assert_eq!(
            check_text(&room("\"p.agp\"")).unwrap_err()[0]
                .label
                .as_deref(),
            Some("this is a string literal")
        );
        assert_eq!(
            messages(&format!(
                "{EGO}room r {{ picture = p; picture = p; }} picture p {{ file = \"p.agp\"; }}"
            )),
            ["`picture` is set more than once"]
        );
        assert_eq!(
            messages(&format!("{EGO}room r {{ music = m; }}")),
            ["property `music` is not supported yet"]
        );
    }

    #[test]
    fn picture_declaration_errors() {
        let picture = |body: &str| format!("{EGO}room r {{ picture = p; }} picture p {{ {body} }}");
        assert_eq!(messages(&picture("")), ["picture `p` has no `file`"]);
        assert_eq!(
            messages(&picture("file = \"p.agp\"; file = \"p.agp\";")),
            ["`file` is set more than once"]
        );
        assert_eq!(
            messages(&picture("file = \"p.agp\"; size = big;")),
            ["unknown picture property `size`"]
        );
        assert_eq!(
            messages(&picture("file = p;")),
            ["`file` must be a string literal"]
        );
        let errors = check_text(&picture("file = \"missing.agp\";")).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "cannot read `missing.agp`");
        assert_eq!(errors[0].label.as_deref(), Some("not found"));
        let text = picture("file = \"missing.agp\";");
        let literal = text.find("\"missing").unwrap();
        assert_eq!(
            errors[0].span,
            Some(Span::new(literal, literal + "\"missing.agp\"".len()))
        );
    }

    #[test]
    fn resource_paths_must_be_relative() {
        let cases = [
            ("", "resource path is empty", None),
            ("/art/p.agp", "resource path must be relative", Some("root")),
            (
                "//server/share/p.agp",
                "resource path must be relative",
                Some("UNC"),
            ),
            (
                "C:/art/p.agp",
                "resource path must be relative",
                Some("drive"),
            ),
            ("c:p.agp", "resource path must be relative", Some("drive")),
            (
                "art/C:p.agp",
                "resource path must be relative",
                Some("drive"),
            ),
            (
                "art/d:/p.agp",
                "resource path must be relative",
                Some("drive"),
            ),
            ("./p:x.agp", "resource path must be relative", Some("drive")),
            ("art/p:", "resource path must be relative", Some("drive")),
        ];
        for (path, message, label) in cases {
            // The file exists, so only the path itself is wrong.
            let (game, errors) = check_files(
                &format!("{EGO}room r {{ picture = p; }} picture p {{ file = \"{path}\"; }}"),
                &[(path, b"data")],
            );
            assert!(game.is_none(), "{path}");
            assert_eq!(errors.len(), 1, "{path}");
            assert_eq!(errors[0].message, message, "{path}");
            if let Some(label) = label {
                assert!(errors[0].label.as_ref().unwrap().contains(label), "{path}");
            }
        }
        for path in ["p.agp", "art/p.agp", "../art/p.agp", "./1:p.agp"] {
            let (game, _) = check_files(
                &format!("{EGO}room r {{ picture = p; }} picture p {{ file = \"{path}\"; }}"),
                &[(path, b"data")],
            );
            assert!(game.is_some(), "{path}");
        }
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
        // Pictures cannot be reopened, and share the namespace.
        let pictures = "picture p { file = \"p.agp\"; } picture p { file = \"p.agp\"; }";
        let errors = check_text(&format!(
            "object ego {{ location = r; }} room r {{ picture = p; }} {pictures}"
        ))
        .unwrap_err();
        assert_eq!(errors[0].message, "`p` is declared more than once");
        assert_eq!(errors[0].notes.len(), 1);
        assert_eq!(
            messages("object ego { location = r; } room r {} picture r { file = \"p.agp\"; }"),
            ["`r` is declared more than once"]
        );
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
