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

mod methods;
mod scope;
mod traits;
mod verbs;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::io;

use crate::ast::{
    self, AreaDecl, Call, Expr, Handler, Ident, Item, MethodCall, ObjectDecl, Program, Property,
    PropertyType, ResourceDecl, RoomDecl, StrPart,
};
use crate::diagnostic::Diagnostic;
use crate::game::{
    self, Area, Branch, Command, CommandHandler, Coordinate, Direction, EgoQuery, Exit, Frames,
    Game, Handled, Key, KeyHandler, Location, Managed, Object, Palette, Position, Resource, Room,
    Segment, Stmt, Text, Type, Unattached, Verb, VerbHandler, Word,
};
use crate::source::Span;
use scope::Scope;
use traits::{Composed, Composition};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Object,
    Trait,
    Room,
    Area,
    Picture,
    View,
}

impl Kind {
    fn noun(self) -> &'static str {
        match self {
            Kind::Object => "object",
            Kind::Trait => "trait",
            Kind::Room => "room",
            Kind::Area => "area",
            Kind::Picture => "picture",
            Kind::View => "view",
        }
    }

    /// Whether declarations of this kind are imported resources, which are
    /// not open declarations.
    fn is_resource(self) -> bool {
        matches!(self, Kind::Picture | Kind::View)
    }

    fn article(self) -> &'static str {
        match self {
            Kind::Object | Kind::Area => "an",
            Kind::Trait | Kind::Room | Kind::Picture | Kind::View => "a",
        }
    }
}

type Names<'a> = HashMap<&'a str, (Kind, Span)>;

/// Whether an object other than `ego` is managed or unmanaged.
#[derive(Clone, Copy)]
enum Class {
    Managed(ManagedClass),
    /// An unmanaged object, with its index in [`Game::objects`], or `None`
    /// if its declaration has an error, which has been reported.
    Unmanaged(Option<usize>),
    /// What a property stands for in a trait by itself, or `self` in a
    /// trait's method, where either may be meant. Each object's own is checked
    /// for that object.
    Any,
}

/// What location methods need to know about a managed object, from its
/// properties as written, whether or not they have errors.
#[derive(Clone, Copy)]
struct ManagedClass {
    /// Its index in [`Game::managed`], or `None` if its declaration has an
    /// error, which has been reported.
    index: Option<usize>,
    /// Whether it has a `name`, which makes it portable.
    portable: bool,
    /// Whether it has `words`, which the player names it with.
    words: bool,
    /// Whether it has a `view`, and so a position.
    view: bool,
    /// Whether it declares its position.
    positioned: bool,
}

/// What method calls need to know about the game's declarations: every
/// name, the objects other than `ego`, and the rooms.
#[derive(Default)]
struct Objects<'a> {
    names: Names<'a>,
    /// The objects other than `ego` by name, and how each is classified.
    classes: HashMap<&'a str, Class>,
    /// The rooms by name: each one's index in [`Game::rooms`].
    rooms: HashMap<&'a str, usize>,
    /// Whether `ego` declares a view, which its own methods need. It does
    /// for a trait checked by itself, as each object that has the trait is
    /// checked for that.
    ego_drawn: bool,
    /// Where the code being checked is, if it runs before a room has set up
    /// its objects, so that it cannot ask about unmanaged ones.
    unready: Option<&'static str>,
}

/// What statements need to know about the world's declarations, and about
/// the handler they are in.
#[derive(Clone, Copy)]
struct World<'a> {
    names: &'a Names<'a>,
    /// The pictures by name: each one's index in [`Game::pictures`].
    pictures: &'a HashMap<&'a str, usize>,
    /// Whether each picture is assigned by a statement.
    assigned: &'a [Cell<bool>],
    /// The views by name: each one's index in [`Game::views`].
    views: &'a HashMap<&'a str, usize>,
    /// The views `ego` is given by `ego.set_view`, as for
    /// [`Game::ego_views`].
    ego_views: &'a RefCell<Vec<(usize, Span)>>,
    /// Whether `ego` declares a view, as for [`Objects::ego_drawn`].
    ego_drawn: bool,
    /// Whether the statements are in a room's `on draw`, which prepares
    /// the room before it is shown, and so cannot print or show anything.
    drawing: bool,
    /// Whether the statements are in a handler for a command,
    /// where `default()` runs the command's default action.
    commanding: bool,
    /// Whether they are in a method.
    in_method: bool,
    /// Whether a call becomes a copy of the method, and not only checked
    /// because what calls it is checked by itself.
    expanding: bool,
    /// The event of the handler the statements are in, such as `"enter"`,
    /// which says whether `ego.move_to` can be used, or [`VERB_DEFAULT`]
    /// or [`VERB_HANDLER`].
    event: &'static str,
    /// The `with ego.suspend_control` the statements are in, if any.
    suspended: Option<Span>,
}

/// [`World::event`] in a verb's `default` block.
const VERB_DEFAULT: &str = "default";
/// [`World::event`] in a handler for a verb.
const VERB_HANDLER: &str = "verb";

/// Reads resource files and lists directories of frames, given the span of
/// the path's string literal, which says which source file declares it, and
/// a path relative to that file's directory. The caller resolves the path,
/// which has already been checked to be a plain relative path using `/`
/// separators.
///
/// A closure that reads files is a `Files` that cannot list directories.
pub trait Files {
    /// Reads a file of the given kind, which says how much of it to read.
    fn read(&mut self, at: Span, path: &str, kind: FileKind) -> io::Result<Vec<u8>>;

    /// Lists a directory's own entries, in any order.
    fn list(&mut self, _at: Span, _path: &str) -> io::Result<Vec<Entry>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "directories cannot be listed here",
        ))
    }
}

impl<F: FnMut(Span, &str) -> io::Result<Vec<u8>>> Files for F {
    fn read(&mut self, at: Span, path: &str, _: FileKind) -> io::Result<Vec<u8>> {
        self(at, path)
    }
}

/// What a file is read for. A host may read each kind only up to a limit,
/// past which the target rejects the file anyway.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A resource in the target's own format, named by `file`.
    Resource,
    /// An image, one frame of a view declared with `directory`.
    Frame,
}

/// An entry in a directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The entry's name. A name that is not valid Unicode is converted
    /// lossily, which is enough to tell that it is not a frame's.
    pub name: String,
    pub kind: EntryKind,
}

/// What a directory entry is, following symbolic links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file, or a link to one.
    File,
    /// A directory, or a link to one.
    Directory,
    /// A symbolic link to nothing.
    BrokenLink,
    /// Anything else, such as a FIFO or a device.
    Special,
    /// What it is could not be found, for the reason given. This is an
    /// error only if the entry is named like a frame.
    Unknown(String),
}

/// The fragments of an open declaration, in declaration order, and the
/// index in [`Tree::areas`] of the innermost area its first fragment is in.
struct Merged<'a, T> {
    fragments: Vec<&'a T>,
    /// The first fragment's name.
    first: Span,
    area: Option<usize>,
}

impl<'a, T> Merged<'a, T> {
    fn first(&self) -> &'a T {
        self.fragments[0]
    }
}

/// Adds `decl`, named `name` and declared in `area`, to `list`, which
/// `index` indexes by name: as a declaration of its own, or as a fragment of
/// one already there. Returns its index, and, if it is a fragment in another
/// area than the first declaration, the first declaration's name and area.
fn merge<'a, T>(
    list: &mut Vec<Merged<'a, T>>,
    index: &mut HashMap<&'a str, usize>,
    name: &'a Ident,
    decl: &'a T,
    area: Option<usize>,
) -> (usize, Option<(Span, Option<usize>)>) {
    let mut misplaced = None;
    let at = *index.entry(&name.name).or_insert_with(|| {
        list.push(Merged {
            fragments: Vec::new(),
            first: name.span,
            area,
        });
        list.len() - 1
    });
    let merged = &mut list[at];
    if merged.area != area {
        misplaced = Some((merged.first, merged.area));
    }
    merged.fragments.push(decl);
    (at, misplaced)
}

/// A program's areas and rooms, wherever they are declared, each with all
/// of its fragments, in the order of their first declarations. An area
/// comes before the areas nested in it.
#[derive(Default)]
struct Tree<'a> {
    areas: Vec<Merged<'a, AreaDecl>>,
    rooms: Vec<Merged<'a, RoomDecl>>,
    /// Indexes into `areas` and `rooms` by name.
    area_index: HashMap<&'a str, usize>,
    room_index: HashMap<&'a str, usize>,
}

impl<'a> Tree<'a> {
    /// Merges the fragments of the program's areas and rooms, reporting
    /// fragments that are not in the same area as the first.
    fn new(program: &'a Program, diagnostics: &mut Vec<Diagnostic>) -> Self {
        let mut tree = Tree::default();
        tree.add(&program.items, None, diagnostics);
        tree
    }

    /// Adds the areas and rooms among `items`, which are in `area`. Areas
    /// nest at most as deeply as the parser allows.
    fn add(&mut self, items: &'a [Item], area: Option<usize>, diagnostics: &mut Vec<Diagnostic>) {
        for item in items {
            match item {
                Item::Room(room) => {
                    let (_, first) = merge(
                        &mut self.rooms,
                        &mut self.room_index,
                        &room.name,
                        room,
                        area,
                    );
                    if let Some((span, expected)) = first {
                        let diagnostic =
                            self.misplaced(Kind::Room, &room.name, span, expected, area);
                        diagnostics.push(diagnostic);
                    }
                }
                Item::Area(decl) => {
                    let (index, first) = merge(
                        &mut self.areas,
                        &mut self.area_index,
                        &decl.name,
                        decl,
                        area,
                    );
                    if let Some((span, expected)) = first {
                        let diagnostic =
                            self.misplaced(Kind::Area, &decl.name, span, expected, area);
                        diagnostics.push(diagnostic);
                    }
                    // A misplaced fragment is still merged, so that what is
                    // declared in it is checked without further errors.
                    self.add(&decl.items, Some(index), diagnostics);
                }
                // Loading a program replaces its imports by the files
                // they import, so the checker never sees one.
                Item::Object(_)
                | Item::Trait(_)
                | Item::Picture(_)
                | Item::View(_)
                | Item::Verb(_)
                | Item::Binding(_)
                | Item::Use(_) => {}
            }
        }
    }

    /// The areas a room or area in `area` is in, outermost first: `area`
    /// and the areas enclosing it.
    fn chain(&self, area: Option<usize>) -> Vec<usize> {
        let mut chain: Vec<usize> =
            std::iter::successors(area, |&index| self.areas[index].area).collect();
        chain.reverse();
        chain
    }

    /// An error for a fragment of a room or area declared in `area`, whose
    /// first declaration, at `first`, is in `expected`.
    fn misplaced(
        &self,
        kind: Kind,
        name: &Ident,
        first: Span,
        expected: Option<usize>,
        area: Option<usize>,
    ) -> Diagnostic {
        let place = |area: Option<usize>| match area {
            Some(index) => format!("in area `{}`", self.areas[index].first().name.name),
            None => "at the top level".to_string(),
        };
        Diagnostic::error(format!(
            "{} `{}` is reopened {}",
            kind.noun(),
            name.name,
            place(area)
        ))
        .with_span(name.span)
        .with_note_at(first, format!("first declared {} here", place(expected)))
        .with_note(format!(
            "all of {} {}'s fragments must be at the top level, or all directly in the same area",
            kind.article(),
            kind.noun()
        ))
    }
}

/// The bodies of a room's or area's handlers for one event, one from each
/// fragment that has one, in declaration order.
#[derive(Default)]
struct Handlers(Vec<Vec<Stmt>>);

impl Handlers {
    /// The statements that run them all, in order. The body of each of
    /// several handlers is a block, so that its local bindings end with it.
    fn into_stmts(self) -> Vec<Stmt> {
        let mut bodies = self.0;
        if bodies.len() <= 1 {
            return bodies.pop().unwrap_or_default();
        }
        bodies
            .into_iter()
            .map(|body| Stmt::Block { body })
            .collect()
    }
}

/// What an object is, for checking its handlers.
#[derive(Clone, Copy)]
enum Owner {
    Ego,
    Unmanaged,
    /// A trait, checked by itself.
    Trait,
    /// A managed object, and its index in [`Game::managed`], if it has no
    /// errors.
    Managed(Option<usize>),
}

/// What a trait's handlers can do with `self`: whatever some object could.
/// Only a managed object can have handlers. Each object that has the trait is
/// checked for what it lacks. Its index
/// stands for no object, so that what uses it is checked in full, and only
/// ends up in [`Game::unattached`].
const ANY_OBJECT: ManagedClass = ManagedClass {
    index: Some(game::ANY),
    portable: true,
    words: true,
    view: true,
    positioned: true,
};

const ANY_CLASS: Class = Class::Managed(ANY_OBJECT);

/// `names`, with the properties of a trait that stand for a declaration.
fn with_symbols<'a>(names: &Names<'a>, composed: &'a Composed) -> Names<'a> {
    let mut names = names.clone();
    let symbols = composed.symbols.iter();
    names.extend(symbols.map(|symbol| (symbol.name.as_str(), (symbol.kind, symbol.span))));
    names
}

/// `names` and `views`, with `self` and the properties of the trait
/// `composed`, for checking it by itself.
fn trait_names<'a>(
    names: &Names<'a>,
    views: &HashMap<&'a str, usize>,
    composed: &'a Composed,
) -> (Names<'a>, HashMap<&'a str, usize>) {
    let mut names = with_symbols(names, composed);
    names.insert("self", (Kind::Object, composed.span));
    let mut views = views.clone();
    let symbols = composed.symbols.iter();
    let symbols = symbols.filter(|symbol| symbol.kind == Kind::View);
    views.extend(symbols.map(|symbol| (symbol.name.as_str(), game::ANY)));
    (names, views)
}

/// Says that a diagnostic about something in trait `source` is about object
/// `composed`, which has it.
fn given(found: Diagnostic, composed: &Composed, source: &str) -> Diagnostic {
    found.with_note_at(
        composed.span,
        format!(
            "this is for object `{}`, which has trait `{source}`",
            composed.name
        ),
    )
}

/// The same for one in a property's value, if a trait of `composed` gives it
/// that property.
fn given_property(found: Diagnostic, composed: &Composed) -> Diagnostic {
    let source = composed.fragments.iter().find_map(|fragment| {
        let properties = fragment.decl.properties.iter();
        let mut values =
            properties.flat_map(|property| std::iter::once(&property.value).chain(&property.more));
        fragment
            .source
            .filter(|_| values.any(|value| Some(value.span()) == found.span))
    });
    match source {
        Some(source) => given(found, composed, source),
        None => found,
    }
}

/// An error for a name used as an object's, which is not declared.
#[cold]
#[inline(never)]
fn no_object(name: &Ident) -> Diagnostic {
    let error =
        Diagnostic::error(format!("cannot find object `{}`", name.name)).with_span(name.span);
    if name.name == "self" {
        error.with_note("`self` can only be used in an object or a trait")
    } else {
        error
    }
}

/// Reports a handler of `ego` or of an unmanaged object, which the player
/// cannot name.
fn not_commanded(
    object: &ObjectDecl,
    handler: &Handler,
    owner: Owner,
    declared: &verbs::Declared,
) -> Diagnostic {
    let event = handler.event.name.as_str();
    if event == "key" {
        return key_in_object(handler);
    }
    if ROOM_EVENTS.contains(&event) {
        return room_event_in_object(handler);
    }
    if event == "inventory" {
        return verbs::on_inventory(handler);
    }
    if !declared.responds(event) {
        return Diagnostic::error(format!("unknown event or verb `{event}`"))
            .with_span(handler.event.span)
            .with_note("objects have `on take` and `on drop` handlers, and one for each verb");
    }
    let span = handler.on.to(handler.event.span);
    match owner {
        Owner::Unmanaged => Diagnostic::error(format!(
            "unmanaged object `{}` cannot have an `on {event}` handler",
            object.name.name
        ))
        .with_span(span)
        .with_note_at(
            object
                .modifier
                .map_or(object.name.span, |modifier| modifier.span),
            "declared unmanaged here",
        )
        .with_note(
            "the player can only name managed objects; an unmanaged object is \
             decoration that `show` displays",
        ),
        _ => Diagnostic::error(format!("`ego` cannot have an `on {event}` handler"))
            .with_span(span)
            .with_note("`ego` is the player, whom commands cannot name"),
    }
}

const ONE_HANDLER_NOTE: &str =
    "a room or area can have one handler for each event in each of its fragments";

/// Reports an `on key` handler in an object.
fn key_in_object(handler: &Handler) -> Diagnostic {
    Diagnostic::error("`on key` is not supported in objects")
        .with_span(handler.on.to(handler.event.span))
        .with_note(
            "a room or area handles a key, in every room the player can be in when it is pressed",
        )
}

/// The events of scripted motion's ends, which name the object.
const END_EVENTS: [&str; 2] = ["walk_end", "play_end"];

/// Those and contact, which name the object too, and which only rooms and
/// areas handle.
const ROOM_EVENTS: [&str; 3] = ["walk_end", "play_end", "touch"];

/// Reports a handler of one of [`ROOM_EVENTS`] in an object, even `ego`.
fn room_event_in_object(handler: &Handler) -> Diagnostic {
    let event = &handler.event.name;
    let of = if event == "touch" { "OBJECT" } else { "ego" };
    Diagnostic::error(format!("`on {event}` is not supported in objects"))
        .with_span(handler.on.to(handler.event.span))
        .with_note(format!(
            "write `on {event}({of})` in a room, or in an area for all its rooms"
        ))
}

/// Whose walk or play an end handler is for.
enum Ended {
    Ego,
    /// An unmanaged object, with its index in [`Game::objects`], or `None`
    /// if its declaration has an error, which has been reported.
    Object(Option<usize>),
}

/// Checks an `on EVENT` handler, one of [`END_EVENTS`], of a fragment of
/// `owner`, such as "room `beach`", apart from its body, and returns whose
/// event it handles, or `None` after an error. `seen` is where the fragment
/// already has one for each event and object.
fn end_handler<'a>(
    handler: &'a Handler,
    event: &'static str,
    owner: &str,
    seen: &mut HashMap<(&'static str, &'a str), Span>,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Ended> {
    let span = handler.on.to(handler.event.span);
    let values = handler.args.as_ref().map_or(&[][..], |args| &args.values);
    let name = match values {
        [Expr::Name(name)] if name.name == "ego" || event == "walk_end" => name,
        [other] => {
            let walks = event == "walk_end";
            diagnostics.push(
                Diagnostic::error(format!(
                    "`on {event}` takes {}",
                    if walks { "an object" } else { "`ego`" }
                ))
                .with_span(other.span())
                .with_note(if walks {
                    "write `on walk_end(ego)`, or the name of an unmanaged object"
                } else {
                    "only `ego` can play a loop so far"
                }),
            );
            return None;
        }
        _ => {
            diagnostics.push(
                Diagnostic::error(format!(
                    "`on {event}` needs the object whose {} ends",
                    event.trim_end_matches("_end")
                ))
                .with_span(handler.args.as_ref().map_or(handler.event.span, |a| a.span))
                .with_note(format!("write `on {event}(ego)`")),
            );
            return None;
        }
    };
    let ended = if name.name != "ego" {
        let what = "`on walk_end`";
        Ended::Object(walking_object(name, what, name.span, objects, diagnostics)?)
    } else if objects.ego_drawn {
        Ended::Ego
    } else {
        let what = format!("`on {event}(ego)`");
        ego_not_drawn(&what, span, &objects.names, diagnostics);
        return None;
    };
    if let Some(&first) = seen.get(&(event, name.name.as_str())) {
        diagnostics.push(
            Diagnostic::error(format!(
                "{owner} has more than one `on {event}({})` handler",
                name.name
            ))
            .with_span(span)
            .with_note_at(first, "first handler is here")
            .with_note(ONE_HANDLER_NOTE),
        );
        return None;
    }
    seen.insert((event, name.name.as_str()), span);
    Some(ended)
}

/// Resolves `name`, which is not `ego`, to an unmanaged object, which can
/// walk, for `what`, a method or an event. The object's index is `None` if
/// its declaration has an error, which has been reported. An object that is
/// managed is reported at `span`, and a name that is not an object's where it
/// is.
fn walking_object(
    name: &Ident,
    what: &str,
    span: Span,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Option<usize>> {
    let error = match objects.names.get(name.name.as_str()) {
        Some(&(Kind::Object, declared)) => match objects.classes.get(name.name.as_str()) {
            Some(&Class::Unmanaged(index)) => return Some(index),
            Some(&Class::Any) => return Some(Some(game::ANY)),
            _ => Diagnostic::error(format!("{what} needs an unmanaged object"))
                .with_span(span)
                .with_note_at(declared, format!("`{}` is a managed object", name.name))
                .with_note(
                    "a managed object stays at its place in the world; an object that walks is \
                     declared `unmanaged object`",
                ),
        },
        Some(&(kind, declared)) => Diagnostic::error(format!("{what} needs an object"))
            .with_span(name.span)
            .with_label(format!(
                "`{}` is {} {}",
                name.name,
                kind.article(),
                kind.noun()
            ))
            .with_note_at(declared, "declared here"),
        None => no_object(name),
    };
    diagnostics.push(error);
    None
}

/// Checks an `on touch` handler of a fragment of `owner`, such as "room
/// `beach`", apart from its body, and returns the unmanaged object it is for,
/// or `None` after an error. As for [`walking_object`], the object's index is
/// `None` if its declaration has an error. `seen` is where the fragment
/// already has one for each object.
fn touch_handler<'a>(
    handler: &'a Handler,
    owner: &str,
    seen: &mut HashMap<&'a str, Span>,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Option<usize>> {
    const NOTE: &str = "write `on touch(OBJECT)`, with the name of an unmanaged object";
    let span = handler.on.to(handler.event.span);
    let values = handler.args.as_ref().map_or(&[][..], |args| &args.values);
    let name = match values {
        [Expr::Name(name)] if name.name == "ego" => {
            diagnostics.push(
                Diagnostic::error("`on touch` cannot be used with `ego`")
                    .with_span(name.span)
                    .with_note("it runs when `ego` and the object it names begin to touch")
                    .with_note(NOTE),
            );
            return None;
        }
        [Expr::Name(name)] => name,
        [other] => {
            diagnostics.push(
                Diagnostic::error("`on touch` takes an object")
                    .with_span(other.span())
                    .with_note(NOTE),
            );
            return None;
        }
        _ => {
            diagnostics.push(
                Diagnostic::error("`on touch` needs the object that `ego` touches")
                    .with_span(handler.args.as_ref().map_or(handler.event.span, |a| a.span))
                    .with_note(NOTE),
            );
            return None;
        }
    };
    let object = walking_object(name, "`on touch`", name.span, objects, diagnostics)?;
    if !objects.ego_drawn {
        ego_not_drawn("`on touch`", span, &objects.names, diagnostics);
        return None;
    }
    if let Some(&first) = seen.get(name.name.as_str()) {
        diagnostics.push(
            Diagnostic::error(format!(
                "{owner} has more than one `on touch({})` handler",
                name.name
            ))
            .with_span(span)
            .with_note_at(first, "first handler is here")
            .with_note(ONE_HANDLER_NOTE),
        );
        return None;
    }
    seen.insert(name.name.as_str(), span);
    Some(object)
}

const KEYS_NOTE: &str = "the keys are `F1` to `F10`";

/// Reports the arguments of a handler whose event takes none.
fn no_args(handler: &Handler, diagnostics: &mut Vec<Diagnostic>) {
    if let Some(args) = &handler.args {
        diagnostics.push(
            Diagnostic::error(format!("`on {}` takes no arguments", handler.event.name))
                .with_span(args.span)
                .with_note(
                    "only `on key`, `on walk_end`, `on play_end` and `on touch` take an argument",
                ),
        );
    }
}

/// The key an `on key` handler handles, and where it is written.
fn handler_key(handler: &Handler) -> Result<(Key, Span), Diagnostic> {
    let needs = |span| {
        Diagnostic::error("`on key` needs a key")
            .with_span(span)
            .with_note("write the key in parentheses, such as `on key(F6)`")
            .with_note(KEYS_NOTE)
    };
    let Some(args) = &handler.args else {
        return Err(needs(handler.event.span));
    };
    let [value, rest @ ..] = args.values.as_slice() else {
        return Err(needs(args.span));
    };
    if let Some(extra) = rest.first() {
        return Err(Diagnostic::error("`on key` takes one key")
            .with_span(extra.span())
            .with_note("a handler for several keys is written once for each key"));
    }
    let Expr::Name(name) = value else {
        return Err(Diagnostic::error("expected a key name")
            .with_span(value.span())
            .with_note("a key is written as its name, such as `on key(F6)`")
            .with_note(KEYS_NOTE));
    };
    match Key::named(&name.name) {
        Some(key) => Ok((key, name.span)),
        None => Err(Diagnostic::error(format!("unknown key `{}`", name.name))
            .with_span(name.span)
            .with_note(KEYS_NOTE)),
    }
}

/// The `on key` handlers of a room or area, as they are collected: for each
/// key, where it is first handled, and the bodies of its handlers.
#[derive(Default)]
struct KeyHandlers(BTreeMap<Key, (Span, Handlers)>);

impl KeyHandlers {
    /// Checks an `on key` handler of a fragment of `owner`, such as
    /// "room `beach`", whose body `check` checks. `seen` holds the keys the
    /// fragment already handles.
    fn add(
        &mut self,
        handler: &Handler,
        owner: &str,
        seen: &mut HashMap<Key, Span>,
        check: impl FnOnce(&mut Vec<Diagnostic>) -> Vec<Stmt>,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let (key, span) = match handler_key(handler) {
            Ok(key) => key,
            Err(diagnostic) => {
                diagnostics.push(diagnostic);
                return;
            }
        };
        if let Some(&first) = seen.get(&key) {
            diagnostics.push(
                Diagnostic::error(format!(
                    "{owner} has more than one `on key({})` handler",
                    key.name()
                ))
                .with_span(span)
                .with_note_at(first, "first handler is here")
                .with_note(
                    "a room or area can have one `on key` handler for each key in each of its \
                     fragments",
                ),
            );
            return;
        }
        seen.insert(key, span);
        let body = check(diagnostics);
        self.0
            .entry(key)
            .or_insert_with(|| (span, Handlers::default()))
            .1
            .0
            .push(body);
    }

    /// The handlers, in ascending key order.
    fn into_handlers(self) -> Vec<KeyHandler> {
        self.0
            .into_iter()
            .map(|(key, (span, handlers))| KeyHandler {
                key,
                span,
                body: handlers.into_stmts(),
            })
            .collect()
    }
}

/// A room's or an area's handlers for commands, in the order each command is
/// first handled.
#[derive(Default)]
struct CommandHandlers(Vec<(Handled, Span, Handlers)>);

impl CommandHandlers {
    /// Adds a fragment's handler for `command`, at `span`, with its checked
    /// `body`.
    fn add(&mut self, command: Handled, span: Span, mut body: Vec<Stmt>, verbs: &[Verb]) {
        if let Handled::Verb(verb) = command {
            end_after_default(&mut body, &verbs[verb].default);
        }
        let at = self.0.iter().position(|&(handled, ..)| handled == command);
        let at = at.unwrap_or_else(|| {
            self.0.push((command, span, Handlers::default()));
            self.0.len() - 1
        });
        self.0[at].2.0.push(body);
    }

    fn into_handlers(self) -> Vec<CommandHandler> {
        self.0
            .into_iter()
            .map(|(command, span, handlers)| CommandHandler {
                command,
                span,
                body: handlers.into_stmts(),
            })
            .collect()
    }
}

const START_NOTE: &str = "the game starts in the room named by `ego`'s `location` property";

/// Checks a parsed program, reading resource files with `read`. The game is
/// `None` if any diagnostic is an error; warnings do not prevent it.
pub fn check(program: &Program, read: &mut dyn Files) -> (Option<Game>, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let tree = Tree::new(program, &mut diagnostics);
    let names = declare(program, &tree, &mut diagnostics);
    let composition = traits::compose(program, &names, &mut diagnostics);
    let composing = diagnostics.len();
    let (game, mut diagnostics) =
        check_composed(program, &tree, names, &composition, read, diagnostics);
    // A property without a value has been reported, so nothing more is said
    // where `self.NAME` stands for it.
    let mut index = 0;
    diagnostics.retain(|found| {
        index += 1;
        index <= composing
            || found
                .span
                .is_none_or(|span| !composition.unresolved.contains(&span))
    });
    // What a trait gives several objects has the same errors in each.
    crate::diagnostic::dedupe(&mut diagnostics);
    (game, diagnostics)
}

fn check_composed<'a>(
    program: &'a Program,
    tree: &'a Tree<'a>,
    names: Names<'a>,
    composition: &'a Composition<'a>,
    read: &mut dyn Files,
    mut diagnostics: Vec<Diagnostic>,
) -> (Option<Game>, Vec<Diagnostic>) {
    // Resources by kind. A duplicate name keeps the first declaration's
    // index; the duplicate itself has already been reported.
    let mut pictures = Resources::default();
    let mut views = Resources::default();
    // Bindings are only added to the game if every one is valid, so their
    // indexes match the scope's.
    let area_decls: Vec<&[&AreaDecl]> = tree
        .areas
        .iter()
        .map(|area| area.fragments.as_slice())
        .collect();
    let room_decls: Vec<&[&RoomDecl]> = tree
        .rooms
        .iter()
        .map(|room| room.fragments.as_slice())
        .collect();
    let mut scope = Scope::new(program, composition, &area_decls, &room_decls);
    for item in &program.items {
        match item {
            Item::Picture(decl) => pictures.add(decl, Kind::Picture, read, &mut diagnostics),
            Item::View(decl) => views.add(decl, Kind::View, read, &mut diagnostics),
            Item::Verb(_)
            | Item::Binding(_)
            | Item::Object(_)
            | Item::Trait(_)
            | Item::Room(_)
            | Item::Area(_)
            | Item::Use(_) => {}
        }
    }

    // Objects, each with its own fragments and what its traits give it, in
    // the order of their first declarations.
    let decls = |composed: &'a Composed<'a>| -> Vec<&'a ObjectDecl> {
        let fragments = composed.fragments.iter();
        fragments.map(|fragment| &fragment.decl).collect()
    };
    let object_decls: Vec<Vec<&ObjectDecl>> = composition.objects.iter().map(decls).collect();
    let trait_decls: Vec<Vec<&ObjectDecl>> = composition.traits.iter().map(decls).collect();
    // Whether `ego` is drawn, for the objects that can be dropped at its
    // feet.
    let ego_drawn = object_decls
        .iter()
        .filter(|fragments| fragments[0].name.name == "ego")
        .flatten()
        .flat_map(|fragment| &fragment.properties)
        .any(|property| property.name.name == "view");
    let mut ego = None;
    let mut objects = Vec::new();
    let mut managed = Vec::new();
    let mut object_index = HashMap::new();
    // What each object is, for checking its handlers once the global
    // bindings are known.
    let mut owners: Vec<(&[&ObjectDecl], &Composed, Owner)> = Vec::new();
    // Traits come first, so that an error in one is reported there.
    for (fragments, composed) in trait_decls.iter().zip(&composition.traits) {
        let names = with_symbols(&names, composed);
        check_trait(fragments, &names, &tree.room_index, &mut diagnostics);
        owners.push((fragments, composed, Owner::Trait));
    }
    for (fragments, composed) in object_decls.iter().zip(&composition.objects) {
        let name = fragments[0].name.name.as_str();
        if name == "ego" {
            owners.push((fragments, composed, Owner::Ego));
            for modifier in fragments.iter().filter_map(|fragment| fragment.modifier) {
                diagnostics.push(
                    Diagnostic::error(format!("`ego` cannot be declared `{}`", modifier.word()))
                        .with_span(modifier.span)
                        .with_note("`ego` is the player, and is neither managed nor unmanaged"),
                );
            }
            ego = Some(fragments.as_slice());
        } else if classify(fragments, &mut diagnostics) {
            let before = diagnostics.len();
            let checked = check_managed(
                fragments,
                &names,
                &tree.room_index,
                ego_drawn,
                &mut views,
                &mut diagnostics,
            );
            let found = diagnostics.split_off(before);
            let found = found.into_iter();
            diagnostics.extend(found.map(|found| given_property(found, composed)));
            let index = checked.map(|checked| {
                managed.push(checked);
                managed.len() - 1
            });
            owners.push((fragments, composed, Owner::Managed(index)));
            let has = |name: &str| {
                fragments
                    .iter()
                    .flat_map(|fragment| &fragment.properties)
                    .any(|property| property.name.name == name)
            };
            object_index.insert(
                name,
                Class::Managed(ManagedClass {
                    index,
                    portable: has("name"),
                    words: has("words"),
                    view: has("view"),
                    positioned: has("x") || has("y"),
                }),
            );
        } else {
            owners.push((fragments, composed, Owner::Unmanaged));
            let checked = check_object(fragments, composed, &names, &mut views, &mut diagnostics);
            let index = checked.map(|checked| {
                objects.push(checked);
                objects.len() - 1
            });
            object_index.insert(name, Class::Unmanaged(index));
        }
    }

    // One word cannot name two objects.
    let mut named: HashMap<&str, (&Managed, Span)> = HashMap::new();
    for object in &managed {
        for word in &object.words {
            match named.get(word.text.as_str()) {
                Some(&(first, span)) => diagnostics.push({
                    let error = Diagnostic::error(format!(
                        "word `{}` already names object `{}`",
                        word.text, first.name
                    ));
                    let error = if span == word.span {
                        // The trait's word cannot be both objects'.
                        error.with_span(object.span).with_note_at(
                            span,
                            "a trait of both gives them this word; give each `words` of its own",
                        )
                    } else {
                        error
                            .with_span(word.span)
                            .with_note_at(span, format!("given to `{}` here", first.name))
                    };
                    error.with_note("one word cannot name two objects, without regard to case")
                }),
                None => {
                    named.insert(&word.text, (object, word.span));
                }
            }
        }
    }

    let verbs::Checked {
        verbs: verb_decls,
        added,
        declared,
    } = verbs::check(program, &managed, &mut diagnostics);

    // Global initializers can test where objects are, so objects are
    // classified first.
    scope.set_objects(Objects {
        names: names.clone(),
        classes: object_index,
        rooms: tree.room_index.clone(),
        ego_drawn,
        unready: Some("the initializer of a global binding"),
    });
    let mut globals = scope.globals(program, composition, &mut diagnostics);
    for fragment in ego.into_iter().flatten() {
        let firsts = fragment.firsts.iter().map(|first| &first.name);
        for name in fragment.bindings.iter().map(|b| &b.name).chain(firsts) {
            diagnostics.push(ego_binding(name));
        }
    }
    scope.set_unready(None);
    let picture_index = pictures.index.clone();
    let assigned = vec![Cell::new(false); pictures.list.len()];
    let view_index = views.index.clone();
    let ego_views = RefCell::new(Vec::new());
    let world = World {
        names: &names,
        pictures: &picture_index,
        assigned: &assigned,
        views: &view_index,
        ego_views: &ego_views,
        ego_drawn,
        drawing: false,
        commanding: false,
        in_method: false,
        expanding: true,
        event: "",
        suspended: None,
    };
    let ego = match ego {
        Some(ego) => check_ego(ego, &names, &mut views, &mut diagnostics),
        None => {
            diagnostics
                .push(Diagnostic::error("no `ego` object is declared").with_note(START_NOTE));
            Ego::default()
        }
    };

    // Methods come before every handler that can call them.
    let mut unattached = methods::check(composition, &mut scope, &world, &mut diagnostics);

    // Verbs are top-level declarations, so their `default` blocks see the
    // global bindings declared before them. They come before every
    // handler that can run them.
    let verbs: Vec<Verb> = verb_decls
        .into_iter()
        .map(|verb| {
            scope.enter_verb();
            let world = World {
                event: VERB_DEFAULT,
                ..world
            };
            Verb {
                name: verb.name.to_string(),
                span: verb.span,
                sentences: verb.sentences,
                default: handler_body(&verb.default.body, &mut scope, &world, &mut diagnostics),
                locals: scope.locals(),
            }
        })
        .collect();

    // Areas are checked before rooms, and each area before the areas
    // nested in it, which can use its bindings.
    let areas: Vec<Area> = tree
        .areas
        .iter()
        .enumerate()
        .map(|(index, area)| {
            let decl = area.first();
            scope.enter_area(tree.chain(Some(index)));
            scope.set_unready(Some("the initializer of an area's binding"));
            let bindings = area
                .fragments
                .iter()
                .flat_map(|fragment| ast_bindings(&fragment.items))
                .filter_map(|binding| scope.area_binding(binding, &mut diagnostics))
                .collect();
            scope.set_unready(None);
            // Each fragment may have one handler for each event, and they
            // all run, in declaration order.
            let mut on_enter = Handlers::default();
            let mut on_exit = Handlers::default();
            let mut on_key = KeyHandlers::default();
            let mut on_end: [Vec<Vec<Stmt>>; 2] = Default::default();
            let mut on_object_walk_end = Vec::new();
            let mut on_touch = Vec::new();
            let mut on_command = CommandHandlers::default();
            let owner = format!("area `{}`", decl.name.name);
            for fragment in &area.fragments {
                let mut handlers: [Option<Span>; 2] = Default::default();
                let mut keys = HashMap::new();
                let mut ends_seen = HashMap::new();
                let mut touches_seen = HashMap::new();
                let mut commands_seen = HashMap::new();
                for handler in &fragment.handlers {
                    let handler_span = handler.on.to(handler.event.span);
                    let event = handler.event.name.as_str();
                    if event == "key" {
                        on_key.add(
                            handler,
                            &owner,
                            &mut keys,
                            |diagnostics| {
                                let world = World {
                                    event: "key",
                                    ..world
                                };
                                handler_body(&handler.body, &mut scope, &world, diagnostics)
                            },
                            &mut diagnostics,
                        );
                        continue;
                    }
                    if let Some(end) = END_EVENTS.iter().position(|&end| end == event) {
                        let event = END_EVENTS[end];
                        let ended = end_handler(
                            handler,
                            event,
                            &owner,
                            &mut ends_seen,
                            scope.objects(),
                            &mut diagnostics,
                        );
                        if let Some(ended) = ended {
                            let world = World { event, ..world };
                            let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                            match ended {
                                Ended::Ego => on_end[end].push(body),
                                Ended::Object(object) => {
                                    on_object_walk_end.extend(object.map(|object| (object, body)));
                                }
                            }
                        }
                        continue;
                    }
                    if event == "touch" {
                        let object = touch_handler(
                            handler,
                            &owner,
                            &mut touches_seen,
                            scope.objects(),
                            &mut diagnostics,
                        );
                        if let Some(object) = object {
                            let world = World {
                                event: "touch",
                                ..world
                            };
                            let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                            on_touch.extend(object.map(|object| (object, body)));
                        }
                        continue;
                    }
                    if declared.responds(event) {
                        let command = verbs::room_handler(
                            handler,
                            &owner,
                            &declared,
                            &mut commands_seen,
                            &mut diagnostics,
                        );
                        if let Some(command) = command {
                            let world = World {
                                commanding: true,
                                event: match command {
                                    Some(Handled::BuiltIn(Command::Take)) => "take",
                                    Some(Handled::BuiltIn(_)) => "drop",
                                    _ => VERB_HANDLER,
                                },
                                ..world
                            };
                            let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                            if let Some(command) = command {
                                on_command.add(command, handler_span, body, &verbs);
                            }
                        }
                        continue;
                    }
                    no_args(handler, &mut diagnostics);
                    let slot = match event {
                        "enter" => 0,
                        "exit" => 1,
                        "draw" => {
                            diagnostics.push(
                                Diagnostic::error("`on draw` is not supported in areas")
                                    .with_span(handler_span)
                                    .with_note(
                                        "a room's `on draw` chooses the picture it is shown with",
                                    ),
                            );
                            continue;
                        }
                        _ => {
                            diagnostics.push(
                                Diagnostic::error(format!("unknown event or verb `{event}`"))
                                    .with_span(handler.event.span)
                                    .with_note(
                                        "areas have `on enter`, `on exit`, `on key`, `on walk_end`, \
                                         `on play_end` and `on touch` handlers, and one for each command",
                                    ),
                            );
                            continue;
                        }
                    };
                    if let Some(first) = handlers[slot] {
                        diagnostics.push(
                            Diagnostic::error(format!(
                                "area `{}` has more than one `on {event}` handler",
                                decl.name.name
                            ))
                            .with_span(handler_span)
                            .with_note_at(first, "first handler is here")
                            .with_note(ONE_HANDLER_NOTE),
                        );
                        continue;
                    }
                    handlers[slot] = Some(handler_span);
                    let world = World {
                        event: if slot == 0 { "enter" } else { "exit" },
                        ..world
                    };
                    let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                    [&mut on_enter, &mut on_exit][slot].0.push(body);
                }
            }
            let [on_walk_end, on_play_end] = on_end;
            Area {
                name: decl.name.name.clone(),
                span: decl.name.span,
                parent: area.area,
                bindings,
                on_enter: on_enter.into_stmts(),
                on_exit: on_exit.into_stmts(),
                on_key: on_key.into_handlers(),
                on_walk_end,
                on_play_end,
                on_object_walk_end,
                on_touch,
                on_command: on_command.into_handlers(),
                locals: scope.locals(),
            }
        })
        .collect();

    let mut first_exit: Option<Span> = None;
    let rooms: Vec<Room> = tree
        .rooms
        .iter()
        .map(|merged| {
            let room = merged.first();
            let area = merged.area;
            let mut picture = None;
            let mut picture_set: Option<&Property> = None;
            let mut exits = Vec::new();
            let mut exits_set: [Option<&Property>; 4] = [None; 4];
            // A property may be set in only one fragment.
            let properties = merged
                .fragments
                .iter()
                .flat_map(|fragment| &fragment.properties);
            for property in properties {
                let name = property.name.name.as_str();
                let direction = Direction::ALL.into_iter().find(|d| d.name() == name);
                let slot = match direction {
                    Some(direction) => &mut exits_set[direction as usize],
                    None if name == "picture" => &mut picture_set,
                    None => {
                        diagnostics.push(
                            Diagnostic::error(format!("property `{name}` is not supported yet"))
                                .with_span(property.name.span)
                                .with_note(
                                    "only `picture`, `north`, `south`, `east` and `west` are \
                                     supported on rooms so far",
                                ),
                        );
                        continue;
                    }
                };
                if let Some(first) = *slot {
                    diagnostics.push(repeated(property, first));
                    continue;
                }
                *slot = Some(property);
                let Some(direction) = direction else {
                    match resolve(&property.value, "picture", Kind::Picture, &names) {
                        Ok(name) => picture = Some(pictures.use_name(name)),
                        Err(diagnostic) => diagnostics.push(diagnostic),
                    }
                    continue;
                };
                match resolve(&property.value, name, Kind::Room, &names) {
                    Ok(target) => {
                        first_exit.get_or_insert(property.name.span);
                        exits.push(Exit {
                            direction,
                            room: tree.room_index[target],
                            span: property.name.span,
                        });
                    }
                    Err(diagnostic) => diagnostics.push(diagnostic.with_note(format!(
                        "`{name}` names the room `ego` goes to when it walks off the room's \
                         {} edge",
                        direction.name()
                    ))),
                }
            }

            scope.enter_room(&merged.fragments, tree.chain(area));
            let bindings = merged
                .fragments
                .iter()
                .flat_map(|fragment| &fragment.bindings)
                .filter_map(|binding| scope.room_binding(binding, &mut diagnostics))
                .collect();

            let mut on_enter = Handlers::default();
            let mut on_draw = Handlers::default();
            let mut on_key = KeyHandlers::default();
            let mut on_end: [Vec<Vec<Stmt>>; 2] = Default::default();
            let mut on_object_walk_end = Vec::new();
            let mut on_touch = Vec::new();
            let mut on_command = CommandHandlers::default();
            let owner = format!("room `{}`", room.name.name);
            for fragment in &merged.fragments {
                let mut handlers: [Option<Span>; 2] = Default::default();
                let mut keys = HashMap::new();
                let mut ends_seen = HashMap::new();
                let mut touches_seen = HashMap::new();
                let mut commands_seen = HashMap::new();
                for handler in &fragment.handlers {
                    let handler_span = handler.on.to(handler.event.span);
                    let event = handler.event.name.as_str();
                    if event == "key" {
                        on_key.add(
                            handler,
                            &owner,
                            &mut keys,
                            |diagnostics| {
                                let world = World {
                                    event: "key",
                                    ..world
                                };
                                handler_body(&handler.body, &mut scope, &world, diagnostics)
                            },
                            &mut diagnostics,
                        );
                        continue;
                    }
                    if let Some(end) = END_EVENTS.iter().position(|&end| end == event) {
                        let event = END_EVENTS[end];
                        let ended = end_handler(
                            handler,
                            event,
                            &owner,
                            &mut ends_seen,
                            scope.objects(),
                            &mut diagnostics,
                        );
                        if let Some(ended) = ended {
                            let world = World { event, ..world };
                            let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                            match ended {
                                Ended::Ego => on_end[end].push(body),
                                Ended::Object(object) => {
                                    on_object_walk_end.extend(object.map(|object| (object, body)));
                                }
                            }
                        }
                        continue;
                    }
                    if event == "touch" {
                        let object = touch_handler(
                            handler,
                            &owner,
                            &mut touches_seen,
                            scope.objects(),
                            &mut diagnostics,
                        );
                        if let Some(object) = object {
                            let world = World {
                                event: "touch",
                                ..world
                            };
                            let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                            on_touch.extend(object.map(|object| (object, body)));
                        }
                        continue;
                    }
                    if declared.responds(event) {
                        let command = verbs::room_handler(
                            handler,
                            &owner,
                            &declared,
                            &mut commands_seen,
                            &mut diagnostics,
                        );
                        if let Some(command) = command {
                            let world = World {
                                commanding: true,
                                event: match command {
                                    Some(Handled::BuiltIn(Command::Take)) => "take",
                                    Some(Handled::BuiltIn(_)) => "drop",
                                    _ => VERB_HANDLER,
                                },
                                ..world
                            };
                            let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                            if let Some(command) = command {
                                on_command.add(command, handler_span, body, &verbs);
                            }
                        }
                        continue;
                    }
                    no_args(handler, &mut diagnostics);
                    let slot = match event {
                        "enter" => 0,
                        "draw" => 1,
                        _ => {
                            diagnostics.push(
                                Diagnostic::error(format!("unknown event or verb `{event}`"))
                                    .with_span(handler.event.span)
                                    .with_note(
                                        "rooms have `on enter`, `on draw`, `on key`, `on walk_end`, \
                                         `on play_end` and `on touch` handlers, and one for each command",
                                    ),
                            );
                            continue;
                        }
                    };
                    if let Some(first) = handlers[slot] {
                        diagnostics.push(
                            Diagnostic::error(format!(
                                "room `{}` has more than one `on {event}` handler",
                                room.name.name
                            ))
                            .with_span(handler_span)
                            .with_note_at(first, "first handler is here")
                            .with_note(ONE_HANDLER_NOTE),
                        );
                        continue;
                    }
                    let world = World {
                        drawing: slot == 1,
                        event: if slot == 1 { "draw" } else { "enter" },
                        ..world
                    };
                    handlers[slot] = Some(handler_span);
                    scope.set_unready(world.drawing.then_some("`on draw`"));
                    let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                    scope.set_unready(None);
                    [&mut on_enter, &mut on_draw][slot].0.push(body);
                }
            }
            let locals = scope.locals();
            let [on_walk_end, on_play_end] = on_end;
            Room {
                name: room.name.name.clone(),
                span: room.name.span,
                area,
                picture,
                exits,
                bindings,
                on_draw: on_draw.into_stmts(),
                on_enter: on_enter.into_stmts(),
                on_key: on_key.into_handlers(),
                on_walk_end,
                on_play_end,
                on_object_walk_end,
                on_touch,
                on_command: on_command.into_handlers(),
                locals,
            }
        })
        .collect();
    // Objects are top-level declarations, so their handlers see the global
    // bindings declared before them, and run in whichever room the player
    // is in.
    // Where the traits' handlers have errors, which are not reported again
    // for each object.
    let mut trait_errors: Vec<Span> = Vec::new();
    for (fragments, composed, owner) in owners {
        let index = match owner {
            Owner::Managed(index) => index,
            Owner::Trait => None,
            Owner::Ego | Owner::Unmanaged => {
                for fragment in &composed.fragments {
                    for handler in &fragment.decl.handlers {
                        let error = not_commanded(fragments[0], handler, owner, &declared);
                        let error = match fragment.source {
                            Some(_) if trait_errors.iter().any(|&at| Some(at) == error.span) => {
                                continue;
                            }
                            Some(source) => {
                                let at = error.span.expect("a handler");
                                error
                                    .with_span(composed.span)
                                    .with_note_at(at, format!("trait `{source}` gives it one here"))
                            }
                            None => error,
                        };
                        diagnostics.push(error);
                    }
                }
                continue;
            }
        };
        let is_trait = composed.is_trait;
        let label = format!(
            "{} `{}`",
            if is_trait { "trait" } else { "object" },
            composed.name
        );
        let assigned = vec![Cell::new(false); if is_trait { assigned.len() } else { 0 }];
        let ego_views = RefCell::new(Vec::new());
        // What a trait uses by itself is not used by the game.
        let (names_in_trait, views_in_trait);
        let world = if is_trait {
            scope.set_trait(Some((composed, ANY_CLASS)));
            (names_in_trait, views_in_trait) = trait_names(&names, &view_index, composed);
            World {
                names: &names_in_trait,
                views: &views_in_trait,
                assigned: &assigned,
                ego_views: &ego_views,
                ego_drawn: true,
                expanding: false,
                ..world
            }
        } else {
            world
        };
        let checked_before = diagnostics.len();
        scope.enter_object(&fragments[0].name.name);
        let world = World {
            commanding: true,
            ..world
        };
        let has = |name: &str| {
            fragments
                .iter()
                .flat_map(|fragment| &fragment.properties)
                .any(|property| property.name.name == name)
        };
        // Only a portable object, which the player can name, is taken and
        // dropped.
        let never = if is_trait {
            None
        } else if !has("name") {
            Some("only an object with a `name` can be taken and dropped")
        } else if !has("words") {
            Some("the player names an object in a command with one of its `words`")
        } else {
            None
        };
        let mut on_take: Option<Handlers> = None;
        let mut on_drop: Option<Handlers> = None;
        // By verb and second object, in the order they are first written.
        let mut on_verb: Vec<(usize, Option<usize>, Handlers)> = Vec::new();
        for (&fragment, from) in fragments.iter().zip(&composed.fragments) {
            scope.set_source(from.source);
            let before = diagnostics.len();
            let mut handlers: [Option<Span>; 2] = Default::default();
            let mut verbs_seen = HashMap::new();
            for handler in &fragment.handlers {
                let handler_span = handler.on.to(handler.event.span);
                let event = handler.event.name.as_str();
                if event == "key" {
                    diagnostics.push(key_in_object(handler));
                    continue;
                }
                if ROOM_EVENTS.contains(&event) {
                    diagnostics.push(room_event_in_object(handler));
                    continue;
                }
                if event == "inventory" {
                    diagnostics.push(verbs::on_inventory(handler));
                    continue;
                }
                if declared.declares(event) {
                    let class = match scope.objects().classes.get(composed.name) {
                        Some(&Class::Managed(class)) => class,
                        Some(_) => unreachable!("a managed object"),
                        None => ANY_OBJECT,
                    };
                    let Some(response) = verbs::handler(
                        handler,
                        (composed.name, &label),
                        class,
                        &declared,
                        &mut verbs_seen,
                        scope.objects(),
                        &mut diagnostics,
                    ) else {
                        continue;
                    };
                    let world = World {
                        event: VERB_HANDLER,
                        ..world
                    };
                    let mut body =
                        handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                    let Some(response) = response else { continue };
                    end_after_default(&mut body, &verbs[response.verb].default);
                    let (verb, second) = (response.verb, response.second);
                    let at = on_verb
                        .iter()
                        .position(|&(v, s, _)| (v, s) == (verb, second));
                    let at = at.unwrap_or_else(|| {
                        on_verb.push((verb, second, Handlers::default()));
                        on_verb.len() - 1
                    });
                    on_verb[at].2.0.push(body);
                    continue;
                }
                no_args(handler, &mut diagnostics);
                let slot = match event {
                    "take" => 0,
                    "drop" => 1,
                    _ => {
                        diagnostics.push(
                            Diagnostic::error(format!("unknown event or verb `{event}`"))
                                .with_span(handler.event.span)
                                .with_note("objects have `on take` and `on drop` handlers, and one for each verb"),
                        );
                        continue;
                    }
                };
                if let Some(first) = handlers[slot] {
                    diagnostics.push(
                        Diagnostic::error(format!(
                            "{label} has more than one `on {event}` handler"
                        ))
                        .with_span(handler_span)
                        .with_note_at(first, "first handler is here")
                        .with_note(
                            "an object can have one handler for each command in each of its \
                             fragments",
                        ),
                    );
                    continue;
                }
                handlers[slot] = Some(handler_span);
                if let Some(why) = never {
                    let lacks = if has("name") { "words" } else { "name" };
                    diagnostics.push(
                        Diagnostic::warning(format!(
                            "object `{}` has no `{lacks}`, so its `on {event}` never runs",
                            fragments[0].name.name
                        ))
                        .with_span(handler_span)
                        .with_note(why),
                    );
                }
                let world = World {
                    event: if slot == 0 { "take" } else { "drop" },
                    ..world
                };
                let body = handler_body(&handler.body, &mut scope, &world, &mut diagnostics);
                [&mut on_take, &mut on_drop][slot]
                    .get_or_insert_default()
                    .0
                    .push(body);
            }
            // Say which object an error in a trait is about, unless the
            // trait has it by itself.
            if let Some(source) = from.source {
                let found = diagnostics.split_off(before);
                diagnostics.extend(
                    found
                        .into_iter()
                        .filter(|found| {
                            !found.is_error()
                                || !trait_errors.iter().any(|&at| Some(at) == found.span)
                        })
                        .map(|found| given(found, composed, source)),
                );
            }
        }
        if is_trait {
            scope.set_trait(None);
            let errors = diagnostics[checked_before..].iter();
            trait_errors.extend(errors.filter(|d| d.is_error()).filter_map(|d| d.span));
            let bodies = [on_take, on_drop].into_iter().flatten();
            let bodies = bodies.chain(on_verb.into_iter().map(|(_, _, handlers)| handlers));
            unattached.push(Unattached {
                body: bodies.flat_map(Handlers::into_stmts).collect(),
                locals: scope.locals(),
            });
            continue;
        }
        if let Some(index) = index {
            let object = &mut managed[index];
            object.on_take = on_take.map(Handlers::into_stmts);
            object.on_drop = on_drop.map(Handlers::into_stmts);
            object.on_verb = on_verb
                .into_iter()
                .map(|(verb, second, handlers)| VerbHandler {
                    verb,
                    second,
                    body: handlers.into_stmts(),
                })
                .collect();
            object.locals = scope.locals();
        }
    }
    for (resource, assigned) in pictures.list.iter_mut().zip(&assigned) {
        resource.used |= assigned.get();
    }
    let mut ego_views = ego_views.into_inner();
    ego_views.sort_by_key(|(_, span)| span.start);
    for &(view, _) in &ego_views {
        views.list[view].used = true;
    }

    // Exits are valid without a view for `ego`, but for now the player can
    // only take them by walking `ego`, which needs one. Warn once.
    if let (Some(span), None, Some(_)) = (first_exit, ego.view, ego.start) {
        diagnostics.push(
            Diagnostic::warning("`ego` has no view, so the player cannot walk it through exits")
                .with_span(span)
                .with_note(
                    "exits are taken when the player walks `ego` off an edge of the room, \
                     which needs `ego` to have a `view` and a starting position",
                )
                .with_note("this applies to every exit in the game"),
        );
    }

    // Warn about unused resources, in declaration order.
    let (mut next_picture, mut next_view) = (0, 0);
    for item in &program.items {
        let (decl, kind, resource) = match item {
            Item::Picture(decl) => {
                next_picture += 1;
                (decl, Kind::Picture, &pictures.list[next_picture - 1])
            }
            Item::View(decl) => {
                next_view += 1;
                (decl, Kind::View, &views.list[next_view - 1])
            }
            Item::Object(_)
            | Item::Trait(_)
            | Item::Room(_)
            | Item::Verb(_)
            | Item::Binding(_)
            | Item::Area(_)
            | Item::Use(_) => {
                continue;
            }
        };
        if !resource.used {
            diagnostics.push(
                Diagnostic::warning(format!(
                    "{} `{}` is never used",
                    kind.noun(),
                    decl.name.name
                ))
                .with_span(decl.name.span)
                .with_note("it is still checked, but not included in the game"),
            );
        }
    }

    if diagnostics.iter().any(Diagnostic::is_error) {
        return (None, diagnostics);
    }
    let start = ego.start.expect("a start room when there are no errors");
    let start_room = rooms
        .iter()
        .position(|room| room.name == start)
        .expect("start room is declared");
    for (index, binding) in globals.iter_mut().enumerate() {
        binding.used = binding.owner.is_none() || scope.used(index);
    }
    let game = Game {
        rooms,
        areas,
        pictures: pictures.list,
        views: views.list,
        start_room,
        ego_view: ego.view,
        ego_view_span: ego.view_span,
        ego_views,
        ego_position: ego.position,
        globals,
        objects,
        managed,
        verbs,
        added,
        unattached,
        given: composition.given.clone(),
    };
    diagnostics.extend(verbs::unreachable(&game));
    (Some(game), diagnostics)
}

/// Collects named declarations, wherever they are, reporting names declared
/// more than once. The fragments of an open declaration are one declaration,
/// found by the first.
fn declare<'a>(
    program: &'a Program,
    tree: &Tree<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Names<'a> {
    let mut declarations: Vec<(Kind, &Ident)> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Object(object) => Some((Kind::Object, &object.name)),
            Item::Trait(decl) => Some((Kind::Trait, &decl.name)),
            Item::Picture(picture) => Some((Kind::Picture, &picture.name)),
            Item::View(view) => Some((Kind::View, &view.name)),
            Item::Room(_) | Item::Area(_) | Item::Verb(_) | Item::Binding(_) | Item::Use(_) => None,
        })
        .chain(
            tree.rooms
                .iter()
                .map(|room| (Kind::Room, &room.first().name)),
        )
        .chain(
            tree.areas
                .iter()
                .map(|area| (Kind::Area, &area.first().name)),
        )
        .collect();
    // In source order, so that the first declaration is the one kept.
    declarations.sort_by_key(|(_, name)| name.span.start);
    let mut names = HashMap::new();
    for (kind, name) in declarations {
        if name.name == "self" {
            diagnostics.push(
                Diagnostic::error(format!(
                    "{} {} cannot be called `self`",
                    kind.article(),
                    kind.noun()
                ))
                .with_span(name.span)
                .with_note("`self` is the object that a handler belongs to"),
            );
            continue;
        }
        match names.get(name.name.as_str()) {
            // Another fragment of an object.
            Some(&(first_kind, _)) if first_kind == kind && !kind.is_resource() => {}
            Some(&(first_kind, first_span)) => {
                let mut diagnostic =
                    Diagnostic::error(format!("`{}` is declared more than once", name.name))
                        .with_span(name.span)
                        .with_note_at(first_span, "first declared here");
                if first_kind == kind {
                    diagnostic = diagnostic.with_note(format!(
                        "{}s are resources, not open declarations, so they cannot be reopened",
                        kind.noun()
                    ));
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

fn ego_binding(name: &Ident) -> Diagnostic {
    Diagnostic::error("`ego` cannot have variables of its own")
        .with_span(name.span)
        .with_note("declare it outside `ego`, as a global variable, which every handler can use")
}

/// The bindings among `items`, in order.
fn ast_bindings(items: &[Item]) -> impl Iterator<Item = &ast::Binding> {
    items.iter().filter_map(|item| match item {
        Item::Binding(binding) => Some(binding),
        Item::Object(_)
        | Item::Trait(_)
        | Item::Room(_)
        | Item::Picture(_)
        | Item::View(_)
        | Item::Verb(_)
        | Item::Area(_)
        | Item::Use(_) => None,
    })
}

/// The resources of one kind, in declaration order.
#[derive(Default)]
struct Resources<'a> {
    list: Vec<Resource>,
    /// Indexes into `list` by name. A duplicate name keeps the first.
    index: HashMap<&'a str, usize>,
}

impl<'a> Resources<'a> {
    fn add(
        &mut self,
        decl: &'a ResourceDecl,
        kind: Kind,
        read: &mut dyn Files,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        self.index
            .entry(decl.name.name.as_str())
            .or_insert(self.list.len());
        self.list.push(resource(decl, kind, read, diagnostics));
    }

    /// Marks the resource called `name`, which must have been declared with
    /// this kind, as used, and returns its index.
    fn use_name(&mut self, name: &str) -> usize {
        let index = self.index[name];
        self.list[index].used = true;
        index
    }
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
        Expr::Int { span, .. } => Err(wrong_kind(*span).with_label("this is an integer literal")),
        other => Err(wrong_kind(other.span())),
    }
}

/// Works out whether an object other than `ego` is managed, given its
/// fragments: its first declaration's modifier, or managed without one.
/// Reports a later fragment with the other modifier.
fn classify(fragments: &[&ObjectDecl], diagnostics: &mut Vec<Diagnostic>) -> bool {
    let first = fragments[0];
    let managed = first.modifier.is_none_or(|modifier| modifier.managed);
    let class = if managed { "managed" } else { "unmanaged" };
    for modifier in fragments[1..]
        .iter()
        .filter_map(|fragment| fragment.modifier)
    {
        if modifier.managed != managed {
            let (at, how) = match first.modifier {
                Some(first) => (
                    first.span,
                    format!("first declared `{}` here", first.word()),
                ),
                None => (
                    first.name.span,
                    "first declared here, without `unmanaged`".to_string(),
                ),
            };
            diagnostics.push(
                Diagnostic::error(format!(
                    "object `{}` is {class}, so it cannot be declared `{}`",
                    first.name.name,
                    modifier.word()
                ))
                .with_span(modifier.span)
                .with_note_at(at, how)
                .with_note("an object's first declaration decides whether it is managed"),
            );
        }
    }
    managed
}

/// The properties only a managed object can have.
const MANAGED_PROPERTIES: &[&str] = &["location", "name", "words", "x", "y"];

/// Checks the properties of a trait, given its own fragments: that each is
/// one an object can have, with a value it can have. What they must be
/// together is up to each object that has the trait.
fn check_trait(
    fragments: &[&ObjectDecl],
    names: &Names,
    rooms: &HashMap<&str, usize>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut given: HashMap<&str, &Property> = HashMap::new();
    for property in fragments.iter().flat_map(|fragment| &fragment.properties) {
        let name = property.name.name.as_str();
        let error = match name {
            // It stands for a literal of the right type.
            "x" | "y" if is_given(&property.value, PropertyType::Integer) => None,
            "name" if is_given(&property.value, PropertyType::String) => None,
            "location" => starting_location(&property.value, names, rooms).err(),
            "name" => inventory_name(property).err(),
            "words" => {
                // It reports its errors itself.
                let _ = object_words(property, diagnostics);
                None
            }
            "view" => resolve(&property.value, "view", Kind::View, names).err(),
            "x" | "y" => coordinate(property).err(),
            _ => Some(unsupported_property(property)),
        };
        diagnostics.extend(error);
        match given.get(name) {
            Some(first) => diagnostics.push(repeated(property, first)),
            None => {
                given.insert(name, property);
            }
        }
    }
}

/// Whether `value` is a property of type `ty` in a trait by itself.
fn is_given(value: &Expr, ty: PropertyType) -> bool {
    matches!(value, Expr::Given { ty: given, .. } if *given == ty)
}

fn unsupported_property(property: &Property) -> Diagnostic {
    Diagnostic::error(format!(
        "property `{}` is not supported on managed objects yet",
        property.name.name
    ))
    .with_span(property.name.span)
    .with_note(format!(
        "a trait can declare one for its objects, as in `property {} : TYPE;`",
        property.name.name
    ))
}

/// Checks a managed object, given its fragments: its starting `location`,
/// a room or `ego`, its inventory `name`, and its `view`, which is marked
/// as used, position, `x` and `y`, and `words`.
fn check_managed(
    fragments: &[&ObjectDecl],
    names: &Names,
    rooms: &HashMap<&str, usize>,
    ego_drawn: bool,
    views: &mut Resources,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Managed> {
    let object = fragments[0];
    let mut location: Option<&Property> = None;
    let mut name: Option<&Property> = None;
    let mut words: Option<&Property> = None;
    let mut view: Option<&Property> = None;
    let mut x: Option<&Property> = None;
    let mut y: Option<&Property> = None;
    for property in fragments.iter().flat_map(|fragment| &fragment.properties) {
        let slot = match property.name.name.as_str() {
            "location" => &mut location,
            "name" => &mut name,
            "words" => &mut words,
            "view" => &mut view,
            "x" => &mut x,
            "y" => &mut y,
            _ => {
                diagnostics.push(unsupported_property(property));
                continue;
            }
        };
        match slot {
            Some(first) => diagnostics.push(repeated(property, first)),
            None => *slot = Some(property),
        }
    }

    let inventory_name = name
        .map(inventory_name)
        .transpose()
        .map_err(|diagnostic| diagnostics.push(diagnostic));
    let start = match location
        .map(|location| (location, starting_location(&location.value, names, rooms)))
    {
        None => Ok(Location::Nowhere),
        Some((location, Ok(Location::Ego))) if name.is_none() => {
            diagnostics.push(
                Diagnostic::error(format!(
                    "object `{}` starts carried, but has no `name`",
                    object.name.name
                ))
                .with_span(location.value.span())
                .with_note(PORTABLE_NOTE),
            );
            Err(())
        }
        Some((_, start)) => start.map_err(|diagnostic| diagnostics.push(diagnostic)),
    };
    let view_index = view
        .map(|view| {
            resolve(&view.value, "view", Kind::View, names)
                .map(|name| views.use_name(name))
                .map_err(|diagnostic| diagnostics.push(diagnostic))
        })
        .transpose();
    let position = match (x, y) {
        (Some(x), Some(y)) => match (coordinate(x), coordinate(y)) {
            (Ok(x), Ok(y)) => Ok(Some(Position { x, y })),
            (x, y) => {
                diagnostics.extend(x.err().into_iter().chain(y.err()));
                Err(())
            }
        },
        (Some(given), None) | (None, Some(given)) => {
            let missing = if x.is_some() { "y" } else { "x" };
            diagnostics.push(
                Diagnostic::error(format!(
                    "object `{}` has `{}` but no `{missing}`",
                    object.name.name, given.name.name
                ))
                .with_span(given.name.span)
                .with_note("`x` and `y` give the object's position, and are set together"),
            );
            Err(())
        }
        (None, None) => Ok(None),
    };
    let mut ok = true;
    // A portable object with a view is drawn at `ego`'s feet when it is
    // dropped.
    if let (Some(view), Some(_), false) = (view, name, ego_drawn) {
        diagnostics.push(
            Diagnostic::error(format!(
                "object `{}` can be dropped, and has a `view`, but `ego` has none",
                object.name.name
            ))
            .with_span(view.name.span)
            .with_note("a dropped object is drawn at `ego`'s feet, so `ego` needs a `view`")
            .with_note(PORTABLE_NOTE),
        );
        ok = false;
    }
    if let (None, Some(given)) = (view, x.or(y)) {
        diagnostics.push(
            Diagnostic::error(format!(
                "object `{}` has a position but no `view`",
                object.name.name
            ))
            .with_span(given.name.span)
            .with_note("only an object with a `view` is drawn, so only it has a position"),
        );
        ok = false;
    }
    if let (Some(view), None, None, Ok(Location::Room(index))) = (view, x, y, &start) {
        let room = rooms
            .iter()
            .find_map(|(&name, room)| (room == index).then_some(name))
            .expect("a room has a name");
        diagnostics.push(
            Diagnostic::error(format!(
                "object `{}` has a `view` and starts in a room, but has no position",
                object.name.name
            ))
            .with_span(view.name.span)
            .with_note(format!(
                "set `x` and `y` to give the position it is drawn at in `{room}`"
            )),
        );
        ok = false;
    }
    let words = words.map_or(Ok(Vec::new()), |words| object_words(words, diagnostics));
    let managed = Managed {
        name: object.name.name.clone(),
        span: object.name.span,
        inventory_name: inventory_name.ok()?,
        start: start.ok()?,
        view: view_index.ok()?,
        position: position.ok()?,
        words: words.ok()?,
        on_take: None,
        on_drop: None,
        on_verb: Vec::new(),
        locals: Vec::new(),
    };
    ok.then_some(managed)
}

/// The words of an object's `words` property, a list of string literals,
/// in lower case. Every error is reported.
fn object_words(property: &Property, diagnostics: &mut Vec<Diagnostic>) -> Result<Vec<Word>, ()> {
    let errors = diagnostics.len();
    let mut words: Vec<Word> = Vec::new();
    // Where each word was first given, for finding repeats.
    let mut given: HashMap<String, Span> = HashMap::new();
    // The same for the properties that stand for one in a trait by itself.
    let mut properties: HashMap<&str, Span> = HashMap::new();
    for value in std::iter::once(&property.value).chain(&property.more) {
        if let Expr::Given {
            name,
            ty: PropertyType::String,
        } = value
        {
            // Which word it is, each object says.
            if let Some(first) = properties.insert(&name.name, name.span) {
                diagnostics.push(
                    Diagnostic::error(format!("word `{}` is repeated", name.name))
                        .with_span(name.span)
                        .with_note_at(first, "first given here"),
                );
            }
            continue;
        }
        let word = match word(value) {
            Ok(word) => word,
            Err(error) => {
                diagnostics.push(error);
                continue;
            }
        };
        if let Some(&first) = given.get(&word.text) {
            diagnostics.push(
                Diagnostic::error(format!("word `{}` is repeated", word.text))
                    .with_span(word.span)
                    .with_note_at(first, "first given here")
                    .with_note("words are matched without regard to case"),
            );
        } else if command_words().any(|command| command == word.text) {
            diagnostics.push(
                Diagnostic::error(format!(
                    "`{}` is a command word, so it cannot be an object's word",
                    word.text
                ))
                .with_span(word.span)
                .with_note(format!("the command words are {}", listed(command_words()))),
            );
        } else if game::IGNORED_WORDS.contains(&word.text.as_str()) {
            diagnostics.push(
                Diagnostic::error(format!(
                    "`{}` is ignored in commands, so it cannot be an object's word",
                    word.text
                ))
                .with_span(word.span)
                .with_note(format!(
                    "{} are ignored wherever they appear",
                    listed(game::IGNORED_WORDS.iter().copied())
                )),
            );
        } else {
            given.insert(word.text.clone(), word.span);
            words.push(word);
        }
    }
    if diagnostics.len() == errors {
        Ok(words)
    } else {
        Err(())
    }
}

/// The command words, in order.
fn command_words() -> impl Iterator<Item = &'static str> {
    game::COMMAND_WORDS.iter().map(|&(word, _)| word)
}

/// `words` as a list in prose: "`a`, `b` and `c`".
fn listed<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let words: Vec<String> = words.map(|word| format!("`{word}`")).collect();
    match words.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// Whether `text` is a word the player can type.
fn is_word(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text.chars().all(|c| c.is_ascii_alphanumeric())
}

const WORD_NOTE: &str =
    "a word starts with an ASCII letter and continues with ASCII letters and digits";

/// One word of a `words` list: a string literal of ASCII letters and
/// digits, starting with a letter, lower-cased.
fn word(value: &Expr) -> Result<Word, Diagnostic> {
    let Expr::Str { parts, span } = value else {
        return Err(Diagnostic::error("each word must be a string literal")
            .with_span(value.span())
            .with_note(
                "`words` is a list of string literals, such as `words = \"shell\", \"seashell\";`",
            ));
    };
    let mut text = String::new();
    for part in parts {
        match part {
            StrPart::Text(written) => text.push_str(&written.text),
            StrPart::Var(name) => {
                return Err(Diagnostic::error("a word cannot interpolate a binding")
                    .with_span(name.span)
                    .with_note(
                        "the words the player can type are fixed when the game is compiled",
                    ));
            }
        }
    }
    if !is_word(&text) {
        return Err(Diagnostic::error(if text.is_empty() {
            "a word cannot be empty".to_string()
        } else {
            format!("`{text}` is not a word the player can type")
        })
        .with_span(*span)
        .with_note(WORD_NOTE)
        .with_note("nouns of more than one word are not supported"));
    }
    Ok(Word {
        text: text.to_ascii_lowercase(),
        span: *span,
    })
}

/// The value of an `x` or `y` property: an integer literal.
fn coordinate(property: &Property) -> Result<Coordinate, Diagnostic> {
    match property.value {
        Expr::Int {
            ref digits, span, ..
        } => Ok(Coordinate {
            digits: digits.clone(),
            span,
        }),
        ref other => Err(Diagnostic::error(format!(
            "`{}` must be an integer literal",
            property.name.name
        ))
        .with_span(other.span())),
    }
}

/// Explains which objects can be carried.
const PORTABLE_NOTE: &str =
    "only an object with a `name`, the name the inventory shows, can be carried";

/// The text of an object's `name` property: a string literal without
/// interpolations.
fn inventory_name(property: &Property) -> Result<Text, Diagnostic> {
    match &property.value {
        Expr::Str { parts, span } => parts
            .iter()
            .map(|part| match part {
                StrPart::Text(written) => Ok(Segment::Written(written.clone())),
                StrPart::Var(name) => Err(Diagnostic::error(
                    "an object's `name` cannot interpolate a binding",
                )
                .with_span(name.span)
                .with_note("the name the inventory shows is fixed when the game is compiled")
                .with_note("write `\\$` for a dollar sign")),
            })
            .collect::<Result<_, _>>()
            .map(|segments| Text {
                segments,
                span: *span,
            }),
        other => Err(Diagnostic::error("`name` must be a string literal")
            .with_span(other.span())
            .with_note("it is the name the inventory shows, such as `name = \"a seashell\";`")),
    }
}

/// The value of a managed object's `location` property: a room, or `ego`.
fn starting_location(
    value: &Expr,
    names: &Names,
    rooms: &HashMap<&str, usize>,
) -> Result<Location, Diagnostic> {
    match value {
        Expr::Name(name) if name.name == "ego" => Ok(Location::Ego),
        _ => resolve(value, "location", Kind::Room, names)
            // A trait's property stands for no room yet.
            .map(|room| Location::Room(rooms.get(room).copied().unwrap_or(game::ANY)))
            .map_err(|diagnostic| {
                diagnostic.with_note(
                    "an object's `location` names the room it starts in, or `ego` if it \
                     starts carried; without one, it starts nowhere",
                )
            }),
    }
}

/// Checks an unmanaged object, given its fragments, whose only property is
/// its required `view`, which is marked as used.
fn check_object(
    fragments: &[&ObjectDecl],
    composed: &Composed,
    names: &Names,
    views: &mut Resources,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Object> {
    let object = fragments[0];
    let mut view: Option<&Property> = None;
    let sources = composed.fragments.iter().flat_map(|fragment| {
        let properties = fragment.decl.properties.iter();
        properties.map(|property| (property, fragment.source))
    });
    for (property, source) in sources {
        if MANAGED_PROPERTIES.contains(&property.name.name.as_str()) {
            let error = Diagnostic::error(format!(
                "unmanaged object `{}` cannot have `{}`",
                object.name.name, property.name.name
            ));
            let error = match source {
                Some(source) => error.with_span(object.name.span).with_note_at(
                    property.name.span,
                    format!("trait `{source}` gives it one here"),
                ),
                None => error.with_span(property.name.span),
            };
            diagnostics.push(
                error
                    .with_note_at(
                        object
                            .modifier
                            .map_or(object.name.span, |modifier| modifier.span),
                        "declared unmanaged here",
                    )
                    .with_note(
                        "only managed objects have a location, a name, words and a position; \
                     an unmanaged object is decoration that `show` displays",
                    ),
            );
        } else if property.name.name != "view" {
            diagnostics.push(
                Diagnostic::error(format!(
                    "property `{}` is not supported yet",
                    property.name.name
                ))
                .with_span(property.name.span)
                .with_note("an unmanaged object's only property is its `view`"),
            );
        } else if let Some(first) = view {
            diagnostics.push(repeated(property, first));
        } else {
            view = Some(property);
        }
    }
    let Some(view) = view else {
        diagnostics.push(
            Diagnostic::error(format!("object `{}` has no `view`", object.name.name))
                .with_span(object.name.span)
                .with_note(
                    "an unmanaged object must have a `view`: the view its `show` method \
                     displays",
                ),
        );
        return None;
    };
    match resolve(&view.value, "view", Kind::View, names) {
        Ok(name) => Some(Object {
            name: object.name.name.clone(),
            span: object.name.span,
            view: views.use_name(name),
        }),
        Err(diagnostic) => {
            diagnostics.push(diagnostic);
            None
        }
    }
}

/// What [`check_ego`] finds out about `ego`.
#[derive(Default)]
struct Ego<'a> {
    /// The name of its starting room.
    start: Option<&'a str>,
    /// The index of its view, which is marked as used.
    view: Option<usize>,
    /// The value of its `view` property.
    view_span: Option<Span>,
    position: Option<Position>,
}

const POSITION_NOTE: &str = "`x` and `y` give `ego`'s position when the game starts";

/// Checks `ego`'s properties, given its fragments.
fn check_ego<'a>(
    fragments: &[&'a ObjectDecl],
    names: &Names,
    views: &mut Resources,
    diagnostics: &mut Vec<Diagnostic>,
) -> Ego<'a> {
    let ego = fragments[0];
    let mut location: Option<&Property> = None;
    let mut view: Option<&Property> = None;
    let mut x: Option<&Property> = None;
    let mut y: Option<&Property> = None;
    for property in fragments.iter().flat_map(|fragment| &fragment.properties) {
        let slot = match property.name.name.as_str() {
            "location" => &mut location,
            "view" => &mut view,
            "x" => &mut x,
            "y" => &mut y,
            _ => {
                diagnostics.push(
                    Diagnostic::error(format!(
                        "property `{}` is not supported yet",
                        property.name.name
                    ))
                    .with_span(property.name.span)
                    .with_note(
                        "only `location`, `view`, `x` and `y` are supported on `ego` so far",
                    ),
                );
                continue;
            }
        };
        match slot {
            Some(first) => diagnostics.push(repeated(property, first)),
            None => *slot = Some(property),
        }
    }

    let mut result = Ego::default();
    if let Some(view) = view {
        match resolve(&view.value, "view", Kind::View, names) {
            Ok(name) => {
                result.view = Some(views.use_name(name));
                result.view_span = Some(view.value.span());
            }
            Err(diagnostic) => diagnostics.push(diagnostic),
        }
    }

    let coordinate = |property: &Property, diagnostics: &mut Vec<Diagnostic>| {
        coordinate(property)
            .map_err(|diagnostic| diagnostics.push(diagnostic.with_note(POSITION_NOTE)))
            .ok()
    };
    match (x, y) {
        (Some(x), Some(y)) => {
            let x = coordinate(x, diagnostics);
            let y = coordinate(y, diagnostics);
            if let (Some(x), Some(y)) = (x, y) {
                result.position = Some(Position { x, y });
            }
        }
        (Some(given), None) | (None, Some(given)) => {
            let missing = if x.is_some() { "y" } else { "x" };
            diagnostics.push(
                Diagnostic::error(format!(
                    "`ego` has `{}` but no `{missing}`",
                    given.name.name
                ))
                .with_span(given.name.span)
                .with_note(POSITION_NOTE)
                .with_note("they are set together"),
            );
        }
        (None, None) => {
            if let Some(view) = view {
                diagnostics.push(
                    Diagnostic::error("`ego` has a `view` but no starting position")
                        .with_span(view.name.span)
                        .with_note("set `x` and `y` to give `ego`'s position when the game starts"),
                );
            }
        }
    }

    let Some(location) = location else {
        diagnostics.push(
            Diagnostic::error("`ego` has no `location`")
                .with_span(ego.name.span)
                .with_note(START_NOTE),
        );
        return result;
    };
    match resolve(&location.value, "location", Kind::Room, names) {
        Ok(room) => result.start = Some(room),
        Err(diagnostic) => diagnostics.push(diagnostic.with_note(START_NOTE)),
    }
    result
}

/// Checks a resource declaration of kind `kind` and reads its file, or
/// lists its directory of frames. The resource's data is empty if the file
/// could not be read, and it has no frames if the directory could not be
/// listed; either is reported as an error.
fn resource(
    decl: &ResourceDecl,
    kind: Kind,
    files: &mut dyn Files,
    diagnostics: &mut Vec<Diagnostic>,
) -> Resource {
    let noun = kind.noun();
    let properties_note = || match kind {
        Kind::View => "a view's properties are `file`, the path of its file, or instead \
                       `directory`, the path of a directory of frames, with `palette`; either \
                       can have `walk_from`"
            .to_string(),
        _ => format!(
            "{} {noun}'s only property is `file`, the path of its file",
            kind.article()
        ),
    };
    let (mut file, mut directory, mut palette): (Option<&Property>, _, _) = (None, None, None);
    let mut walk_from = None;
    for property in &decl.properties {
        let slot = match property.name.name.as_str() {
            "file" => &mut file,
            "directory" if kind == Kind::View => &mut directory,
            "palette" if kind == Kind::View => &mut palette,
            "walk_from" if kind == Kind::View => &mut walk_from,
            _ => {
                diagnostics.push(
                    Diagnostic::error(format!("unknown {noun} property `{}`", property.name.name))
                        .with_span(property.name.span)
                        .with_note(properties_note()),
                );
                continue;
            }
        };
        match slot {
            Some(first) => diagnostics.push(repeated(property, first)),
            None => *slot = Some(property),
        }
    }

    let mut resource = Resource {
        name: decl.name.name.clone(),
        path: String::new(),
        path_span: decl.name.span,
        data: Vec::new(),
        frames: None,
        walk_from: 0,
        used: false,
    };
    if let Some(property) = walk_from {
        resource.walk_from = first_walking_cel(property, diagnostics);
    }
    if let (Some(palette), None) = (palette, directory) {
        diagnostics.push(
            Diagnostic::error("`palette` is only allowed with `directory`")
                .with_span(palette.name.span)
                .with_note("it says how the colours of a directory's frames are checked"),
        );
    }
    let mode = palette.map_or(Some(Palette::Strict), |palette| {
        palette_mode(palette, diagnostics)
    });
    let (property, listing) = match (file, directory) {
        (Some(file), Some(directory)) => {
            diagnostics.push(
                Diagnostic::error(format!(
                    "view `{}` has both `file` and `directory`",
                    decl.name.name
                ))
                .with_span(directory.name.span)
                .with_note_at(file.name.span, "`file` is set here")
                .with_note(properties_note()),
            );
            return resource;
        }
        (Some(file), None) => (file, false),
        (None, Some(directory)) => (directory, true),
        (None, None) => {
            let wanted = match kind {
                Kind::View => "`file` or `directory`",
                _ => "`file`",
            };
            diagnostics.push(
                Diagnostic::error(format!("{noun} `{}` has no {wanted}", decl.name.name))
                    .with_span(decl.name.span)
                    .with_note(properties_note()),
            );
            return resource;
        }
    };
    let name = &property.name.name;
    let Expr::Str { parts, span } = &property.value else {
        diagnostics.push(
            Diagnostic::error(format!("`{name}` must be a string literal"))
                .with_span(property.value.span())
                .with_note("the path is relative to the directory of this source file"),
        );
        return resource;
    };
    let value = match path_text(parts) {
        Ok(value) => value,
        Err(diagnostic) => {
            diagnostics.push(diagnostic);
            return resource;
        }
    };
    let value = &value;
    resource.path = value.clone();
    resource.path_span = *span;
    if let Some(diagnostic) = path_problem(value) {
        diagnostics.push(diagnostic.with_span(*span));
        return resource;
    }
    if listing {
        match files.list(*span, value) {
            Ok(entries) => {
                let found = frames(value, *span, entries, diagnostics);
                resource.frames = found
                    .zip(mode)
                    .map(|(loops, palette)| Frames { loops, palette });
            }
            Err(error) => diagnostics.push(
                Diagnostic::error(format!("cannot read the directory `{value}`"))
                    .with_span(*span)
                    .with_label(error.to_string())
                    .with_note("the path is relative to the directory of this source file"),
            ),
        }
        return resource;
    }
    match files.read(*span, value, FileKind::Resource) {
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

/// Checks a view's `palette` mode.
fn palette_mode(palette: &Property, diagnostics: &mut Vec<Diagnostic>) -> Option<Palette> {
    match &palette.value {
        Expr::Name(name) if name.name == "strict" => Some(Palette::Strict),
        Expr::Name(name) if name.name == "normalize" => Some(Palette::Normalize),
        value => {
            diagnostics.push(
                Diagnostic::error("`palette` must be `strict` or `normalize`")
                    .with_span(value.span()),
            );
            None
        }
    }
}

/// Checks a view's `walk_from`, the first cel of its walking cycle. A value
/// that is not allowed is reported, and counts as the default, 0.
fn first_walking_cel(property: &Property, diagnostics: &mut Vec<Diagnostic>) -> u8 {
    match &property.value {
        Expr::Int { digits, .. } if digits == "0" => 0,
        Expr::Int { digits, .. } if digits == "1" => 1,
        value => {
            diagnostics.push(
                Diagnostic::error("`walk_from` must be `0` or `1`")
                    .with_span(value.span())
                    .with_note(
                        "it is the first cel `ego` walks with: with `0`, the default, every \
                         cel of a loop is part of the walk, and with `1`, cel 0 is only shown \
                         standing",
                    ),
            );
            0
        }
    }
}

const FRAME_NAMES_NOTE: &str = "frames are named `LL-CC.png`, with a two-digit loop and a \
                                two-digit cel, numbered from 0, such as `00-00.png` and `01-02.png`";

/// Finds the frames in the entries of the directory `dir`, whose string
/// literal is at `span`, and checks their names, types and numbering. The
/// frames, the file names of each loop's cels, are `None` if there is a
/// problem, which has been reported.
fn frames(
    dir: &str,
    span: Span,
    mut entries: Vec<Entry>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Vec<Vec<String>>> {
    // Sort by name, so that problems are reported in the same order on
    // every host.
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let errors = diagnostics.len();
    let mut found: BTreeMap<(usize, usize), &str> = BTreeMap::new();
    for entry in &entries {
        let name = entry.name.as_str();
        let Some(stem) = name
            .len()
            .checked_sub(4)
            .filter(|&at| name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".png"))
            .map(|at| &name[..at])
        else {
            continue;
        };
        let path = Frames::path(dir, name);
        let kind = match &entry.kind {
            EntryKind::File => None,
            EntryKind::Directory => Some("it is a directory"),
            EntryKind::BrokenLink => Some("it is a symbolic link to nothing"),
            EntryKind::Special => Some("it is a special file, such as a FIFO or a device"),
            EntryKind::Unknown(reason) => {
                diagnostics.push(
                    Diagnostic::error(format!("cannot read frame `{path}`"))
                        .with_span(span)
                        .with_label(reason.clone()),
                );
                continue;
            }
        };
        if let Some(kind) = kind {
            diagnostics.push(
                Diagnostic::error(format!("frame `{path}` is not a regular file"))
                    .with_span(span)
                    .with_label(kind)
                    .with_note("a file whose name ends in `.png` is a frame, and must be a regular file or a link to one"),
            );
            continue;
        }
        let digits = |text: &str| {
            (text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit()))
                .then(|| text.parse::<usize>().unwrap())
        };
        let index = match stem.split_once('-') {
            Some((lp, cel)) => digits(lp).zip(digits(cel)),
            None => None,
        };
        let Some(index) = index else {
            diagnostics.push(
                Diagnostic::error(format!("`{path}` is not named like a frame"))
                    .with_span(span)
                    .with_note(FRAME_NAMES_NOTE)
                    .with_note("other files in the directory are ignored only if their names do not end in `.png`"),
            );
            continue;
        };
        if let Some(first) = found.insert(index, name) {
            found.insert(index, first);
            diagnostics.push(
                Diagnostic::error(format!(
                    "`{}` and `{path}` are the same frame",
                    Frames::path(dir, first)
                ))
                .with_span(span)
                .with_note(format!("both are loop {}, cel {}", index.0, index.1)),
            );
        }
    }
    let Some(&(last_loop, _)) = found.keys().next_back() else {
        if diagnostics.len() == errors {
            diagnostics.push(
                Diagnostic::error(format!("the directory `{dir}` has no frames"))
                    .with_span(span)
                    .with_note(FRAME_NAMES_NOTE),
            );
        }
        return None;
    };
    let missing = |lp: usize, cel: usize| {
        Diagnostic::error(format!(
            "frame `{}` is missing",
            Frames::path(dir, &format!("{lp:02}-{cel:02}.png"))
        ))
        .with_span(span)
    };
    let mut loops: Vec<Vec<String>> = vec![Vec::new(); last_loop + 1];
    for (&(lp, _), name) in &found {
        loops[lp].push(name.to_string());
    }
    let mut lp = 0;
    while lp < loops.len() {
        if loops[lp].is_empty() {
            // Report a run of loops with no frames once.
            let end = (lp..loops.len()).find(|&l| !loops[l].is_empty()).unwrap();
            let which = match end - lp {
                1 => format!("loop {lp} has no frames"),
                _ => format!("loops {lp} to {} have no frames", end - 1),
            };
            diagnostics.push(missing(lp, 0).with_note(format!(
                "{which}, but loop {end} has; loops are numbered from 0 with no gaps"
            )));
            lp = end;
            continue;
        }
        let cels: Vec<usize> = found
            .range((lp, 0)..=(lp, 99))
            .map(|(&(_, cel), _)| cel)
            .collect();
        if let Some(gap) = (0..cels.len()).find(|&i| cels[i] != i) {
            diagnostics.push(missing(lp, gap).with_note(format!(
                "loop {lp} has a frame for cel {}; each loop's cels are numbered from 0 \
                 with no gaps",
                cels[gap]
            )));
        }
        lp += 1;
    }
    (diagnostics.len() == errors).then_some(loops)
}

/// The text of a resource path, which is fixed when the game is compiled,
/// so it cannot interpolate a binding, and uses `/` as the separator, so it
/// cannot contain a backslash.
fn path_text(parts: &[StrPart]) -> Result<String, Diagnostic> {
    let mut path = String::new();
    for part in parts {
        match part {
            StrPart::Var(name) => {
                return Err(
                    Diagnostic::error("a resource path cannot interpolate a binding")
                        .with_span(name.span)
                        .with_note("the path is fixed when the game is compiled")
                        .with_note("write `\\$` for a dollar sign"),
                );
            }
            StrPart::Text(written) => {
                if let Some(index) = written.text.find('\\') {
                    let at = written.text[..index].chars().count();
                    return Err(
                        Diagnostic::error("a resource path cannot contain a backslash")
                            .with_span(written.spans[at])
                            .with_note("paths use `/` as the separator on every platform"),
                    );
                }
                path.push_str(&written.text);
            }
        }
    }
    Ok(path)
}

/// Reports a resource path that is not a plain relative path, judged the
/// same way on every host. Backslashes cannot occur: [`path_text`] rejects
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

/// Checks a block, a handler's body or the body of a branch or a standalone
/// block, in its own scope. Returns its statements in the game's
/// representation, and whether they were all valid.
fn block<'a>(
    body: &'a [ast::Stmt],
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> (Vec<Stmt>, bool) {
    scope.enter_block(body);
    let mut checked = Vec::new();
    let mut ok = true;
    for stmt in body {
        match statement(stmt, scope, world, diagnostics) {
            Some(stmt) => checked.push(stmt),
            None => ok = false,
        }
    }
    scope.leave_block();
    (checked, ok)
}

/// Checks the body of a handler, and marks its end if it may stop a scripted
/// walk or a play.
fn handler_body<'a>(
    body: &'a [ast::Stmt],
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Stmt> {
    scope.calls = 0;
    let mut body = block(body, scope, world, diagnostics).0;
    let stops = contain(&body, &|stmt| matches!(stmt, Stmt::Stop { .. }));
    let releases = |stmt: &Stmt| matches!(stmt, Stmt::ReleaseLoop { .. } | Stmt::SetView { .. });
    // `on draw` runs before anything can be under way.
    if !world.drawing && (stops || contain(&body, &releases)) {
        body.push(Stmt::EndHandler { stops });
    }
    body
}

/// Ends `body`, a handler of a verb, as [`handler_body`] does if the verb's
/// `default` block, which it runs, may stop a scripted walk or a play. The
/// block does not do so itself there, as the handler may go on.
fn end_after_default(body: &mut Vec<Stmt>, default: &[Stmt]) {
    let Some(Stmt::EndHandler { stops }) = default.last() else {
        return;
    };
    if !contain(body, &|stmt| matches!(stmt, Stmt::Default { .. })) {
        return;
    }
    match body.last_mut() {
        Some(Stmt::EndHandler { stops: own }) => *own |= stops,
        _ => body.push(Stmt::EndHandler { stops: *stops }),
    }
}

/// Whether `wanted` is true of any of `stmts`, or of any in their blocks.
fn contain(stmts: &[Stmt], wanted: &dyn Fn(&Stmt) -> bool) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::If {
            branches,
            otherwise,
        } => {
            branches.iter().any(|branch| contain(&branch.body, wanted))
                || contain(otherwise, wanted)
        }
        Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
            contain(body, wanted)
        }
        _ => wanted(stmt),
    })
}

/// Checks a statement in a handler and converts it to the game's
/// representation.
fn statement<'a>(
    stmt: &'a ast::Stmt,
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    match stmt {
        ast::Stmt::Block(inner) => {
            if methods::block_too_deep(inner.open, scope, diagnostics) {
                return None;
            }
            let (body, ok) = block(&inner.body, scope, world, diagnostics);
            ok.then_some(Stmt::Block { body })
        }
        ast::Stmt::With(with) => with_statement(with, scope, world, diagnostics),
        ast::Stmt::Binding(binding) => {
            let (local, value) = scope.local(binding, diagnostics)?;
            Some(Stmt::Declare { local, value })
        }
        ast::Stmt::Call(call) => call_statement(call, scope, world, diagnostics),
        ast::Stmt::SetProperty(property) => property_statement(property, world, diagnostics),
        ast::Stmt::Method(call) => method_statement(call, scope, world, diagnostics),
        ast::Stmt::Supplied(call) => methods::supplied(call, scope, world, diagnostics),
        ast::Stmt::Assign(assign) => {
            let (var, value) = scope.assign(assign, diagnostics)?;
            Some(Stmt::Assign {
                var,
                op: assign.op,
                value,
                span: assign.target_span(),
                op_span: assign.op_span,
            })
        }
        ast::Stmt::If(chain) => {
            // Its branches are all as deep.
            let first = chain.branches[0].condition.span();
            if methods::block_too_deep(first, scope, diagnostics) {
                return None;
            }
            let mut ok = true;
            let mut branches = Vec::new();
            for branch in &chain.branches {
                let condition = scope.expect(
                    &branch.condition,
                    Type::Bool,
                    "an `if` condition must be a boolean; to test an integer, compare it, \
                     as in `$count != 0`",
                    diagnostics,
                );
                let (body, body_ok) = block(&branch.body, scope, world, diagnostics);
                ok &= body_ok;
                if let Some(condition) = condition {
                    branches.push(Branch { condition, body });
                }
            }
            let otherwise = match &chain.otherwise {
                Some(body) => {
                    let (body, body_ok) = block(body, scope, world, diagnostics);
                    ok &= body_ok;
                    body
                }
                None => Vec::new(),
            };
            (ok && branches.len() == chain.branches.len()).then_some(Stmt::If {
                branches,
                otherwise,
            })
        }
    }
}

/// Reports a statement that `on draw` cannot run, as it would show the
/// player something before the room is shown.
fn not_in_draw(what: &str, span: Span, instead: &str) -> Diagnostic {
    Diagnostic::error(format!("{what} cannot be used in `on draw`"))
        .with_span(span)
        .with_note("`on draw` prepares the room before it is shown, so it cannot show anything")
        .with_note(instead.to_string())
}

/// Checks an assignment to a property in a handler. The only property
/// that can be assigned is the room's `picture`.
fn property_statement(
    property: &Property,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let name = property.name.name.as_str();
    if name != "picture" {
        diagnostics.push(
            Diagnostic::error(format!("property `{name}` cannot be assigned in a handler"))
                .with_span(property.name.span)
                .with_note("only the room's `picture` can be assigned so far"),
        );
        return None;
    }
    match resolve(&property.value, "picture", Kind::Picture, world.names) {
        Ok(name) => {
            let picture = world.pictures[name];
            world.assigned[picture].set(true);
            Some(Stmt::Picture {
                picture,
                span: property.name.span.to(property.value.span()),
            })
        }
        Err(diagnostic) => {
            diagnostics.push(diagnostic);
            None
        }
    }
}

/// Checks a call to a built-in function and converts it to a statement.
fn call_statement(
    call: &Call,
    scope: &Scope,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let name = call.callee.name.as_str();
    if world.drawing && matches!(name, "print" | "quit") {
        let instead = if name == "print" {
            "print messages in `on enter`, which runs once the room is shown"
        } else {
            "end the game in `on enter`, once the room is shown"
        };
        diagnostics.push(not_in_draw(&format!("`{name}`"), call.callee.span, instead));
        return None;
    }
    let expected = match name {
        "print" => 1,
        "quit" => 0,
        "default" if world.in_method => {
            diagnostics.push(
                Diagnostic::error("`default` cannot be used in a method")
                    .with_span(call.callee.span)
                    .with_note(
                        "a method can run when there is no command; a handler for one can call \
                         `default()` before or after the method",
                    ),
            );
            return None;
        }
        "default" if world.commanding => 0,
        "default" if world.event == VERB_DEFAULT => {
            diagnostics.push(
                Diagnostic::error("`default` cannot be used in a verb's `default` block")
                    .with_span(call.callee.span)
                    .with_note("this block is what `default()` runs"),
            );
            return None;
        }
        "default" => {
            diagnostics.push(
                Diagnostic::error("`default` can only be used in a handler for a command")
                    .with_span(call.callee.span)
                    .with_note(
                        "`default()` runs the default action of the command the handler is for",
                    ),
            );
            return None;
        }
        _ => {
            let error = Diagnostic::error(format!("cannot find function `{name}`"))
                .with_span(call.callee.span)
                .with_note(if world.commanding && !world.in_method {
                    "the available functions are `print`, `quit` and `default`"
                } else {
                    "the available functions are `print` and `quit`"
                });
            diagnostics.push(match methods::needs_self(&call.callee, scope) {
                Some(note) => error.with_note(note),
                None => error,
            });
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
        ("print", Some(Expr::Str { parts, span })) => {
            let mut ok = true;
            let segments = parts
                .iter()
                .filter_map(|part| match part {
                    StrPart::Text(written) => Some(Segment::Written(written.clone())),
                    StrPart::Var(name) => {
                        let value = scope.interpolation(name, diagnostics);
                        ok &= value.is_some();
                        value.map(|(value, ty)| Segment::Value { value, ty })
                    }
                })
                .collect();
            ok.then_some(Stmt::Print {
                text: Text {
                    segments,
                    span: *span,
                },
            })
        }
        // Its text is checked for each object.
        ("print", Some(value)) if is_given(value, PropertyType::String) => Some(Stmt::Print {
            text: Text {
                segments: Vec::new(),
                span: value.span(),
            },
        }),
        ("print", Some(other)) => {
            diagnostics.push(
                Diagnostic::error("`print` requires a string literal")
                    .with_span(other.span())
                    .with_note("printing other values is not supported yet"),
            );
            None
        }
        ("default", _) => Some(Stmt::Default { span: call.span }),
        _ => Some(Stmt::Quit { span: call.span }),
    }
}

/// The methods, for notes about a method that cannot be found.
const METHODS_NOTE: &str = "the methods are `show`, `walk_to`, `stop`, `walk_blocked`, \
                            `is_facing`, `x` and `y`, on unmanaged objects, `move_to`, `remove`, \
                            `is_in` and `is_nowhere`, on managed objects, and `ego.has`, \
                            `ego.move_to`, `ego.set_view`, `ego.walk`, `ego.play`, \
                            `ego.release_loop`, `ego.stop`, `ego.has_loop`, \
                            `ego.walk_blocked`, `ego.has_control`, `ego.is_facing`, `ego.x` \
                            and `ego.y`";

fn unknown_method(call: &MethodCall) -> Diagnostic {
    Diagnostic::error(format!("cannot find method `{}`", call.method.name))
        .with_span(call.method.span)
        .with_note(METHODS_NOTE)
}

/// Reports a method call with the wrong number of arguments. `what` says
/// what they are.
fn argument_count(
    call: &MethodCall,
    expected: &[usize],
    what: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    let given = call.args.len();
    if expected.contains(&given) {
        return true;
    }
    let expected = match expected {
        [n] => format!("{n} argument{}", if *n == 1 { "" } else { "s" }),
        [some, more] => format!("{some} or {more} arguments"),
        _ => unreachable!("a method takes one or two numbers of arguments"),
    };
    diagnostics.push(
        Diagnostic::error(format!(
            "`{}` takes {expected} but {given} {} given",
            call.method.name,
            if given == 1 { "was" } else { "were" },
        ))
        .with_span(call.span)
        .with_note(what.to_string()),
    );
    false
}

/// Resolves the receiver of a location method, `method`, to a managed
/// object, or `None` if it is not one, which has been reported.
fn managed_object(
    name: &Ident,
    method: &str,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<ManagedClass> {
    match objects.names.get(name.name.as_str()) {
        Some(&(Kind::Object, _)) if name.name == "ego" => {
            let note = if method == "has" {
                "`ego.has(OBJECT)` tests whether the player carries an object".to_string()
            } else if method.starts_with("is_") {
                "`ego.has(OBJECT)` tests whether the player carries an object; `ego` itself is \
                 always in the current room"
                    .to_string()
            } else {
                "`ego` is always in the current room; `ego.move_to(ROOM)` moves it to another"
                    .to_string()
            };
            diagnostics.push(
                Diagnostic::error(if method == "has" {
                    "`ego.has` cannot test `ego` itself".to_string()
                } else {
                    format!("`{method}` cannot be called on `ego`")
                })
                .with_span(name.span)
                .with_note(note),
            );
            None
        }
        Some(&(Kind::Object, declared)) => match objects.classes[name.name.as_str()] {
            Class::Managed(class) => Some(class),
            Class::Any => Some(ANY_OBJECT),
            Class::Unmanaged(_) => {
                diagnostics.push(
                    Diagnostic::error(if method == "has" {
                        "`ego.has` can only test a managed object".to_string()
                    } else {
                        format!("`{method}` can only be called on a managed object")
                    })
                    .with_span(name.span)
                    .with_label(format!("`{}` is an unmanaged object", name.name))
                    .with_note_at(declared, "declared here")
                    .with_note(
                        "only managed objects have a location; an object is managed unless \
                         it is declared `unmanaged`",
                    ),
                );
                None
            }
        },
        Some(&(kind, declared)) => {
            diagnostics.push(
                Diagnostic::error(if method == "has" {
                    "`ego.has` takes an object".to_string()
                } else {
                    "a method can only be called on an object".to_string()
                })
                .with_span(name.span)
                .with_label(format!(
                    "`{}` is {} {}",
                    name.name,
                    kind.article(),
                    kind.noun()
                ))
                .with_note_at(declared, "declared here"),
            );
            None
        }
        None => {
            diagnostics.push(no_object(name));
            None
        }
    }
}

/// Resolves the argument of `move_to` or `is_in`: a room, or `ego`.
fn location_argument(
    call: &MethodCall,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Location> {
    let value = &call.args[0];
    let error = |span| {
        Diagnostic::error(format!("`{}` takes a room or `ego`", call.method.name)).with_span(span)
    };
    let Expr::Name(name) = value else {
        diagnostics.push(error(value.span()));
        return None;
    };
    match objects.names.get(name.name.as_str()) {
        Some(&(Kind::Object, _)) if name.name == "ego" => Some(Location::Ego),
        Some(&(Kind::Room, _)) => Some(Location::Room(objects.rooms[name.name.as_str()])),
        Some(&(kind, declared)) => {
            diagnostics.push(
                error(name.span)
                    .with_label(format!(
                        "`{}` is {} {}",
                        name.name,
                        kind.article(),
                        kind.noun()
                    ))
                    .with_note_at(declared, "declared here"),
            );
            None
        }
        None => {
            diagnostics.push(
                Diagnostic::error(format!("cannot find room `{}`", name.name)).with_span(name.span),
            );
            None
        }
    }
}

/// Checks `OBJECT.move_to(ROOM)`, `OBJECT.move_to(ego)` or
/// `OBJECT.remove()`.
fn move_statement(
    call: &MethodCall,
    scope: &Scope,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let objects = scope.objects();
    let method = call.method.name.as_str();
    let object = managed_object(&call.receiver, method, objects, diagnostics);
    let to = if method == "remove" {
        argument_count(call, &[0], "`remove` moves the object nowhere", diagnostics)
            .then_some(Location::Nowhere)
    } else if argument_count(
        call,
        &[1, 3],
        "the room to move the object to, or `ego` to give it to the player, and optionally \
         its position in the room",
        diagnostics,
    ) {
        location_argument(call, objects, diagnostics)
    } else {
        None
    };
    // The position's coordinates, checked like `show`'s.
    let position = if method == "move_to" && call.args.len() == 3 {
        let why = "`move_to` takes the column of the object's left edge and the row of its \
                   bottom edge";
        let x = scope.expect(&call.args[1], Type::Int, why, diagnostics);
        let y = scope.expect(&call.args[2], Type::Int, why, diagnostics);
        Some(x.zip(y))
    } else {
        None
    };
    let object = object?;
    let to = to?;
    let declared = objects.names[call.receiver.name.as_str()].1;
    let name = &call.receiver.name;
    let error = match (to, &position) {
        (Location::Ego, _) if !object.portable => Some(
            Diagnostic::error(format!(
                "object `{name}` cannot be carried, as it has no `name`"
            ))
            .with_span(call.args[0].span())
            .with_note_at(declared, "declared here")
            .with_note(PORTABLE_NOTE),
        ),
        (Location::Ego, Some(_)) => Some(
            Diagnostic::error("only a move to a room can give a position")
                .with_span(call.args[1].span().to(call.args[2].span()))
                .with_note("a carried object is not drawn, so it has no position"),
        ),
        (Location::Room(_), Some(_)) if !object.view => Some(
            Diagnostic::error(format!(
                "object `{name}` has no `view`, so it cannot be given a position"
            ))
            .with_span(call.args[1].span().to(call.args[2].span()))
            .with_note_at(declared, "declared here")
            .with_note("only an object with a `view` is drawn, so only it has a position"),
        ),
        (Location::Room(_), None) if object.view && !object.positioned => Some(
            Diagnostic::error(format!(
                "object `{name}` may not have a position yet, so `move_to` needs one"
            ))
            .with_span(call.span)
            .with_note_at(declared, "declared here")
            .with_note(format!(
                "`{name}` has a `view` but declares no `x` and `y`; give its position, as in \
                 `{name}.move_to({}, X, Y);`",
                match &call.args[0] {
                    Expr::Name(room) => room.name.as_str(),
                    _ => "ROOM",
                }
            )),
        ),
        _ => None,
    };
    if let Some(error) = error {
        diagnostics.push(error);
        return None;
    }
    let position = match position {
        Some(position) => Some(position?),
        None => None,
    };
    Some(Stmt::Move {
        object: object.index?,
        to,
        position,
        span: call.span,
    })
}

/// Checks `ego.move_to(ROOM)` or `ego.move_to(ROOM, X, Y)`.
fn ego_move_statement(
    call: &MethodCall,
    scope: &Scope,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    if !matches!(
        world.event,
        "key"
            | "walk_end"
            | "play_end"
            | "touch"
            | "take"
            | "drop"
            | VERB_DEFAULT
            | VERB_HANDLER
            | methods::METHOD
    ) {
        diagnostics.push(
            Diagnostic::error(format!(
                "`ego.move_to` cannot be used in `on {}`",
                world.event
            ))
            .with_span(call.span)
            .with_note(
                "`on draw`, `on enter` and `on exit` run as rooms change, so they cannot move \
                 `ego` to a room",
            )
            .with_note(
                "`ego.move_to` can be used in `on key`, `on walk_end`, `on play_end`, \
                 `on touch`, `on take`, `on drop`, and for verbs",
            ),
        );
        return None;
    }
    if !argument_count(
        call,
        &[1, 3],
        "the room to move `ego` to, and optionally its position there",
        diagnostics,
    ) {
        return None;
    }
    let room = match resolve(&call.args[0], "ego.move_to", Kind::Room, world.names) {
        Ok(name) => Some(scope.objects().rooms[name]),
        Err(diagnostic) => {
            diagnostics.push(diagnostic);
            None
        }
    };
    let position = if call.args.len() == 3 {
        let why = "`ego.move_to` takes the column of `ego`'s left edge and the row of its \
                   bottom edge";
        let x = scope.expect(&call.args[1], Type::Int, why, diagnostics);
        let y = scope.expect(&call.args[2], Type::Int, why, diagnostics);
        // Without a declared `ego`, its absence has been reported.
        if !world.ego_drawn && world.names.contains_key("ego") {
            diagnostics.push(
                Diagnostic::error("`ego` has no `view`, so it cannot be given a position")
                    .with_span(call.args[1].span().to(call.args[2].span()))
                    .with_note("only an `ego` with a `view` is drawn, so only it has a position"),
            );
            return None;
        }
        Some(x.zip(y)?)
    } else {
        None
    };
    Some(Stmt::MoveEgo {
        room: room?,
        position,
        span: call.span,
    })
}

/// Reports a use of `ego`, at `span`, that needs it to have a view, unless
/// `ego` is not declared, which has been reported. `what` is what is used.
fn ego_not_drawn(what: &str, span: Span, names: &Names, diagnostics: &mut Vec<Diagnostic>) {
    if names.contains_key("ego") {
        diagnostics.push(
            Diagnostic::error(format!("{what} needs `ego` to have a `view`"))
                .with_span(span)
                .with_note(
                    "only an `ego` with a `view` is drawn, so only it has a position and can be \
                     moved around a room",
                ),
        );
    }
}

const LOOP_NOTE: &str = "a loop of a view is named by its number, counting from 0";

const DIRECTIONS_NOTE: &str = "the directions are `north`, `south`, `east` and `west`";

/// The direction `argument` of `method` names. Only direction names are
/// meant there, whatever else has them.
fn direction_argument(
    argument: &Expr,
    method: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Direction> {
    let direction = match argument {
        Expr::Name(name) => Direction::ALL.into_iter().find(|d| d.name() == name.name),
        _ => None,
    };
    if direction.is_none() {
        diagnostics.push(
            Diagnostic::error(format!("`{method}` takes a direction"))
                .with_span(argument.span())
                .with_note(DIRECTIONS_NOTE),
        );
    }
    direction
}

/// Checks `ego.walk(DIRECTION, DISTANCE)`, `ego.walk(DIRECTION, DISTANCE,
/// STEP)`, `ego.play(LOOP)`, `ego.play(LOOP, TIME)`, `ego.release_loop()` or
/// `ego.stop()`.
fn motion_statement(
    call: &MethodCall,
    scope: &Scope,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let method = call.method.name.as_str();
    if method == "walk_to" || (method == "stop" && call.receiver.name != "ego") {
        return object_motion_statement(call, scope, world, diagnostics);
    }
    if call.receiver.name != "ego" {
        diagnostics.push(only_ego(call));
        return None;
    }
    // What a last argument that is left out is.
    let one = || {
        Some(game::Expr::Int {
            digits: "1".to_string(),
            span: call.span,
        })
    };
    let stmt = if method == "stop" {
        let what = "it ends `ego`'s scripted walk and play";
        argument_count(call, &[0], what, diagnostics).then_some(Stmt::Stop { span: call.span })
    } else if method == "release_loop" {
        let what = "it shows the loop for the way `ego` faces again";
        argument_count(call, &[0], what, diagnostics)
            .then_some(Stmt::ReleaseLoop { span: call.span })
    } else if method == "play" {
        let what = "the number of the loop, and optionally how long to show each cel";
        if !argument_count(call, &[1, 2], what, diagnostics) {
            return None;
        }
        let number = scope.expect(&call.args[0], Type::Int, LOOP_NOTE, diagnostics);
        let time = match call.args.get(1) {
            Some(time) => scope.expect(
                time,
                Type::Int,
                "the time is how long each cel is shown",
                diagnostics,
            ),
            None => one(),
        };
        number.zip(time).map(|(number, time)| Stmt::Play {
            number,
            time,
            span: call.span,
        })
    } else {
        let what = "the direction, the distance in pixels, and optionally how many pixels to \
                    move at a time";
        if !argument_count(call, &[2, 3], what, diagnostics) {
            return None;
        }
        let direction = direction_argument(&call.args[0], "ego.walk", diagnostics);
        let distance = scope.expect(
            &call.args[1],
            Type::Int,
            "the distance `ego` walks is a number of pixels",
            diagnostics,
        );
        let step = match call.args.get(2) {
            Some(step) => scope.expect(
                step,
                Type::Int,
                "the step is how many pixels `ego` moves at a time",
                diagnostics,
            ),
            None => one(),
        };
        direction
            .zip(distance)
            .zip(step)
            .map(|((direction, distance), step)| Stmt::Walk {
                direction,
                distance,
                step,
                span: call.span,
            })
    };
    if world.drawing {
        diagnostics.push(
            Diagnostic::error(format!("`ego.{method}` cannot be used in `on draw`"))
                .with_span(call.span)
                .with_note(
                    "`on draw` runs before `ego` is set up for the room; use `on enter` instead",
                ),
        );
        return None;
    }
    if !world.ego_drawn {
        ego_not_drawn(
            &format!("`ego.{method}`"),
            call.span,
            world.names,
            diagnostics,
        );
        return None;
    }
    stmt
}

/// Reports a method that only `ego` has, called on another object.
fn only_ego(call: &MethodCall) -> Diagnostic {
    let method = call.method.name.as_str();
    Diagnostic::error(format!("`{method}` can only be called on `ego`"))
        .with_span(call.method.span)
        .with_note(if method == "walk" {
            "an unmanaged object walks with `OBJECT.walk_to(X, Y)`"
        } else {
            "other objects do not have it yet"
        })
}

/// Checks `OBJECT.walk_to(X, Y)`, `OBJECT.walk_to(X, Y, STEP)` or
/// `OBJECT.stop()`, on an object other than `ego`.
fn object_motion_statement(
    call: &MethodCall,
    scope: &Scope,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let method = call.method.name.as_str();
    if call.receiver.name == "ego" {
        diagnostics.push(
            Diagnostic::error("`walk_to` cannot be called on `ego`")
                .with_span(call.method.span)
                .with_note("`ego` walks with `ego.walk(DIRECTION, DISTANCE)`"),
        );
        return None;
    }
    let what = format!("`{method}`");
    let object = walking_object(
        &call.receiver,
        &what,
        call.method.span,
        scope.objects(),
        diagnostics,
    );
    let stmt = if method == "stop" {
        argument_count(call, &[0], "it ends the object's walk", diagnostics)
            .then_some(())
            .and(object?)
            .map(|object| Stmt::StopObject {
                object,
                span: call.span,
            })
    } else {
        let what = "the column to walk to, the row, and optionally how many pixels to move at a \
                    time";
        if !argument_count(call, &[2, 3], what, diagnostics) {
            return None;
        }
        let why = "`walk_to` takes the column of the object's left edge and the row of its bottom \
                   edge";
        let x = scope.expect(&call.args[0], Type::Int, why, diagnostics);
        let y = scope.expect(&call.args[1], Type::Int, why, diagnostics);
        let step = match call.args.get(2) {
            Some(step) => scope.expect(
                step,
                Type::Int,
                "the step is how many pixels the object moves at a time",
                diagnostics,
            ),
            None => Some(game::Expr::Int {
                digits: "1".to_string(),
                span: call.span,
            }),
        };
        object?
            .zip(x.zip(y))
            .zip(step)
            .map(|((object, (x, y)), step)| Stmt::WalkTo {
                object,
                x,
                y,
                step,
                span: call.span,
            })
    };
    if world.drawing {
        diagnostics.push(not_in_draw(
            &what,
            call.method.span,
            "objects are set up after it runs, so start walks in `on enter`",
        ));
        return None;
    }
    stmt
}

/// Checks a question about an unmanaged object: `OBJECT.x()`,
/// `OBJECT.y()`, `OBJECT.walk_blocked()` or `OBJECT.is_facing(DIRECTION)`.
fn object_query(
    call: &MethodCall,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<game::Expr> {
    let method = call.method.name.as_str();
    let what = format!("`{method}`");
    let object = walking_object(
        &call.receiver,
        &what,
        call.method.span,
        objects,
        diagnostics,
    )?;
    let query = match method {
        "is_facing" => {
            if !argument_count(call, &[1], DIRECTIONS_NOTE, diagnostics) {
                return None;
            }
            EgoQuery::IsFacing(direction_argument(&call.args[0], method, diagnostics)?)
        }
        _ => {
            let (what, query) = match method {
                "x" => ("it gives the column of the object's left edge", EgoQuery::X),
                "y" => ("it gives the row of the object's bottom edge", EgoQuery::Y),
                _ => (
                    "it tests whether the object's last walk was blocked",
                    EgoQuery::WalkBlocked,
                ),
            };
            if !argument_count(call, &[0], what, diagnostics) {
                return None;
            }
            query
        }
    };
    if let Some(place) = objects.unready {
        diagnostics.push(
            Diagnostic::error(format!("`{method}` cannot be used on an object in {place}"))
                .with_span(call.method.span)
                .with_note(
                    "that runs before a room has set up its objects; use `on enter` instead",
                ),
        );
        return None;
    }
    Some(game::Expr::Object {
        object: object?,
        query,
        span: call.span,
    })
}

/// Checks a question about `ego`: `ego.x()`, `ego.y()`, `ego.has_control()`,
/// `ego.walk_blocked()` or `ego.is_facing(DIRECTION)`.
fn ego_query(
    call: &MethodCall,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<game::Expr> {
    let method = call.method.name.as_str();
    if call.receiver.name != "ego" {
        if method != "has_control" {
            return object_query(call, objects, diagnostics);
        }
        diagnostics.push(only_ego(call));
        return None;
    }
    let query = match method {
        "x" | "y" | "has_control" | "walk_blocked" => {
            let what = match method {
                "x" => "it gives the column of `ego`'s left edge",
                "y" => "it gives the row of `ego`'s bottom edge",
                "walk_blocked" => "it tests whether `ego`'s last scripted walk was blocked",
                _ => "it tests whether the player can move `ego`",
            };
            if !argument_count(call, &[0], what, diagnostics) {
                return None;
            }
            match method {
                "x" => EgoQuery::X,
                "y" => EgoQuery::Y,
                "walk_blocked" => EgoQuery::WalkBlocked,
                _ => EgoQuery::HasControl,
            }
        }
        _ => {
            if !argument_count(call, &[1], DIRECTIONS_NOTE, diagnostics) {
                return None;
            }
            EgoQuery::IsFacing(direction_argument(
                &call.args[0],
                "ego.is_facing",
                diagnostics,
            )?)
        }
    };
    if !objects.ego_drawn {
        let what = format!("`ego.{method}`");
        ego_not_drawn(&what, call.span, &objects.names, diagnostics);
        return None;
    }
    Some(game::Expr::Ego {
        query,
        span: call.span,
    })
}

/// Checks `ego.has_loop(LOOP)`.
fn loop_query(
    call: &MethodCall,
    scope: &Scope,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<game::Expr> {
    if call.receiver.name != "ego" {
        diagnostics.push(only_ego(call));
        return None;
    }
    if !argument_count(call, &[1], LOOP_NOTE, diagnostics) {
        return None;
    }
    let number = scope.expect(&call.args[0], Type::Int, LOOP_NOTE, diagnostics)?;
    let objects = scope.objects();
    if !objects.ego_drawn {
        ego_not_drawn("`ego.has_loop`", call.span, &objects.names, diagnostics);
        return None;
    }
    Some(game::Expr::HasLoop {
        number: Box::new(number),
        span: call.span,
    })
}

/// Checks `with ego.suspend_control { ... }`. Its body is checked even if it
/// has an error itself.
fn with_statement<'a>(
    with: &'a ast::With,
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    const USE: &str = "the only `with` statement is `with ego.suspend_control { ... }`";
    let (receiver, method) = (&with.receiver, &with.method);
    let errors = diagnostics.len();
    if method.name != "suspend_control" {
        diagnostics.push(
            Diagnostic::error(format!("`with` cannot be used with `{}`", method.name))
                .with_span(method.span)
                .with_note(USE),
        );
    } else if receiver.name != "ego" {
        diagnostics.push(
            Diagnostic::error("`suspend_control` can only be used on `ego`")
                .with_span(receiver.span)
                .with_note(USE),
        );
    } else if world.drawing {
        diagnostics.push(
            Diagnostic::error("`with ego.suspend_control` cannot be used in `on draw`")
                .with_span(with.span)
                .with_note(
                    "`on draw` runs before `ego` is set up for the room; use `on enter` instead",
                ),
        );
    } else if let Some(outer) = world.suspended {
        diagnostics.push(
            Diagnostic::error("`with ego.suspend_control` cannot be used inside another")
                .with_span(with.span)
                .with_note_at(outer, "control is already suspended here"),
        );
    } else if !world.ego_drawn {
        ego_not_drawn(
            "`with ego.suspend_control`",
            with.span,
            world.names,
            diagnostics,
        );
    }
    let valid = diagnostics.len() == errors && world.ego_drawn;
    let world = World {
        suspended: world.suspended.or(Some(with.span)),
        ..*world
    };
    if methods::block_too_deep(with.span, scope, diagnostics) {
        return None;
    }
    let (body, ok) = block(&with.body, scope, &world, diagnostics);
    (ok && valid).then_some(Stmt::SuspendControl {
        body,
        span: with.span,
    })
}

/// Checks a method call in an expression: `OBJECT.is_in(ROOM)`,
/// `OBJECT.is_in(ego)`, `OBJECT.is_nowhere()` or `ego.has(OBJECT)`, each a
/// boolean, or a question about `ego` (see [`ego_query`]).
fn query(
    call: &MethodCall,
    objects: &Objects,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<game::Expr> {
    let method = call.method.name.as_str();
    let (object, location) = match method {
        "x" | "y" | "has_control" | "is_facing" | "walk_blocked" => {
            return ego_query(call, objects, diagnostics);
        }
        "has" if call.receiver.name == "ego" => {
            if !argument_count(call, &[1], "it is the object to test", diagnostics) {
                return None;
            }
            let Expr::Name(name) = &call.args[0] else {
                diagnostics.push(
                    Diagnostic::error("`ego.has` takes an object").with_span(call.args[0].span()),
                );
                return None;
            };
            (
                managed_object(name, method, objects, diagnostics),
                Some(Location::Ego),
            )
        }
        "has" => {
            diagnostics.push(
                Diagnostic::error("`has` can only be called on `ego`")
                    .with_span(call.receiver.span)
                    .with_note(format!(
                        "to test where `{0}` is, write `ego.has({0})` or `{0}.is_in(ROOM)`",
                        call.receiver.name
                    )),
            );
            return None;
        }
        "is_in" => {
            let object = managed_object(&call.receiver, method, objects, diagnostics);
            let location = argument_count(call, &[1], "it is a room, or `ego`", diagnostics)
                .then(|| location_argument(call, objects, diagnostics))
                .flatten();
            (object, location)
        }
        "is_nowhere" => {
            let object = managed_object(&call.receiver, method, objects, diagnostics);
            let ok = argument_count(
                call,
                &[0],
                "it tests whether the object is nowhere",
                diagnostics,
            );
            (object, ok.then_some(Location::Nowhere))
        }
        "show" | "move_to" | "remove" | "set_view" | "walk" | "walk_to" | "play"
        | "release_loop" | "stop" => {
            diagnostics.push(
                Diagnostic::error(format!(
                    "`{method}` returns nothing, so it cannot be used as a value"
                ))
                .with_span(call.method.span)
                .with_note(format!(
                    "it is a statement, such as `{}.{method}(...);`",
                    call.receiver.name
                )),
            );
            return None;
        }
        _ => {
            diagnostics.push(unknown_method(call));
            return None;
        }
    };
    Some(game::Expr::IsIn {
        object: object?.index?,
        location: location?,
        span: call.span,
    })
}

/// Checks `ego.set_view(VIEW)`, and records the view as one `ego` can
/// have.
fn set_view_statement(
    call: &MethodCall,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    if call.receiver.name != "ego" {
        diagnostics.push(
            Diagnostic::error("`set_view` can only be called on `ego`")
                .with_span(call.method.span)
                .with_note("only `ego`'s view can be changed as the game runs, so far"),
        );
        return None;
    }
    if !argument_count(call, &[1], "it is the view to give `ego`", diagnostics) {
        return None;
    }
    let name = match resolve(&call.args[0], "set_view", Kind::View, world.names) {
        Ok(name) => name,
        Err(diagnostic) => {
            diagnostics.push(diagnostic);
            return None;
        }
    };
    // Without a declared `ego`, its absence has been reported.
    if !world.ego_drawn {
        if world.names.contains_key("ego") {
            diagnostics.push(
                Diagnostic::error("`ego.set_view` needs `ego` to have a `view`")
                    .with_span(call.span)
                    .with_note(
                        "give `ego` a `view` and a starting position, which it is drawn with \
                         until its view is changed",
                    ),
            );
        }
        return None;
    }
    // Handlers are checked area by area, room by room and object by
    // object, not in source order, so the earliest argument naming each
    // view is kept, and they are sorted once all are found.
    let view = world.views[name];
    let span = call.args[0].span();
    let mut ego_views = world.ego_views.borrow_mut();
    match ego_views.iter_mut().find(|(given, _)| *given == view) {
        Some((_, first)) if span.start < first.start => *first = span,
        Some(_) => {}
        None => ego_views.push((view, span)),
    }
    Some(Stmt::SetView {
        view,
        span: call.span,
    })
}

/// Checks a method call statement: `show`, on unmanaged objects, one that
/// moves a managed object, or `ego.set_view`.
fn method_statement<'a>(
    call: &MethodCall,
    scope: &mut Scope<'a>,
    world: &World,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Stmt> {
    let method = call.method.name.as_str();
    match method {
        "show" => {}
        "move_to" if call.receiver.name == "ego" => {
            return ego_move_statement(call, scope, world, diagnostics);
        }
        "move_to" | "remove" => return move_statement(call, scope, diagnostics),
        "set_view" => return set_view_statement(call, world, diagnostics),
        "walk" | "walk_to" | "play" | "release_loop" | "stop" => {
            return motion_statement(call, scope, world, diagnostics);
        }
        "is_in" | "is_nowhere" | "has" | "has_control" | "is_facing" | "walk_blocked"
        | "has_loop" | "x" | "y" => {
            diagnostics.push(
                Diagnostic::error(format!(
                    "`{method}` returns a value, so it cannot be a statement"
                ))
                .with_span(call.method.span)
                .with_note(match method {
                    "x" | "y" => format!("use its value, as in `var $at = ego.{method}();`"),
                    _ => format!(
                        "use it in a condition, such as `if {} {{ ... }}`",
                        match method {
                            "has" => "ego.has(candle)",
                            "has_control" => "ego.has_control()",
                            "walk_blocked" => "ego.walk_blocked()",
                            "is_facing" => "ego.is_facing(west)",
                            "has_loop" => "ego.has_loop(4)",
                            _ => "shell.is_in(beach)",
                        }
                    ),
                }),
            );
            return None;
        }
        _ => return methods::call(call, scope, world, diagnostics),
    }
    if world.drawing {
        diagnostics.push(not_in_draw(
            "`show`",
            call.method.span,
            "show objects in `on enter`, which shows them before any message",
        ));
        return None;
    }
    let receiver = &call.receiver;
    let object = match world.names.get(receiver.name.as_str()) {
        Some(&(Kind::Object, _)) if receiver.name == "ego" => {
            diagnostics.push(
                Diagnostic::error("`show` cannot be called on `ego`")
                    .with_span(receiver.span)
                    .with_note("`ego` is shown by the target, wherever the player is"),
            );
            return None;
        }
        Some(&(Kind::Object, declared)) => match scope.objects().classes[receiver.name.as_str()] {
            Class::Unmanaged(index) => index,
            Class::Any => Some(game::ANY),
            Class::Managed(_) => {
                diagnostics.push(
                    Diagnostic::error("`show` can only be called on an unmanaged object")
                        .with_span(receiver.span)
                        .with_label(format!("`{}` is a managed object", receiver.name))
                        .with_note_at(declared, "declared here")
                        .with_note(format!(
                            "objects are managed unless declared otherwise; a decorative object \
                             that `show` displays is declared `unmanaged object {}`",
                            receiver.name
                        )),
                );
                return None;
            }
        },
        Some(&(kind, declared)) => {
            diagnostics.push(
                Diagnostic::error("a method can only be called on an object")
                    .with_span(receiver.span)
                    .with_label(format!(
                        "`{}` is {} {}",
                        receiver.name,
                        kind.article(),
                        kind.noun()
                    ))
                    .with_note_at(declared, "declared here"),
            );
            return None;
        }
        None => {
            diagnostics.push(no_object(receiver));
            return None;
        }
    };
    if call.args.len() != 2 {
        let given = call.args.len();
        diagnostics.push(
            Diagnostic::error(format!(
                "`show` takes 2 arguments but {given} {} given",
                if given == 1 { "was" } else { "were" },
            ))
            .with_span(call.span)
            .with_note(
                "they are the column of the object's left edge and the row of its bottom edge",
            ),
        );
        return None;
    }
    let why = "`show` takes the column of the object's left edge and the row of its bottom edge";
    let x = scope.expect(&call.args[0], Type::Int, why, diagnostics);
    let y = scope.expect(&call.args[1], Type::Int, why, diagnostics);
    Some(Stmt::Show {
        object: object?,
        x: x?,
        y: y?,
        span: call.span,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_source;
    use crate::source::SourceFile;

    /// Checks `text` with resource files read from `files`, recording the
    /// paths read.
    fn check_files(text: &str, files: &[(&str, &[u8])]) -> (Option<Game>, Vec<Diagnostic>) {
        let file = SourceFile::new("t.qv", text);
        let mut read = |_, path: &str| match files.iter().find(|(name, _)| *name == path) {
            Some((_, data)) => Ok(data.to_vec()),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "not found")),
        };
        check(&parse_source(file).unwrap(), &mut read)
    }

    fn check_text(text: &str) -> Result<Game, Vec<Diagnostic>> {
        match check_files(text, &[("p.agp", b"picture data"), ("v.agv", b"view data")]) {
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
            [Stmt::Print { text }, Stmt::Quit { .. }]
                if text.written().as_deref() == Some("Hello, World!")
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
            messages("object ego { location = r; position = here; } room r {}"),
            ["property `position` is not supported yet"]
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
    fn ego_view() {
        let game = check_text(
            "object ego { view = v; x = 80; y = 140; location = r; } room r {} view v { file = \"v.agv\"; }",
        )
        .unwrap();
        assert_eq!(game.ego_view, Some(0));
        let view = &game.views[0];
        assert_eq!((view.name.as_str(), view.path.as_str()), ("v", "v.agv"));
        assert_eq!(view.data, b"view data");
        assert!(view.used);
        // The view is optional.
        let game = check_text("object ego { location = r; } room r {}").unwrap();
        assert_eq!(game.ego_view, None);
        assert!(game.views.is_empty());
    }

    #[test]
    fn room_exits() {
        // Without a view for ego, with a warning (see below).
        let (game, _) = check_files(
            "object ego { location = beach; }\n\
             room beach { east = cove; south = beach; }\n\
             room cove { west = beach; north = cove; }",
            &[],
        );
        let game = game.unwrap();
        let exits = |room: &Room| -> Vec<(Direction, usize)> {
            room.exits
                .iter()
                .map(|exit| (exit.direction, exit.room))
                .collect()
        };
        // In declaration order; an exit may lead back to the same room, and
        // may name a room declared later.
        assert_eq!(
            exits(&game.rooms[0]),
            [(Direction::East, 1), (Direction::South, 0)]
        );
        assert_eq!(
            exits(&game.rooms[1]),
            [(Direction::West, 0), (Direction::North, 1)]
        );
        // Each is located at its property's name.
        assert_eq!(game.rooms[0].exits[0].span, Span::new(46, 50));
        // Exits are optional.
        let game = check_text("object ego { location = r; } room r {}").unwrap();
        assert!(game.rooms[0].exits.is_empty());
    }

    #[test]
    fn exits_without_a_view_for_ego_are_warned_about_once() {
        let source = "object ego { location = r; }\n\
                      room r { west = s; east = s; }\n\
                      room s { west = r; }";
        let (game, diagnostics) = check_files(source, &[]);
        // The exits are still part of the game.
        assert_eq!(game.unwrap().rooms[0].exits.len(), 2);
        assert_eq!(diagnostics.len(), 1);
        let warning = &diagnostics[0];
        assert!(!warning.is_error());
        assert_eq!(
            warning.message,
            "`ego` has no view, so the player cannot walk it through exits"
        );
        // At the first exit.
        let at = source.find("west").unwrap();
        assert_eq!(warning.span, Some(Span::new(at, at + 4)));
        // With a view, there is nothing to warn about.
        let (_, diagnostics) = check_files(
            "object ego { location = r; view = v; x = 80; y = 140; }\n\
             view v { file = \"v.agv\"; }\n\
             room r { east = r; }",
            &[("v.agv", b"v")],
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    #[test]
    fn room_exit_errors() {
        let room = |properties: &str| {
            format!(
                "object ego {{ location = r; }} room r {{ {properties} }}\n\
                 picture p {{ file = \"p.agp\"; }}"
            )
        };
        let errors = check_text(&room("picture = p; east = p;")).unwrap_err();
        assert_eq!(errors[0].message, "`east` must name a room");
        assert_eq!(errors[0].label.as_deref(), Some("`p` is a picture"));
        assert_eq!(
            errors[0].notes.last().unwrap().message,
            "`east` names the room `ego` goes to when it walks off the room's east edge"
        );
        let errors = check_text(&room("picture = p; west = cove;")).unwrap_err();
        assert_eq!(errors[0].message, "cannot find room `cove`");
        assert_eq!(
            messages(&room("picture = p; north = \"r\";")),
            ["`north` must name a room"]
        );
        assert_eq!(
            messages(&room("picture = p; south = r; south = r;")),
            ["`south` is set more than once"]
        );
        let errors = check_text(&room("picture = p; up = r;")).unwrap_err();
        assert_eq!(errors[0].message, "property `up` is not supported yet");
        assert_eq!(
            errors[0].notes[0].message,
            "only `picture`, `north`, `south`, `east` and `west` are supported on rooms so far"
        );
    }

    #[test]
    fn ego_position() {
        let game = check_text("object ego { location = r; x = 0; y = 140; } room r {}").unwrap();
        let position = game.ego_position.unwrap();
        assert_eq!(position.x.digits, "0");
        assert_eq!(position.x.span, Span::new(31, 32));
        assert_eq!(position.y.value(), Some(140));
        // Without a view, the position is optional.
        let game = check_text("object ego { location = r; } room r {}").unwrap();
        assert_eq!(game.ego_position, None);
        // Ranges are the target's, so the digits are kept exactly.
        let game =
            check_text("object ego { location = r; x = 99999999999999999999; y = 7; } room r {}")
                .unwrap();
        let x = game.ego_position.unwrap().x;
        assert_eq!(x.digits, "99999999999999999999");
        assert_eq!(x.value(), None);
    }

    #[test]
    fn ego_position_errors() {
        let ego =
            |properties: &str| format!("object ego {{ location = r; {properties} }} room r {{}}");
        let errors = check_text(&ego("x = 80;")).unwrap_err();
        assert_eq!(errors[0].message, "`ego` has `x` but no `y`");
        assert_eq!(errors[0].span, Some(Span::new(27, 28)));
        assert_eq!(
            errors[0].notes[0].message,
            "`x` and `y` give `ego`'s position when the game starts"
        );
        assert_eq!(messages(&ego("y = 80;")), ["`ego` has `y` but no `x`"]);
        assert_eq!(
            messages(&ego("x = r; y = \"1\";")),
            [
                "`x` must be an integer literal",
                "`y` must be an integer literal"
            ]
        );
        assert_eq!(
            messages(&ego("x = 1; y = 2; x = 3;")),
            ["`x` is set more than once"]
        );
        let errors = check_text(
            "object ego { location = r; view = v; } room r {} view v { file = \"v.agv\"; }",
        )
        .unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "`ego` has a `view` but no starting position"
        );
        assert_eq!(errors[0].span, Some(Span::new(27, 31)));
        // An integer is not a name.
        let errors = check_text("object ego { location = 3; } room r {}").unwrap_err();
        assert_eq!(errors[0].message, "`location` must name a room");
        assert_eq!(
            errors[0].label.as_deref(),
            Some("this is an integer literal")
        );
        assert_eq!(
            messages(&ego("z = 1;")),
            ["property `z` is not supported yet"]
        );
    }

    #[test]
    fn view_errors() {
        let ego = |value: &str| {
            format!(
                "object ego {{ location = r; view = {value}; x = 0; y = 50; }} room r {{}}\n\
                 view v {{ file = \"v.agv\"; }} picture p {{ file = \"p.agp\"; }}"
            )
        };
        let errors = check_text(&ego("p")).unwrap_err();
        assert_eq!(errors[0].message, "`view` must name a view");
        assert_eq!(errors[0].label.as_deref(), Some("`p` is a picture"));
        assert_eq!(messages(&ego("w")), ["cannot find view `w`"]);
        assert_eq!(messages(&ego("\"v.agv\"")), ["`view` must name a view"]);
        assert_eq!(
            messages(
                "object ego { location = r; view = v; view = v; x = 0; y = 50; } room r {}\n\
                 view v { file = \"v.agv\"; }"
            ),
            ["`view` is set more than once"]
        );
        // A room's picture must not be a view.
        let errors = check_text(
            "object ego { location = r; view = v; x = 0; y = 50; } room r { picture = v; }\n\
             view v { file = \"v.agv\"; }",
        )
        .unwrap_err();
        assert_eq!(errors[0].message, "`picture` must name a picture");
        assert_eq!(errors[0].label.as_deref(), Some("`v` is a view"));
        // Declaration errors name the kind.
        let view = |body: &str| {
            format!(
                "object ego {{ location = r; view = v; x = 0; y = 50; }} room r {{}} view v {{ {body} }}"
            )
        };
        assert_eq!(
            messages(&view("")),
            ["view `v` has no `file` or `directory`"]
        );
        let errors = check_text(&view("file = \"v.agv\"; loops = many;")).unwrap_err();
        assert_eq!(errors[0].message, "unknown view property `loops`");
        assert_eq!(
            errors[0].notes[0].message,
            "a view's properties are `file`, the path of its file, or instead `directory`, \
             the path of a directory of frames, with `palette`; either can have `walk_from`"
        );
        assert_eq!(
            messages(&view("file = \"/v.agv\";")),
            ["resource path must be relative"]
        );
        assert_eq!(
            messages(&view("file = \"missing.agv\";")),
            ["cannot read `missing.agv`"]
        );
    }

    /// Resource files, and one directory, `art/`, with `entries`.
    struct Dir<'a> {
        entries: &'a [(&'a str, EntryKind)],
    }

    impl Files for Dir<'_> {
        fn read(&mut self, _: Span, path: &str, _: FileKind) -> io::Result<Vec<u8>> {
            match path {
                "v.agv" => Ok(b"view data".to_vec()),
                _ => Err(io::Error::new(io::ErrorKind::NotFound, "not found")),
            }
        }

        fn list(&mut self, _: Span, path: &str) -> io::Result<Vec<Entry>> {
            match path {
                "art" | "art/" => Ok(self
                    .entries
                    .iter()
                    .map(|(name, kind)| Entry {
                        name: name.to_string(),
                        kind: kind.clone(),
                    })
                    .collect()),
                _ => Err(io::Error::new(io::ErrorKind::NotFound, "not found")),
            }
        }
    }

    /// Checks a game whose `ego` has the view `v`, declared with `body`,
    /// with the directory `art/` holding `entries`.
    fn check_dir(body: &str, entries: &[(&str, EntryKind)]) -> (Option<Game>, Vec<Diagnostic>) {
        let text = format!(
            "object ego {{ location = r; view = v; x = 0; y = 50; }} room r {{}}\n\
             view v {{ {body} }}"
        );
        let file = SourceFile::new("t.qv", &text);
        check(&parse_source(file).unwrap(), &mut Dir { entries })
    }

    /// The frames found in `art/`, or the errors.
    fn frames_in(entries: &[&str]) -> Result<Vec<Vec<String>>, Vec<String>> {
        let entries: Vec<_> = entries
            .iter()
            .map(|&name| (name, EntryKind::File))
            .collect();
        match check_dir(r#"directory = "art/";"#, &entries) {
            (Some(game), _) => Ok(game.views[0].frames.clone().unwrap().loops),
            (None, diagnostics) => Err(diagnostics.into_iter().map(|d| d.message).collect()),
        }
    }

    #[test]
    fn walk_from() {
        let entries = [("00-00.png", EntryKind::File)];
        for (body, walk_from) in [
            (r#"file = "v.agv";"#, 0),
            (r#"file = "v.agv"; walk_from = 0;"#, 0),
            (r#"file = "v.agv"; walk_from = 1;"#, 1),
            (r#"walk_from = 1; directory = "art/";"#, 1),
        ] {
            let (game, diagnostics) = check_dir(body, &entries);
            assert!(diagnostics.is_empty(), "{body}: {diagnostics:?}");
            assert_eq!(game.unwrap().views[0].walk_from, walk_from, "{body}");
        }
        let errors = |body: &str| -> Vec<(String, usize)> {
            let (game, diagnostics) = check_dir(body, &entries);
            assert!(game.is_none(), "{body}");
            diagnostics
                .into_iter()
                .map(|d| (d.message, d.span.unwrap().start))
                .collect()
        };
        // Errors are located at the value.
        let start = "object ego { location = r; view = v; x = 0; y = 50; } room r {}\n\
                     view v { file = \"v.agv\"; walk_from = "
            .len();
        for value in ["2", "256", "true", "one", "\"1\"", "0 + 1"] {
            let body = format!(r#"file = "v.agv"; walk_from = {value};"#);
            let found = errors(&body);
            assert_eq!(found.len(), 1, "{body}");
            assert_eq!(found[0].0, "`walk_from` must be `0` or `1`", "{body}");
            assert_eq!(found[0].1, start, "{body}");
        }
        assert_eq!(
            errors(r#"file = "v.agv"; walk_from = 1; walk_from = 1;"#)[0].0,
            "`walk_from` is set more than once"
        );
        // A picture has none.
        let errors = check_text(
            "object ego { location = r; } room r { picture = p; }\n\
             picture p { file = \"p.agp\"; walk_from = 1; }",
        )
        .unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message == "unknown picture property `walk_from`")
        );
    }

    #[test]
    fn directory_view_declarations() {
        let errors = |body: &str| -> Vec<String> {
            let (game, diagnostics) = check_dir(body, &[("00-00.png", EntryKind::File)]);
            assert!(game.is_none());
            diagnostics.into_iter().map(|d| d.message).collect()
        };
        for body in [
            r#"directory = "art/";"#,
            r#"directory = "art";"#,
            r#"directory = "art/"; palette = strict;"#,
            r#"palette = strict; directory = "art";"#,
        ] {
            let (game, diagnostics) = check_dir(body, &[("00-00.png", EntryKind::File)]);
            assert!(diagnostics.is_empty(), "{body}: {diagnostics:?}");
            let view = &game.unwrap().views[0];
            assert!(view.data.is_empty());
            assert!(view.path.starts_with("art"));
            assert_eq!(view.frames.as_ref().unwrap().loops, [["00-00.png"]]);
        }
        assert_eq!(
            errors(r#"file = "v.agv"; directory = "art/";"#),
            ["view `v` has both `file` and `directory`"]
        );
        assert_eq!(
            errors(r#"file = "v.agv"; palette = strict;"#),
            ["`palette` is only allowed with `directory`"]
        );
        assert_eq!(
            errors("palette = strict;"),
            [
                "`palette` is only allowed with `directory`",
                "view `v` has no `file` or `directory`"
            ]
        );
        for (body, palette) in [
            (r#"directory = "art/";"#, Palette::Strict),
            (r#"directory = "art/"; palette = strict;"#, Palette::Strict),
            (
                r#"directory = "art/"; palette = normalize;"#,
                Palette::Normalize,
            ),
        ] {
            let (game, _) = check_dir(body, &[("00-00.png", EntryKind::File)]);
            let frames = game.unwrap().views[0].frames.clone().unwrap();
            assert_eq!(frames.palette, palette, "{body}");
        }
        for value in ["exact", r#""strict""#, "1"] {
            assert_eq!(
                errors(&format!(r#"directory = "art/"; palette = {value};"#)),
                ["`palette` must be `strict` or `normalize`"]
            );
        }
        assert_eq!(
            errors(r#"directory = "art/"; directory = "art/";"#),
            ["`directory` is set more than once"]
        );
        assert_eq!(
            errors(r#"directory = "art/"; palette = strict; palette = strict;"#),
            ["`palette` is set more than once"]
        );
        assert_eq!(
            errors("directory = art;"),
            ["`directory` must be a string literal"]
        );
        assert_eq!(
            errors(r#"directory = "/art/";"#),
            ["resource path must be relative"]
        );
        assert_eq!(
            errors(r#"directory = "C:art/";"#),
            ["resource path must be relative"]
        );
        assert_eq!(
            errors(r#"directory = "art\\x";"#),
            ["a resource path cannot contain a backslash"]
        );
        assert_eq!(
            errors(r#"directory = "missing/";"#),
            ["cannot read the directory `missing/`"]
        );
        // Pictures take neither property.
        let text = "object ego { location = r; } room r { picture = p; }\n\
                    picture p { file = \"p.agp\"; directory = \"art/\"; palette = strict; }";
        assert_eq!(
            messages(text),
            [
                "unknown picture property `directory`",
                "unknown picture property `palette`"
            ]
        );
    }

    #[test]
    fn directories_cannot_be_listed_without_a_host_that_lists() {
        let (game, diagnostics) = check_files(
            "object ego { location = r; view = v; x = 0; y = 50; } room r {}\n\
             view v { directory = \"art/\"; }",
            &[],
        );
        assert!(game.is_none());
        assert_eq!(diagnostics[0].message, "cannot read the directory `art/`");
    }

    #[test]
    fn frames_are_ordered_by_loop_and_cel() {
        let mut names: Vec<String> = (0..=10).rev().map(|c| format!("00-{c:02}.png")).collect();
        names.extend(["01-00.png", "02-01.Png", "02-00.PNG"].map(String::from));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_eq!(
            frames_in(&names),
            Ok(vec![
                (0..=10).map(|c| format!("00-{c:02}.png")).collect(),
                vec!["01-00.png".to_string()],
                vec!["02-00.PNG".to_string(), "02-01.Png".to_string()],
            ])
        );
        // Other files are ignored.
        assert_eq!(
            frames_in(&[
                "00-00.png",
                "notes.txt",
                "00-01.png.bak",
                "README",
                ".png.txt",
                "png"
            ]),
            Ok(vec![vec!["00-00.png".to_string()]])
        );
    }

    #[test]
    fn frame_names_are_checked() {
        for name in [
            "0-1.png",
            "00_01.png",
            "00-01-old.png",
            "000-01.png",
            "aa-00.png",
            "00-+1.png",
            ".png",
            "-.png",
            "00-0\u{e9}.png",
            "\u{661}\u{660}-00.png",
        ] {
            assert_eq!(
                frames_in(&["00-00.png", name]),
                Err(vec![format!("`art/{name}` is not named like a frame")]),
                "{name}"
            );
        }
        assert_eq!(
            frames_in(&["00-00.png", "00-00.PNG", "00-01.png"]),
            Err(vec![
                "`art/00-00.PNG` and `art/00-00.png` are the same frame".to_string()
            ])
        );
        assert_eq!(
            frames_in(&[]),
            Err(vec!["the directory `art/` has no frames".to_string()])
        );
        assert_eq!(
            frames_in(&["notes.txt"]),
            Err(vec!["the directory `art/` has no frames".to_string()])
        );
    }

    #[test]
    fn frames_are_numbered_without_gaps() {
        assert_eq!(
            frames_in(&["00-01.png"]),
            Err(vec!["frame `art/00-00.png` is missing".to_string()])
        );
        assert_eq!(
            frames_in(&[
                "00-00.png",
                "00-01.png",
                "00-03.png",
                "00-05.png",
                "01-00.png"
            ]),
            Err(vec!["frame `art/00-02.png` is missing".to_string()])
        );
        assert_eq!(
            frames_in(&["00-00.png", "02-00.png"]),
            Err(vec!["frame `art/01-00.png` is missing".to_string()])
        );
        let (_, diagnostics) = check_dir(
            r#"directory = "art";"#,
            &[
                ("00-00.png", EntryKind::File),
                ("04-00.png", EntryKind::File),
                ("05-01.png", EntryKind::File),
            ],
        );
        let found: Vec<_> = diagnostics
            .iter()
            .map(|d| (d.message.as_str(), d.notes[0].message.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "frame `art/01-00.png` is missing",
                    "loops 1 to 3 have no frames, but loop 4 has; loops are numbered from 0 \
                     with no gaps"
                ),
                (
                    "frame `art/05-00.png` is missing",
                    "loop 5 has a frame for cel 1; each loop's cels are numbered from 0 with \
                     no gaps"
                ),
            ]
        );
    }

    #[test]
    fn frames_must_be_regular_files() {
        let unknown = EntryKind::Unknown("permission denied".to_string());
        for (kind, message, label) in [
            (
                EntryKind::Directory,
                "frame `art/00-01.png` is not a regular file",
                "it is a directory",
            ),
            (
                EntryKind::BrokenLink,
                "frame `art/00-01.png` is not a regular file",
                "it is a symbolic link to nothing",
            ),
            (
                EntryKind::Special,
                "frame `art/00-01.png` is not a regular file",
                "it is a special file, such as a FIFO or a device",
            ),
            (
                unknown,
                "cannot read frame `art/00-01.png`",
                "permission denied",
            ),
        ] {
            let (game, diagnostics) = check_dir(
                r#"directory = "art/";"#,
                &[("00-00.png", EntryKind::File), ("00-01.png", kind.clone())],
            );
            assert!(game.is_none());
            assert_eq!(diagnostics.len(), 1);
            assert_eq!(diagnostics[0].message, message);
            assert_eq!(diagnostics[0].label.as_deref(), Some(label));
            // Entries not named like frames are ignored whatever they are.
            let (game, diagnostics) = check_dir(
                r#"directory = "art/";"#,
                &[
                    ("00-00.png", EntryKind::File),
                    ("old", kind.clone()),
                    ("00-01.txt", kind),
                ],
            );
            assert!(diagnostics.is_empty());
            assert!(game.is_some());
        }
    }

    #[test]
    fn unused_resources_are_read_and_reported_in_order() {
        let (game, diagnostics) = check_files(
            "object ego { location = r; } room r {}\n\
             view v { file = \"v.agv\"; } picture p { file = \"p.agp\"; }",
            &[("p.agp", b"p"), ("v.agv", b"v")],
        );
        let game = game.unwrap();
        assert_eq!(game.views[0].data, b"v");
        assert!(!game.views[0].used);
        let warnings: Vec<_> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            warnings,
            ["view `v` is never used", "picture `p` is never used"]
        );
        assert!(diagnostics.iter().all(|d| !d.is_error()));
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
        // Rooms are open: a second declaration is a fragment.
        assert!(check_text("object ego { location = r; } room r {} room r {}").is_ok());
        let errors = check_text("object ego { location = r; } room r {} object r {}").unwrap_err();
        assert_eq!(errors[0].notes.len(), 1);
        // Pictures cannot be reopened, and share the namespace.
        let pictures = "picture p { file = \"p.agp\"; } picture p { file = \"p.agp\"; }";
        let errors = check_text(&format!(
            "object ego {{ location = r; }} room r {{ picture = p; }} {pictures}"
        ))
        .unwrap_err();
        assert_eq!(errors[0].message, "`p` is declared more than once");
        assert_eq!(
            errors[0].notes[1].message,
            "pictures are resources, not open declarations, so they cannot be reopened"
        );
        assert_eq!(
            messages("object ego { location = r; } room r {} picture r { file = \"p.agp\"; }"),
            ["`r` is declared more than once"]
        );
        let errors = check_text(
            "object ego { location = r; view = v; x = 0; y = 50; } room r {}\n\
             view v { file = \"v.agv\"; } view v { file = \"v.agv\"; }",
        )
        .unwrap_err();
        assert_eq!(errors[0].message, "`v` is declared more than once");
        assert_eq!(
            errors[0].notes[1].message,
            "views are resources, not open declarations, so they cannot be reopened"
        );
        assert_eq!(
            messages(
                "object ego { location = r; } room r { picture = p; }\n\
                 picture p { file = \"p.agp\"; } view p { file = \"v.agv\"; }"
            ),
            ["`p` is declared more than once"]
        );
        assert_eq!(
            messages("object ego { location = r; } unmanaged object key {} room r {}"),
            ["object `key` has no `view`"]
        );
    }

    #[test]
    fn handler_errors() {
        assert_eq!(
            messages("object ego { location = r; } room r { on exit {} }"),
            ["unknown event or verb `exit`"]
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
    fn bindings_and_statements() {
        use crate::game::{BinaryOp, Binding, Expr, Var};
        let text = "let $bonus = 5;\n\
                    var $score = $bonus * 2;\n\
                    object ego { location = r; }\n\
                    room r {\n\
                        var $visits = 0;\n\
                        var $first = $visits == 0 && true;\n\
                        on enter {\n\
                            $score += $bonus;\n\
                            if !$first { $visits = ($visits + 1) % 3; } else if $score > 9 {} else { quit(); }\n\
                        }\n\
                    }";
        let game = check_text(text).unwrap();
        let at = |needle: &str| {
            let start = text.find(needle).unwrap();
            Span::new(start, start + needle.len())
        };
        let int = |digits: &str, span| Expr::Int {
            digits: digits.to_string(),
            span,
        };
        assert_eq!(
            game.globals,
            [
                Binding {
                    name: "$bonus".to_string(),
                    span: at("$bonus"),
                    mutable: false,
                    ty: Type::Int,
                    value: int("5", at("5")),
                    others: Vec::new(),
                    owner: None,
                    used: true,
                },
                Binding {
                    name: "$score".to_string(),
                    span: at("$score"),
                    mutable: true,
                    ty: Type::Int,
                    value: Expr::Binary {
                        op: BinaryOp::Mul,
                        lhs: Box::new(Expr::Var {
                            var: Var::Global(0),
                            span: Span::new(29, 35),
                        }),
                        rhs: Box::new(int("2", Span::new(38, 39))),
                        op_span: Span::new(36, 37),
                        span: Span::new(29, 39),
                    },
                    others: Vec::new(),
                    owner: None,
                    used: true,
                },
            ]
        );
        let room = &game.rooms[0];
        let names: Vec<_> = room
            .bindings
            .iter()
            .map(|b| (b.name.as_str(), b.mutable, b.ty))
            .collect();
        assert_eq!(
            names,
            [("$visits", true, Type::Int), ("$first", true, Type::Bool)]
        );
        let [
            Stmt::Assign { var, op, value, .. },
            Stmt::If {
                branches,
                otherwise,
            },
        ] = room.on_enter.as_slice()
        else {
            panic!("unexpected statements: {:?}", room.on_enter);
        };
        assert_eq!((*var, *op), (Var::Global(1), Some(BinaryOp::Add)));
        assert!(matches!(
            value,
            Expr::Var {
                var: Var::Global(0),
                ..
            }
        ));
        assert_eq!(branches.len(), 2);
        assert!(matches!(
            &branches[0].condition,
            Expr::Not { operand, .. } if matches!(**operand, Expr::Var { var: Var::Room(1), .. })
        ));
        // Parentheses are gone.
        assert!(matches!(
            &branches[0].body[..],
            [Stmt::Assign { var: Var::Room(0), op: None, value: Expr::Binary { op: BinaryOp::Rem, lhs, .. }, .. }]
                if matches!(**lhs, Expr::Binary { op: BinaryOp::Add, .. })
        ));
        // Spans include parentheses inside the expression.
        let [Stmt::Assign { value, .. }] = &branches[0].body[..] else {
            unreachable!()
        };
        let span = value.span();
        assert_eq!(&text[span.start..span.end], "($visits + 1) % 3");
        assert!(branches[1].body.is_empty());
        assert!(matches!(otherwise[..], [Stmt::Quit { .. }]));
    }

    /// Checks `text`, which must fail, and describes each error: its
    /// message, the text at its span, and its notes.
    fn explain(text: &str) -> Vec<(String, &str, Vec<String>)> {
        check_text(text)
            .err()
            .unwrap_or_default()
            .into_iter()
            .filter(Diagnostic::is_error)
            .map(|d| {
                let span = d.span.expect("a span");
                let notes = d.notes.into_iter().map(|n| n.message).collect();
                (d.message, &text[span.start..span.end], notes)
            })
            .collect()
    }

    #[test]
    fn object_bindings() {
        use crate::game::Var;
        let text = "let $dim = 2; var $lit = 7;\
            object lamp { let $most = $dim * 2; var $lit = false; var $spare = 1; words = \"lamp\"; name = \"a lamp\";\
                on take { $lit = true; if $lit && $left == 0 {} } }\
            var $left = lamp.$most;\
            unmanaged object crab { view = v; var $steps = 0; } view v { file = \"v.agv\"; }\
            object lamp { var $late = 0; on drop { let $lit = $late; $late = $lit + $dim; } }\
            object ego { location = r; }\
            room r { on enter { lamp.$lit = !lamp.$lit; crab.$steps += lamp.$most; $lit = 1; } }";
        let errors = explain(text);
        // `$left` is declared after the first fragment's handler.
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].0, "cannot find variable `$left`");
        let game = check_text(&text.replace(" && $left == 0", "")).unwrap();
        let globals: Vec<_> = game
            .globals
            .iter()
            .map(|b| (b.name.as_str(), b.owner.is_some(), b.used))
            .collect();
        assert_eq!(
            globals,
            [
                ("$dim", false, true),
                ("$lit", false, true),
                ("$most", true, true),
                ("$lit", true, true),
                ("$spare", true, false),
                ("$left", false, true),
                ("$steps", true, true),
                ("$late", true, true),
            ]
        );
        let target = |stmt: &Stmt| match stmt {
            Stmt::Assign { var, .. } => *var,
            _ => panic!("expected an assignment"),
        };
        // The object's own `$lit` shadows the global one in its handlers,
        // and nowhere else.
        let lamp = &game.managed[0];
        assert_eq!(target(&lamp.on_take.as_ref().unwrap()[0]), Var::Global(3));
        let entered: Vec<_> = game.rooms[0].on_enter.iter().map(target).collect();
        assert_eq!(entered, [Var::Global(3), Var::Global(6), Var::Global(1)]);
    }

    #[test]
    fn object_binding_visibility() {
        let on_take = |before: &str, body: &str, after: &str| {
            format!(
                "{before} object lamp {{ on take {{ {body} }} words = \"lamp\"; \
                 name = \"a lamp\"; {after} }} object ego {{ location = r; }} room r {{}}"
            )
        };
        // Before its declaration, a plain name means the global binding.
        let game = check_text(&on_take("var $n = 1;", "$n = 2;", "var $n = 0;")).unwrap();
        assert!(!game.globals[1].used);
        assert_eq!(
            explain(&on_take("", "$n = 2;", "var $n = 0;"))[0].2,
            [
                "`$n` is declared later, here",
                "a variable can only be used after its declaration"
            ]
        );
        // Naming the object works anywhere.
        let game = check_text(&on_take("", "lamp.$n = 2;", "var $n = 0;")).unwrap();
        assert!(game.globals[0].used);
        // An initializer can use the binding it shadows.
        check_text(&game_with(
            "let $n = 1; object lamp { let $n = $n + 1; }",
            "",
        ))
        .unwrap();
    }

    #[test]
    fn object_binding_errors() {
        let lamp = "object lamp { var $lit = false; let $most = 3; }";
        let one = |items: &str, room: &str| {
            let text = game_with(items, room);
            let errors = explain(&text);
            assert_eq!(errors.len(), 1, "{errors:?}");
            let (message, at, notes) = errors.into_iter().next().unwrap();
            (message, at.to_string(), notes.join("; "))
        };
        let enter = |body: &str| one(lamp, &format!("on enter {{ {body} }}"));
        let error =
            |message: &str, at: &str, notes: &str| (message.into(), at.into(), notes.into());
        assert_eq!(
            one(
                "object lamp { var $lit = false; } object lamp { let $lit = 1; }",
                ""
            ),
            error(
                "`$lit` is declared more than once",
                "$lit",
                "first declared here"
            )
        );
        assert_eq!(
            enter("lamp.$most = 1;"),
            error(
                "cannot assign to `lamp.$most`",
                "lamp.$most",
                "it is declared with `let`, so it is immutable; \
                 declare it with `var` to be able to assign to it"
            )
        );
        assert_eq!(
            enter("lamp.$lit += 1;"),
            error(
                "`+=` takes integers, but `lamp.$lit` is a boolean",
                "+=",
                "declared here"
            )
        );
        assert_eq!(
            enter("lamp.$lit = 1;"),
            error(
                "expected a boolean, found an integer",
                "1",
                "`lamp.$lit` is a boolean"
            )
        );
        assert_eq!(
            enter("if lamp.$out {}"),
            error(
                "`lamp` has no variable `$out`",
                "$out",
                "`lamp` is declared here"
            )
        );
        assert_eq!(
            one(
                "object lamp {} var $out = 1;",
                "on enter { lamp.$out = 1; }"
            ),
            error(
                "`lamp` has no variable `$out`",
                "$out",
                "`lamp` is declared here; `$out` is a global variable, used by itself"
            )
        );
        assert_eq!(
            enter("ego.$lit = true;"),
            error(
                "`ego` has no variable `$lit`",
                "$lit",
                "`ego` is declared here"
            )
        );
        assert_eq!(
            enter("r.$lit = true;"),
            error(
                "only an object's variable can be used through its name",
                "r",
                "declared here"
            )
        );
        assert_eq!(
            enter("lantern.$lit = true;"),
            error("cannot find object `lantern`", "lantern", "")
        );
        let print = "outside the object, write `lamp.$lit`; to print it, copy it to a `let` first";
        for body in ["$lit = true;", "print(\"$lit\");", "print(\"lamp.$lit\");"] {
            assert_eq!(
                enter(body),
                error(
                    "cannot find variable `$lit`",
                    "$lit",
                    &format!("a variable `$lit` is declared in object `lamp`; {print}")
                )
            );
        }
        // Initializers are worked out in source order.
        assert_eq!(
            one("object lamp { let $a = lamp.$a; }", ""),
            error(
                "cannot use `lamp.$a` here",
                "lamp.$a",
                "a variable cannot be used in its own initializer"
            )
        );
        assert_eq!(
            one("object lamp { let $a = $a; }", ""),
            error(
                "cannot find variable `$a`",
                "$a",
                "a variable cannot be used in its own initializer"
            )
        );
        assert_eq!(
            one("let $a = lamp.$b; object lamp { let $b = 1; }", ""),
            error(
                "cannot use `lamp.$b` here",
                "lamp.$b",
                "`$b` is declared later, here; the first values of global variables and of \
                 objects' are worked out in the order they are declared"
            )
        );
        // A use of the rejected binding is not explained as if it were there.
        let text = "object ego { location = r; var $tired = false; } room r { on enter { ego.$tired = true; } }";
        let errors = explain(text);
        assert_eq!(errors[1].0, "`ego` has no variable `$tired`");
        assert_eq!(
            errors[..1],
            [(
                "`ego` cannot have variables of its own".to_string(),
                "$tired",
                vec![
                    "declare it outside `ego`, as a global variable, which every handler can use"
                        .to_string()
                ]
            )]
        );
    }

    /// A trait for the tests below, and verbs.
    const LAMP: &str = "verb light { grammar = \"light <object>\"; default {} } \
                        verb use { grammar = \"use <object> with <object>\"; default {} } \
                        trait Lamp { var $lit = false; on light { $lit = true; } } ";

    /// The errors for `items`, after `LAMP`: each message, and the text it is
    /// at.
    fn trait_errors(items: &str) -> Vec<(String, String)> {
        let text = game_with(&format!("{LAMP}{items}"), "");
        explain(&text)
            .into_iter()
            .map(|(message, at, _)| (message, at.to_string()))
            .collect()
    }

    /// Checks that `items`, after `LAMP`, have exactly these errors.
    fn trait_error(items: &str, expected: &[(&str, &str)]) {
        let expected: Vec<_> = expected
            .iter()
            .map(|(message, at)| (message.to_string(), at.to_string()))
            .collect();
        assert_eq!(trait_errors(items), expected, "{items}");
    }

    #[test]
    fn traits_listed() {
        trait_error(
            "object a : Lmap { $lit = true; } object b : r {}",
            &[
                ("cannot find trait `Lmap`", "Lmap"),
                ("`r` is a room, not a trait", "r"),
            ],
        );
        trait_error(
            "object a : Lamp { words = \"a1\"; } object a : Lamp {}",
            &[("object `a` lists trait `Lamp` more than once", "Lamp")],
        );
        // Each circle is reported once.
        trait_error(
            "trait A : B {} trait B : C {} trait C : A, D {} trait D : D {}",
            &[
                ("trait `C` cannot have itself", "A"),
                ("trait `D` cannot have itself", "D"),
            ],
        );
        let ego = "trait T {} object ego : T { location = r; $lit = true; } room r {}";
        let errors: Vec<_> = explain(ego).into_iter().map(|error| error.0).collect();
        assert_eq!(
            errors,
            [
                "`ego` cannot have traits yet",
                "`ego` cannot have variables of its own"
            ]
        );
        trait_error(
            "trait r {}",
            &[
                ("`r` is declared more than once", "r"),
                ("`location` must name a room", "r"),
            ],
        );
    }

    #[test]
    fn self_is_reserved() {
        for (declaration, kind) in [
            ("object self {}", "an object"),
            ("trait self {}", "a trait"),
            ("room self {}", "a room"),
            ("area self {}", "an area"),
        ] {
            trait_error(
                declaration,
                &[(&format!("{kind} cannot be called `self`"), "self")],
            );
        }
        // Verbs and bindings have names of their own.
        check_text(&game_with(
            "var $self = 1; verb self { grammar = \"self\"; default {} }",
            "",
        ))
        .unwrap();
        let text = game_with("", "on enter { self.move_to(ego); }");
        assert_eq!(
            explain(&text),
            [(
                "cannot find object `self`".to_string(),
                "self",
                vec!["`self` can only be used in an object or a trait".to_string()]
            )]
        );
    }

    #[test]
    fn traits_that_disagree() {
        let both = "traits `Lamp` and `B` of object `a` both have `on light`";
        trait_error(
            "trait B { on light {} } object a : Lamp, B { words = \"a1\"; }",
            &[(both, "a")],
        );
        // An object's own handler settles it, and so does another trait's
        // that replaces one of them on purpose.
        for settled in [
            "trait B { on light {} } object a : Lamp, B { words = \"a1\"; on light {} }",
            "trait B : Lamp { on light {} } object a : Lamp, B { words = \"a1\"; }",
            "trait B : Lamp { on light {} } trait C : Lamp {} \
             object a : B, C { words = \"a1\"; }",
            "trait B { location = r; } trait C { location = r; } object a : B, C {}",
            "trait B { words = \"a1\", \"b1\"; } trait C { words = \"a1\", \"b1\"; } \
             object a : B, C {}",
        ] {
            assert!(
                check_text(&game_with(&format!("{LAMP}{settled}"), "")).is_ok(),
                "{settled}"
            );
        }
        // It is reported for the trait that has both, and not again for what
        // has that trait.
        trait_error(
            "trait B { on light {} } trait C : Lamp, B {} object a : C { words = \"a1\"; }",
            &[(
                "traits `Lamp` and `B` of trait `C` both have `on light`",
                "C",
            )],
        );
        trait_error(
            "trait B { location = r; } trait C { location = ego; } object a : B, C {}",
            &[(
                "traits `B` and `C` of object `a` give `location` different values",
                "a",
            )],
        );
        // `self` as a second object is the object.
        trait_error(
            "trait B { on use(self) {} } trait C { on use(a) {} } \
             object a : B, C { words = \"a1\"; }",
            &[(
                "traits `B` and `C` of object `a` both have `on use(a)`",
                "a",
            )],
        );
    }

    #[test]
    fn traits_that_disagree_about_self() {
        // `on use(self)` and `on use(a)` are only the same in the object, so
        // a trait that has both is no error, but the object is.
        let disagree = |one: &str, other: &str| {
            format!("traits `{one}` and `{other}` of object `a` both have `on use(a)`")
        };
        let given = "trait B { on use(self) {} } trait C { on use(a) {} } ";
        for (traits, one, other) in [
            ("trait D : B, C {}", "B", "C"),
            ("trait D : C, B {}", "C", "B"),
            ("trait D : E {} trait E : B, C {}", "B", "C"),
        ] {
            trait_error(
                &format!("{given}{traits} object a : D {{ words = \"a1\"; }}"),
                &[(&disagree(one, other), "a")],
            );
        }
        // Another object with the trait has two different handlers, and the
        // object can settle it.
        let settled = format!(
            "{LAMP}{given}trait D : B, C {{}} object b : D {{ words = \"b1\"; }} \
             object a : D {{ words = \"a1\"; on use(self) {{}} }}"
        );
        let game = check_text(&game_with(&settled, "")).unwrap();
        let handlers: Vec<_> = game.managed.iter().map(|o| o.on_verb.len()).collect();
        assert_eq!(handlers, [2, 1]);
        // What the trait does report is not repeated.
        trait_error(
            "trait B { on use(self) {} } trait C { on use(self) {} } trait D : B, C {} \
             object a : D { words = \"a1\"; }",
            &[(
                "traits `B` and `C` of trait `D` both have `on use(self)`",
                "D",
            )],
        );
    }

    #[test]
    fn self_has_types_in_a_trait() {
        let boolean = ("expected an integer, found a boolean", "self.is_nowhere()");
        let bad = "trait T { on light { let $n = self.is_nowhere() + 1; } } ";
        // Once, whether or not an object has the trait.
        trait_error(bad, &[boolean]);
        trait_error(
            &format!("{bad} object a : T {{ words = \"a1\"; }}"),
            &[boolean],
        );
        trait_error(
            "trait T { on use(self) { if ego.has(self) == 1 {} } var $n = self.is_nowhere() + 1; }",
            &[
                boolean,
                ("`==` cannot compare a boolean with an integer", "=="),
            ],
        );
    }

    /// Objects for properties to stand for, and a trait that has one.
    const KEYS: &str = "object brass { name = \"b\"; words = \"brass\"; } \
                        object iron { name = \"i\"; words = \"iron\"; } \
                        trait Lock { property key : object; on use(self.key) {} } ";

    #[test]
    fn properties_need_a_value() {
        let a = |body: &str| format!("{KEYS}object a : Lock {{ words = \"a1\"; {body} }}");
        trait_error(&a("key = brass;"), &[]);
        for (body, message, at) in [
            ("", "object `a` has no value for `key`", "a"),
            ("key = r;", "`key` must name an object", "r"),
            ("key = 1;", "`key` must name an object", "1"),
            ("key = tin;", "cannot find object `tin`", "tin"),
            ("key = ego;", "`key` cannot be `ego`", "ego"),
            ("key = self;", "the value of `key` cannot be `self`", "self"),
            (
                "key = self.key;",
                "the value of `key` cannot be `self.key`",
                "self.key",
            ),
            (
                "key = brass; key = iron;",
                "`key` is set more than once",
                "key",
            ),
            (
                "key = brass; property n : room;",
                "only a trait can declare a property",
                "n",
            ),
            (
                "key = brass; on light { print(self.lock); }",
                "object `a` has no property `lock`",
                "self.lock",
            ),
        ] {
            trait_error(&a(body), &[(message, at)]);
        }
        let of = |ty: &str, value: &str| {
            format!("trait T {{ property n : {ty}; }} object a : T {{ n = {value}; }}")
        };
        trait_error(&of("string", "1"), &[("`n` must be a string literal", "1")]);
        trait_error(
            &of("string", "\"a $b\""),
            &[("`n` cannot interpolate a binding", "$b")],
        );
        trait_error(
            &of("integer", "1 + 1"),
            &[("`n` must be an integer literal", "1 + 1")],
        );
        trait_error(&of("view", "r"), &[("`n` must name a view", "r")]);
        // One in a trait is reported once, there.
        trait_error(
            "trait T { property n : room = ego; on light { self.move_to(self.n); } } \
             object a : T { words = \"a1\"; } object b : T { words = \"b1\"; }",
            &[("`n` must name a room", "ego")],
        );
        trait_error(
            "trait T { property view : view; property n : room; property n : room; } \
             trait U { property m : integer; m = 1; }",
            &[
                ("`view` is a property objects already have", "view"),
                ("property `n` is declared more than once", "n"),
                ("trait `U` declares `m` itself", "m"),
            ],
        );
        // What a missing trait may have given is not an error too.
        trait_error(
            &format!("{KEYS}object a : Lock, Lost {{ words = \"a1\"; shape = 1; }}"),
            &[("cannot find trait `Lost`", "Lost")],
        );
    }

    #[test]
    fn traits_that_disagree_about_properties() {
        let two = "trait M : Lock { key = brass; } trait N : Lock { key = iron; } ";
        let has = |name: &str, traits: &str, body: &str| {
            format!("object {name} : {traits} {{ words = \"{name}1\"; {body} }} ")
        };
        let message = "traits `M` and `N` of object `a` give `key` different values";
        trait_error(
            &format!("{KEYS}{two}{}", has("a", "M, N", "")),
            &[(message, "a")],
        );
        trait_error(
            &format!("{KEYS}{two}{}", has("a", "M, N", "key = iron;")),
            &[],
        );
        trait_error(&format!("{KEYS}{two}{}", has("a", "M, Lock", "")), &[]);
        // Reported once, for the trait that has both.
        trait_error(
            &format!("{KEYS}{two}trait P : M, N {{}} {}", has("a", "P", "")),
            &[(
                "traits `M` and `N` of trait `P` give `key` different values",
                "P",
            )],
        );
        // Two of one type are one property, and of two types none.
        let other = |ty: &str| format!("{KEYS}trait O {{ property key : {ty}; }} ");
        let a = has("a", "Lock, O", "key = brass;");
        trait_error(&format!("{}{a}", other("object")), &[]);
        let two_types = "gets property `key` with two different types";
        trait_error(
            &format!("{}{a}", other("room")),
            &[(&format!("object `a` {two_types}"), "a")],
        );
        trait_error(
            &format!(
                "{}trait P : Lock, O {{}} {}",
                other("room"),
                has("a", "P", "key = brass;")
            ),
            &[(&format!("trait `P` {two_types}"), "P")],
        );
    }

    #[test]
    fn traits_that_disagree_once_a_property_is_known() {
        // What `self.NAME` is differs from object to object, so a trait whose
        // traits may disagree is no error, and an object where they do is.
        let has = |name: &str, body: &str| {
            format!("object {name} : C {{ words = \"{name}1\"; {body} }} ")
        };
        let handlers = format!("{KEYS}trait B {{ on use(brass) {{}} }} trait C : Lock, B {{}} ");
        trait_error(
            &format!(
                "{handlers}{}{}",
                has("a", "key = brass;"),
                has("b", "key = iron;")
            ),
            &[(
                "traits `Lock` and `B` of object `a` both have `on use(brass)`",
                "a",
            )],
        );
        trait_error(
            &format!("{handlers}{}", has("a", "key = brass; on use(brass) {}")),
            &[],
        );
        let properties = "room s {} trait A { property at : room; location = self.at; } \
                          trait B { location = r; } trait C : A, B {} ";
        trait_error(
            &format!("{properties}{}{}", has("a", "at = r;"), has("b", "at = s;")),
            &[(
                "traits `A` and `B` of object `b` give `location` different values",
                "b",
            )],
        );
    }

    /// A trait with a method, for the tests below.
    const GLOW: &str = "trait Glow { var $on = false; method light() { $on = true; } } \
                        object b : Glow {} ";

    #[test]
    fn methods_that_cannot_be_called() {
        let cases: &[(&str, &[(&str, &str)])] = &[
            // Whether a trait's is there does not depend on the object.
            (
                "trait T : Glow { method m() { self.light(); Glow::light(); b.light(); } } \
                 object a : T {}",
                &[],
            ),
            (
                "trait T { method m() { self.light(); } } object a : T {} object c : T {}",
                &[("trait `T` has no method `light`", "light")],
            ),
            (
                "object a { method m() { self.light(); self.nope(); lamp.light(); r.light(); } }",
                &[
                    ("object `a` has no method `light`", "light"),
                    ("cannot find method `nope`", "nope"),
                    ("cannot find object `lamp`", "lamp"),
                    ("a method can only be called on an object", "r"),
                ],
            ),
            (
                "trait T : Glow { method m() { Glow::nope(); T::light(); } } \
                 object a { method m() { Glow::light(); Zed::light(); r::light(); } }",
                &[
                    ("trait `Glow` has no method `nope`", "nope"),
                    ("trait `T` does not have trait `T`", "T"),
                    ("object `a` does not have trait `Glow`", "Glow"),
                    ("cannot find trait `Zed`", "Zed"),
                    ("`r` is a room, not a trait", "r"),
                ],
            ),
            // A trait's code can only name the traits it has itself.
            (
                "trait T { method m() { Glow::light(); } } object a : T, Glow {}",
                &[("trait `T` does not have trait `Glow`", "Glow")],
            ),
            (
                "object a { method m() { b.light(1); if b.light() {} let $x = b.light(); m(); } }",
                &[
                    ("`light` takes no arguments", "b.light(1)"),
                    (
                        "`light` returns nothing, so it cannot be used as a value",
                        "light",
                    ),
                    (
                        "`light` returns nothing, so it cannot be used as a value",
                        "light",
                    ),
                    ("cannot find function `m`", "m"),
                ],
            ),
            // What a trait that is not found has is not known.
            (
                "object a : Zed { method m() { self.nope(); } }",
                &[("cannot find trait `Zed`", "Zed")],
            ),
            // What a property stands for is checked for each object.
            (
                "trait T { property k : object; method m() { self.k.light(); } } \
                 object a : T { k = b; } object c : T { k = a; }",
                &[("object `a` has no method `light`", "light")],
            ),
            // Nothing more is said where it is called.
            (
                "trait T { method m() { self.light(); } method n() { self.m(); } } \
                 object a : T { words = \"a1\"; on light { self.n(); } }",
                &[("trait `T` has no method `light`", "light")],
            ),
            // No method takes arguments, whichever object it is.
            (
                "trait T { property k : object; method m() { self.k.light(); self.k.turn(4); } }",
                &[("`turn` takes no arguments", "self.k.turn(4)")],
            ),
            (
                "trait T { property k : object; method m() { self.k.light(4); } } \
                 object a : T { k = b; }",
                &[("`light` takes no arguments", "self.k.light(4)")],
            ),
            // Any object may be the one shown, until one has the method.
            (
                "trait T { method m() { self.show(1, 90); } method n() { self.remove(); } }",
                &[],
            ),
            // So is whether an object can be shown.
            (
                "trait T { method m() { self.show(1, 90); } } object a : T {} \
                 unmanaged object c : T { view = v; } view v { file = \"v.agv\"; }",
                &[("`show` can only be called on an unmanaged object", "self")],
            ),
        ];
        for (items, expected) in cases {
            trait_error(&format!("{GLOW}{items}"), expected);
        }
        let errors = |room: &str| {
            let text = game(&format!("{LAMP}{GLOW}"), room);
            let errors = explain(&text).into_iter().map(|e| (e.0, e.1.to_string()));
            errors.collect::<Vec<_>>()
        };
        assert_eq!(errors("on enter { b.light(); }"), []);
        assert_eq!(
            errors("on enter { Glow::light(); Glow.light(); }"),
            [
                (
                    "`Glow::light` cannot be called here".to_string(),
                    "Glow::light()".to_string()
                ),
                (
                    "a method can only be called on an object".to_string(),
                    "Glow".to_string()
                ),
            ]
        );
    }

    #[test]
    fn methods_that_cannot_be_declared() {
        let cases: &[(&str, &[(&str, &str)])] = &[
            ("object a { method light() {} method on() {} }", &[]),
            (
                "object a { method m() {} } object a { method m() {} }",
                &[("object `a` has more than one method `m`", "m")],
            ),
            // For an object, a trait's second one is the trait's error.
            (
                "trait T { method m() {} method m() {} } object a : T {}",
                &[("trait `T` has more than one method `m`", "m")],
            ),
            (
                "object a { method show() {} method words() {} } object ego { method m() {} }",
                &[
                    ("`show` is a built-in method", "show"),
                    ("`words` is a property objects already have", "words"),
                    ("`ego` cannot have methods yet", "m"),
                ],
            ),
            (
                "trait T { method m() {} } trait S { method m() {} } object a : T, S {} \
                 object c : T, S { method m() { T::m(); S::m(); } }",
                &[(
                    "traits `T` and `S` of object `a` both have a method `m`",
                    "a",
                )],
            ),
            // Once, for the trait that has both.
            (
                "trait T { method m() {} } trait S { method m() {} } trait U : S, T {} \
                 object a : U {}",
                &[(
                    "traits `S` and `T` of trait `U` both have a method `m`",
                    "U",
                )],
            ),
            // One replaces the other's.
            (
                "trait F { method m() {} } trait T : F { method m() {} } trait S : F {} \
                 object a : S, T {}",
                &[],
            ),
            (
                "trait T { property m : integer = 1; } trait S { method m() {} } \
                 trait U : T, S {} object a : U {} object c : T, S {} \
                 object d : T { method m() {} } trait V : S { property m : room = r; }",
                &[
                    ("trait `U` has both a method and a property called `m`", "U"),
                    ("trait `V` has both a method and a property called `m`", "m"),
                    (
                        "object `c` has both a method and a property called `m`",
                        "c",
                    ),
                    (
                        "object `d` has both a method and a property called `m`",
                        "m",
                    ),
                ],
            ),
        ];
        for (items, expected) in cases {
            trait_error(items, expected);
        }
    }

    #[test]
    fn methods_that_call_themselves() {
        // Each object's own, as the two call different methods.
        let text = game_with(
            "trait T { method m() { self.m(); } } \
             object a : T { method m() { T::m(); } } object b : T {} \
             object c : T { method m() {} }",
            "on enter { a.m(); b.m(); c.m(); }",
        );
        let errors = explain(&text);
        let found: Vec<_> = errors.iter().map(|e| (e.0.as_str(), e.1)).collect();
        assert_eq!(
            found,
            [
                ("method `m` of object `a` calls itself", "self.m()"),
                ("method `T::m` of object `b` calls itself", "self.m()"),
            ]
        );
        assert_eq!(
            errors[0].2[..2],
            [
                "it calls `T::m` of object `a` here",
                "this is for object `a`, which has trait `T`"
            ]
        );
        for (items, expected) in [
            (
                "object a { method m() { if true { b.m(); } } } object b { method m() { a.m(); } }",
                vec![("method `m` of object `a` calls itself", "a.m()")],
            ),
            // A handler is not a method.
            (
                "object a { words = \"a1\"; method m() {} on light { self.m(); self.m(); } }",
                vec![],
            ),
            // One that nothing can call is not followed.
            (
                "trait T { method m() { self.n(); } method n() { self.m(); } } \
                 object a : T { method m() {} }",
                vec![],
            ),
        ] {
            trait_error(items, &expected);
        }
        // Long circles, and many calls, are errors too.
        let chain = |count: usize, call: &str, last: &str| {
            let each = |n: usize| {
                let calls = call.replace('N', &(n + 1).to_string());
                format!("object o{n} {{ method m() {{ {calls} }} }} ")
            };
            let all: String = (0..count).map(each).collect();
            let items = format!("{all}object o{count} {{ method m() {{ {last} }} }}");
            let text = game_with(&items, "on enter { o0.m(); }");
            let errors = explain(&text).into_iter();
            errors.map(|e| (e.0, e.2.len())).collect::<Vec<_>>()
        };
        let error = |message: &str, notes| vec![(message.to_string(), notes)];
        assert_eq!(chain(60, "oN.m();", ""), []);
        assert_eq!(
            chain(80, "oN.m();", ""),
            error("blocks are nested too deeply once methods are called", 9)
        );
        assert_eq!(
            chain(40, "oN.m(); oN.m();", ""),
            error("too many method calls in one handler", 9)
        );
        assert_eq!(
            chain(2000, "oN.m();", "o0.m();"),
            error("method `m` of object `o0` calls itself", 10)
        );
    }

    #[test]
    fn blocks_in_methods_are_nested_where_they_are_called() {
        let errors = |outer: usize, open: &str, inner: usize| {
            let nest = |open: &str, body: &str, depth: usize| {
                format!("{}{body}{}", open.repeat(depth), "}".repeat(depth))
            };
            let items = format!(
                "view v {{ file = \"v.agv\"; }} object a {{ method m() {{ {} }} }}",
                nest(open, "", inner)
            );
            let text = format!(
                "{items} object ego {{ location = r; view = v; x = 1; y = 90; }} \
                 room r {{ on enter {{ {} }} }}",
                nest("{", "a.m();", outer)
            );
            let errors = explain(&text).into_iter();
            errors.map(|e| (e.0, e.1.to_string())).collect::<Vec<_>>()
        };
        let too_deep = |at: &str| {
            let message = "blocks are nested too deeply once methods are called";
            vec![(message.to_string(), at.to_string())]
        };
        // The bodies of the handler and of the method are two more.
        for (open, at) in [
            ("{", "{"),
            ("if true {", "true"),
            ("if false {} else if true {} else {", "false"),
        ] {
            assert_eq!(errors(32, open, 30), [], "{open}");
            assert_eq!(errors(33, open, 30), too_deep(at), "{open}");
            assert_eq!(errors(50, open, 30), too_deep(at), "{open}");
            assert_eq!(errors(0, open, 62), [], "{open}");
        }
        let with = "with ego.suspend_control {";
        assert_eq!(errors(61, with, 1), []);
        assert_eq!(errors(62, with, 1), too_deep("with ego.suspend_control"));
        // The call itself.
        assert_eq!(errors(62, "", 0), []);
        assert_eq!(errors(63, "", 0), too_deep("a.m()"));
    }

    #[test]
    fn methods_do_what_their_callers_can() {
        let items = "object a { method m() { print(\"a\"); } method n() { self.m(); } \
                     method go() { ego.move_to(r); } \
                     method hold() { with ego.suspend_control {} } } view v { file = \"v.agv\"; } ";
        let errors = |room: &str| {
            let text = format!(
                "{items} object ego {{ location = r; view = v; x = 1; y = 90; }} room r {{ {room} }}"
            );
            let errors = explain(&text);
            let count = |notes: &[String]| {
                let called = notes.iter().filter(|n| *n == "the method is called here");
                called.count()
            };
            let errors = errors.into_iter().map(|e| (e.0, count(&e.2)));
            errors.collect::<Vec<_>>()
        };
        for (room, expected) in [
            ("on key(F6) { a.m(); a.n(); a.go(); a.hold(); }", None),
            (
                "on draw { a.m(); }",
                Some(("`print` cannot be used in `on draw`", 1)),
            ),
            (
                "on draw { a.n(); }",
                Some(("`print` cannot be used in `on draw`", 2)),
            ),
            (
                "on enter { a.go(); }",
                Some(("`ego.move_to` cannot be used in `on enter`", 1)),
            ),
            (
                "on key(F6) { with ego.suspend_control { a.hold(); } }",
                Some((
                    "`with ego.suspend_control` cannot be used inside another",
                    1,
                )),
            ),
        ] {
            let expected = expected.map(|(message, calls)| (message.to_string(), calls));
            assert_eq!(errors(room), Vec::from_iter(expected), "{room}");
        }
    }

    #[test]
    fn methods_are_checked_once() {
        // Called or not, by one object or several.
        let bad = "nope(); $x = 1; default(); $g = true;";
        let expected = [
            ("cannot find function `nope`", "nope"),
            ("cannot find variable `$x`", "$x"),
            ("`default` cannot be used in a method", "default"),
            ("expected an integer, found a boolean", "true"),
        ];
        for items in [
            format!("var $g = 1; object a {{ method m() {{ {bad} }} }}"),
            format!("var $g = 1; trait T {{ method m() {{ {bad} }} }}"),
            format!(
                "var $g = 1; trait T {{ method m() {{ {bad} }} on light {{ self.m(); }} }} \
                 object a : T {{ words = \"a1\"; }} \
                 object b : T {{ words = \"b1\"; method n() {{ self.m(); a.m(); }} }}"
            ),
        ] {
            trait_error(&items, &expected);
        }
        // Not the variables of what calls it.
        let text = game_with(
            "object a { var $own = 1; method m() { $own = $x + $y; } }",
            "var $x = 1; on enter { let $y = 2; a.m(); a.m(); }",
        );
        let errors: Vec<_> = explain(&text).into_iter().map(|e| e.0).collect();
        assert_eq!(
            errors,
            ["cannot find variable `$x`", "cannot find variable `$y`"]
        );
    }

    #[test]
    fn traits_that_disagree_whatever_a_property_is() {
        // `B` and `C` disagree for every object, wherever `A`, which may agree
        // with either, is listed.
        let traits = "room s {} trait A { property at : room; location = self.at; } \
                      trait B { location = r; } trait C { location = s; } ";
        for (list, one, other) in [
            ("A, B, C", "B", "C"),
            ("B, A, C", "B", "C"),
            ("B, C, A", "B", "C"),
            ("A, C, B", "C", "B"),
            ("C, A, B", "C", "B"),
            ("C, B, A", "C", "B"),
        ] {
            let message = format!(
                "traits `{one}` and `{other}` of trait `D` give `location` different values"
            );
            let trait_d = format!("{traits}trait D : {list} {{}} ");
            trait_error(&trait_d, &[(&message, "D")]);
            // Once, for whatever has `D`.
            trait_error(
                &format!("{trait_d}trait E : D {{}} object a : E {{ at = r; }}"),
                &[(&message, "D")],
            );
        }
    }

    #[test]
    fn words_that_are_properties() {
        let trait_n = |words: &str| {
            format!(
                "trait N {{ property noun : string; property no_un : string; words = {words}; }} "
            )
        };
        // Nothing is said about what they may be.
        for words in [
            "self.noun, \"selfnoun\"",
            "self.noun, \"noun\"",
            "self.noun, self.no_un",
        ] {
            trait_error(&trait_n(words), &[]);
            let object = "object a : N { noun = \"chest\"; no_un = \"box\"; }";
            trait_error(&format!("{}{object}", trait_n(words)), &[]);
        }
        // What they are is checked for each object.
        let two = "object a : N { noun = \"chest\"; no_un = \"box\"; } \
                   object b : N { noun = \"lid\"; no_un = \"LID\"; }";
        let text = game_with(&format!("{}{two}", trait_n("self.noun, self.no_un")), "");
        let errors = explain(&text);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].0, "word `lid` is repeated");
        assert_eq!(errors[0].1, "self.no_un");
        assert!(
            errors[0]
                .2
                .contains(&"this is for object `b`, which has trait `N`".to_string())
        );
        trait_error(
            &trait_n("self.noun, self.noun"),
            &[("word `self.noun` is repeated", "self.noun")],
        );
    }

    #[test]
    fn properties_have_types_in_a_trait() {
        let bad = "trait T { property o : object; property s : string; property n : integer; \
                   property p : room; on light { self.move_to(self.o); print(self.n); \
                   if self.s == 1 {} let $a = self.p; self.p.remove(); self.s.remove(); \
                   if self.n {} self.q.remove(); } on use(self.p) {} } ";
        let expected = [
            // Found as the trait is put together.
            ("`self.s` is a string, not an object", "self.s"),
            ("trait `T` has no property `q`", "self.q"),
            ("`move_to` takes a room or `ego`", "self.o"),
            ("`print` requires a string literal", "self.n"),
            (
                "expected an integer or a boolean, found a string literal",
                "self.s",
            ),
            ("`self.p` is not a value", "self.p"),
            ("a method can only be called on an object", "self.p"),
            ("expected a boolean, found an integer", "self.n"),
            ("`on use` takes an object, and `self.p` is a room", "self.p"),
        ];
        trait_error(bad, &expected);
        // Once, if an object has it too.
        trait_error(
            &format!(
                "{KEYS}{bad}object a : T {{ words = \"a1\"; o = iron; s = \"\"; n = 1; p = r; }}"
            ),
            &expected,
        );
        // All of these are what some object could do.
        trait_error(
            "trait T { property o : object; property s : string; property n : integer; \
             property p : room; property w : view; view = self.w; x = self.n; y = self.n; \
             location = self.p; name = self.s; words = self.s, \"t\"; var $n = self.n * 2; \
             on light { self.move_to(self.p, self.n, $n); self.o.show(self.n, 1); \
             self.o.move_to(ego); if ego.has(self.o) && self.o.is_in(self.p) { print(self.s); } } \
             on use(self.o) {} }",
            &[],
        );
        // What the object is matters where it is used.
        let text = game_with(
            &format!(
                "{LAMP}{KEYS}view v {{ file = \"v.agv\"; }} unmanaged object gull {{ view = v; }} \
                 object a : Lock {{ words = \"a1\"; key = gull; }}"
            ),
            "",
        );
        let errors = explain(&text);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(
            errors[0].0,
            "`on use` cannot be for `gull`, which is unmanaged"
        );
        assert_eq!(errors[0].1, "self.key");
        assert!(
            errors[0]
                .2
                .contains(&"this is for object `a`, which has trait `Lock`".to_string())
        );
    }

    #[test]
    fn traits_bindings() {
        trait_error(
            "trait B { let $lit = 1; } object a : Lamp, B { words = \"a1\"; }",
            &[("object `a` gets two different variables called `$lit`", "a")],
        );
        trait_error(
            "object a : Lamp { words = \"a1\"; var $lit = 1; }",
            &[("object `a` already has a `$lit`, from trait `Lamp`", "$lit")],
        );
        trait_error(
            "trait T { let $k = 1; var $n = 1; } \
             object a : T { var $m = 1; $k = 2; $m = 3; $q = 4; $n = true; $n = 5; }",
            &[
                ("cannot give `$k` another value", "$k"),
                ("object `a` declares `$m` itself, with a first value", "$m"),
                ("no trait gives `$q` to object `a`", "$q"),
                ("`$n` is given more than one first value", "$n"),
                ("expected an integer, found a boolean", "true"),
            ],
        );
        // A trait does not see what is only in an object that has it.
        trait_error(
            "trait T { on light { $own = 1; self.$own = 1; } } \
             object a : T { words = \"a1\"; var $own = 0; }",
            &[
                ("cannot find variable `$own`", "$own"),
                ("`self` has no variable `$own`", "$own"),
            ],
        );
        trait_error(
            "trait T { var $n = 1; } object a : T { let $k = $n; $n = $k; }",
            &[("cannot use `$n` here", "$n")],
        );
        let text = game_with(LAMP, "on enter { Lamp.$lit = true; $lit = true; }");
        let errors: Vec<_> = explain(&text).into_iter().map(|error| error.0).collect();
        assert_eq!(
            errors,
            [
                "only an object's variable can be used through its name",
                "cannot find variable `$lit`"
            ]
        );
    }

    #[test]
    fn a_traits_bindings_are_seen_everywhere() {
        use crate::game::Var;
        // The object, and its use of the bindings, come before the trait,
        // which is listed in a later fragment, and `$lit` is not the global.
        let text = game_with(
            "verb light { grammar = \"light <object>\"; default {} } var $lit = 5; \
             object a { words = \"a1\"; let $more = $most + 1; on light { $lit = $n == $more; } } \
             object a : Lamp { $n = $more; } let $two = 2; \
             trait Lamp { let $most = $two; var $n = 0; var $lit = false; }",
            "",
        );
        let game = check_text(&text).unwrap();
        let names: Vec<_> = game
            .globals
            .iter()
            .map(|b| {
                (
                    b.name.as_str(),
                    b.owner.as_ref().map(|o| o.name.as_str()),
                    b.used,
                )
            })
            .collect();
        // Each comes after what it needs, and the trait's own are not used.
        assert_eq!(
            names,
            [
                ("$lit", None, true),
                ("$two", None, true),
                ("$most", Some("a"), true),
                ("$more", Some("a"), true),
                ("$n", Some("a"), true),
                ("$lit", Some("a"), true),
                ("$most", Some("Lamp"), false),
                ("$n", Some("Lamp"), false),
                ("$lit", Some("Lamp"), false),
            ]
        );
        let handler = &game.managed[0].on_verb[0];
        let Stmt::Assign { var, .. } = &handler.body[0] else {
            panic!("expected an assignment");
        };
        assert_eq!(*var, Var::Global(5));
    }

    #[test]
    fn what_a_traits_handlers_see() {
        use crate::game::Var;
        // `$n` is the global one in the trait, though the object has its
        // own, and `$t` comes from the trait's trait, declared after it.
        let text = game_with(
            "verb light { grammar = \"light <object>\"; default {} } var $n = 0; var $t = 0; \
             trait U : T { on light { $n = 1; $t = 1; } } trait T { var $t = 0; } \
             object a : U { words = \"a1\"; var $n = 0; on take { $n = 1; } name = \"a\"; }",
            "",
        );
        let game = check_text(&text).unwrap();
        let assigned = |body: &[Stmt]| -> Vec<(String, Option<String>)> {
            body.iter()
                .map(|stmt| match stmt {
                    Stmt::Assign {
                        var: Var::Global(index),
                        ..
                    } => {
                        let binding = &game.globals[*index];
                        let owner = binding.owner.as_ref().map(|owner| owner.name.clone());
                        (binding.name.clone(), owner)
                    }
                    _ => panic!("expected an assignment"),
                })
                .collect()
        };
        let a = Some("a".to_string());
        let object = &game.managed[0];
        assert_eq!(
            assigned(&object.on_verb[0].body),
            [("$n".to_string(), None), ("$t".to_string(), a.clone())]
        );
        assert_eq!(
            assigned(object.on_take.as_ref().unwrap()),
            [("$n".to_string(), a)]
        );
    }

    #[test]
    fn traits_are_checked_by_themselves() {
        // Once each, even if several objects have the trait, or none do.
        let bad = "trait T { colour = 1; location = nowhere; var $n = 1; \
                   on light { $n = true; self.fly(); } on enter {} on use(self, r) {} }";
        let expected = [
            (
                "property `colour` is not supported on managed objects yet",
                "colour",
            ),
            ("cannot find room `nowhere`", "nowhere"),
            ("expected an integer, found a boolean", "true"),
            ("cannot find method `fly`", "fly"),
            ("unknown event or verb `enter`", "enter"),
            ("`on use` takes one object", "(self, r)"),
        ];
        trait_error(bad, &expected);
        // Whether an object can do what its trait does is checked for each.
        let text = game_with(
            &format!(
                "{LAMP}trait T {{ on light {{ self.move_to(ego); }} }} \
                 object a : T {{ words = \"a1\"; name = \"a\"; }} object b : T {{ words = \"b1\"; }}"
            ),
            "",
        );
        let errors = explain(&text);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(
            errors[0].0,
            "object `b` cannot be carried, as it has no `name`"
        );
        assert_eq!(
            errors[0].2.last().unwrap(),
            "this is for object `b`, which has trait `T`"
        );
        trait_error(
            "trait P { location = r; } view v { file = \"v.agv\"; } \
             unmanaged object c : Lamp, P { view = v; }",
            &[
                ("unmanaged object `c` cannot have `location`", "c"),
                (
                    "unmanaged object `c` cannot have an `on light` handler",
                    "c",
                ),
            ],
        );
        trait_error(
            "trait W { words = \"w1\"; } object a : W {} object b : W {}",
            &[("word `w1` already names object `a`", "b")],
        );
    }

    /// As [`game`], for tests with a `game` of their own.
    fn game_with(items: &str, room: &str) -> String {
        game(items, room)
    }

    /// A game with `items` at the top level and `room` inside its room.
    fn game(items: &str, room: &str) -> String {
        format!("{items} object ego {{ location = r; }} room r {{ {room} }}")
    }

    #[test]
    fn variables_must_be_declared_and_visible() {
        let cases = [
            (
                game("", "on enter { $a = 1; }"),
                "cannot find variable `$a`",
                "$a",
                vec![],
            ),
            (
                game("", "on enter { $a = 1; } var $a = 0;"),
                "cannot find variable `$a`",
                "$a",
                vec![
                    "`$a` is declared later, here",
                    "a variable can only be used after its declaration",
                ],
            ),
            (
                "object ego { location = r; } room r { on enter { $a = 1; } } var $a = 0;"
                    .to_string(),
                "cannot find variable `$a`",
                "$a",
                vec![
                    "`$a` is declared later, here",
                    "a variable can only be used after its declaration",
                ],
            ),
            (
                game("var $a = $a + 1;", ""),
                "cannot find variable `$a`",
                "$a",
                vec!["a variable cannot be used in its own initializer"],
            ),
            (
                format!(
                    "{} room s {{ var $a = 1; }}",
                    game("", "on enter { $a = 1; }")
                ),
                "cannot find variable `$a`",
                "$a",
                vec![
                    "a variable `$a` is declared in room `s`",
                    "a room variable can only be used in its own room",
                ],
            ),
            (
                game("var $a = $b + 1; var $b = 2;", ""),
                "cannot find variable `$b`",
                "$b",
                vec![
                    "`$b` is declared later, here",
                    "a variable can only be used after its declaration",
                ],
            ),
            (
                game("", "var $a = $b + 1; var $b = 2;"),
                "cannot find variable `$b`",
                "$b",
                vec![
                    "`$b` is declared later, here",
                    "a variable can only be used after its declaration",
                ],
            ),
            (
                game("", "let $a = $b; on enter {}") + " let $b = 2;",
                "cannot find variable `$b`",
                "$b",
                vec![
                    "`$b` is declared later, here",
                    "a variable can only be used after its declaration",
                ],
            ),
            (
                game("", "var $a = $a;"),
                "cannot find variable `$a`",
                "$a",
                vec!["a variable cannot be used in its own initializer"],
            ),
        ];
        for (text, message, at, notes) in &cases {
            assert_eq!(
                explain(text),
                [(
                    message.to_string(),
                    *at,
                    notes.iter().map(|n| n.to_string()).collect()
                )],
                "{text}"
            );
        }
        // Room bindings are visible to later room bindings and handlers.
        check_text(&game(
            "var $a = 1;",
            "var $b = $a; let $c = 2; on enter { $b = $c; $a = $b; }",
        ))
        .unwrap();
    }

    #[test]
    fn interpolations_are_resolved_like_expressions() {
        let cases = [
            (game("", r#"on enter { print("a $a b"); }"#), "$a", vec![]),
            (
                game("", r#"on enter { print("${a}th"); } var $a = 1;"#),
                "${a}",
                vec![
                    "`$a` is declared later, here",
                    "a variable can only be used after its declaration",
                ],
            ),
            (
                format!(
                    "{} room s {{ var $a = 1; }}",
                    game("", r#"on enter { print("$a"); }"#)
                ),
                "$a",
                vec![
                    "a variable `$a` is declared in room `s`",
                    "a room variable can only be used in its own room",
                ],
            ),
            (
                format!(
                    "{} area x {{ var $a = 1; room s {{}} }}",
                    game("", r#"on enter { print("$a"); }"#)
                ),
                "$a",
                vec![
                    "a variable `$a` is declared in area `x`",
                    "an area variable can only be used in its area, and in the rooms and areas \
                     declared in it",
                ],
            ),
            (
                game("", r#"on enter { { let $a = 1; } print("$a"); }"#),
                "$a",
                vec![
                    "`$a` is declared in a block here",
                    "a variable declared in a block can only be used inside it",
                ],
            ),
        ];
        for (text, at, notes) in &cases {
            assert_eq!(
                explain(text),
                [(
                    format!(
                        "cannot find variable `{}`",
                        at.trim_matches(['{', '}']).replace("${", "$")
                    ),
                    *at,
                    notes.iter().map(|n| n.to_string()).collect()
                )],
                "{text}"
            );
        }
        // Each unknown name is reported, and the statement is dropped.
        assert_eq!(
            messages(&game("", r#"on enter { print("$a $b"); }"#)),
            ["cannot find variable `$a`", "cannot find variable `$b`"]
        );
        // Integers and booleans can be interpolated, a shadowing binding is
        // the one shown, and `\$` and `\\` are text.
        let game = check_text(&game(
            "var $n = 1; let $t = true;",
            r#"on enter { var $n = false; print("$n ${t} \$n \\"); }"#,
        ))
        .unwrap();
        let [Stmt::Declare { .. }, Stmt::Print { text }] = &game.rooms[0].on_enter[..] else {
            panic!("expected a declaration and a print");
        };
        let segments: Vec<_> = text
            .segments
            .iter()
            .map(|segment| match segment {
                Segment::Written(written) => format!("{:?}", written.text),
                Segment::Value { value, ty } => format!("{value:?} {ty:?}"),
            })
            .collect();
        assert_eq!(segments.len(), 4, "{segments:?}");
        assert!(segments[0].contains("Local(0)") && segments[0].ends_with("Bool"));
        assert_eq!(segments[1], "\" \"");
        assert!(segments[2].contains("Global(1)") && segments[2].ends_with("Bool"));
        assert_eq!(segments[3], "\" $n \\\\\"");
    }

    #[test]
    fn interpolations_in_on_draw_are_not_resolved() {
        // `print` cannot be used in `on draw`, so its text is not checked.
        assert_eq!(
            messages(&game("", r#"on draw { print("$nope"); }"#)),
            ["`print` cannot be used in `on draw`"]
        );
    }

    #[test]
    fn resource_paths_cannot_interpolate_or_contain_backslashes() {
        assert_eq!(
            explain(&game(
                r#"picture p { file = "art/$name.agp"; }"#,
                "picture = p;"
            )),
            [(
                "a resource path cannot interpolate a binding".to_string(),
                "$name",
                vec![
                    "the path is fixed when the game is compiled".to_string(),
                    "write `\\$` for a dollar sign".to_string()
                ]
            )]
        );
        assert_eq!(
            explain(&game(
                r#"picture p { file = "art\\p.agp"; }"#,
                "picture = p;"
            )),
            [(
                "a resource path cannot contain a backslash".to_string(),
                r"\\",
                vec!["paths use `/` as the separator on every platform".to_string()]
            )]
        );
        // An escaped dollar sign is part of the path.
        let (_, diagnostics) = check_files(
            "object ego { location = r; } room r { picture = p; } picture p { file = \"p\\$.agp\"; }",
            &[("p$.agp", b"picture data")],
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    #[test]
    fn many_bindings() {
        // Each binding uses the one before it, and each room declares the
        // same names, so slow lookups would show.
        const COUNT: usize = 5_000;
        let mut text = String::from("var $g0 = 0;\n");
        for i in 1..COUNT {
            text += &format!("var $g{i} = $g{} + 1;\n", i - 1);
        }
        text += "object ego { location = r0; }\n";
        for room in 0..4 {
            text += &format!("room r{room} {{ var $r0 = $g{};\n", COUNT - 1);
            for i in 1..COUNT {
                text += &format!("var $r{i} = $r{} + $g{i};\n", i - 1);
            }
            text += &format!("on enter {{ $r0 = $r{}; }} }}\n", COUNT - 1);
        }
        let game = check_text(&text).unwrap();
        assert_eq!(game.globals.len(), COUNT);
        assert_eq!(game.rooms[3].bindings.len(), COUNT);

        // Repeated errors are each explained without slowing down.
        let mut text = game_text_with_room_vars(COUNT);
        text += "room s { on enter {";
        for _ in 0..COUNT {
            text += " $x = 1;";
        }
        text += " } }";
        let errors = check_text(&text).unwrap_err();
        assert_eq!(errors.len(), COUNT);
        assert_eq!(
            errors[0].notes[0].message,
            "a variable `$x` is declared in room `r0`"
        );
    }

    #[test]
    fn parser_limits() {
        // The parser allows 256 binary operators in an expression, and 64
        // levels of blocks, parentheses and `!`, including the handler's
        // block.
        let handler = |body: &str| {
            game(
                "var $n = 1; var $b = true;",
                &format!("on enter {{ {body} }}"),
            )
        };
        let sum = format!("$n = 1{};", " + $n".repeat(256));
        // 1 + 2 × 127 = 255 operators.
        let comparisons = format!("$b = $n < 1{};", " && $n < 1".repeat(127));
        // 127 + 2 + 127 = 256 operators.
        let mixed = format!(
            "$b = 1{} == 1 || $b{};",
            " * $n".repeat(127),
            " && !$b".repeat(127)
        );
        let nots = format!("if {}$b {{}}", "!".repeat(63));
        let parens = format!("$n = {}1{};", "(".repeat(63), " + 1)".repeat(63));
        let ifs = format!("{}quit();{}", "if !$b {".repeat(63), "}".repeat(63));
        let blocks = format!(
            "{}quit();{}",
            "{ var $n = $n + 1; ".repeat(63),
            "}".repeat(63)
        );
        let chain = format!(
            "{}{{ quit(); }}",
            "if $n == 1 { $n = 2; } else ".repeat(10_000)
        );
        for body in [
            &sum,
            &comparisons,
            &mixed,
            &nots,
            &parens,
            &ifs,
            &blocks,
            &chain,
        ] {
            check_text(&handler(body)).unwrap();
        }

        // Errors deep inside or far along are reported once each.
        let errors = |body: &str| messages(&handler(body));
        assert_eq!(
            errors(&format!(
                "$n = 1{} + $b{};",
                " + $n".repeat(127),
                " + $n".repeat(127)
            )),
            ["expected an integer, found a boolean"]
        );
        assert_eq!(
            errors(&format!("if {}$n {{}}", "!".repeat(63))),
            ["expected a boolean, found an integer"]
        );
        assert_eq!(
            errors(&format!(
                "$n = {}true{};",
                "(".repeat(63),
                " + 1)".repeat(63)
            )),
            ["expected an integer, found a boolean"]
        );
        assert_eq!(
            errors(&format!(
                "{}$n = true;{}",
                "if !$b {".repeat(63),
                "}".repeat(63)
            )),
            ["expected an integer, found a boolean"]
        );
        let all = errors(&format!(
            "{}{{ $x = 1; }}",
            "if $n { $b = 1; } else ".repeat(10_000)
        ));
        assert_eq!(all.len(), 20_001);
        assert_eq!(all[20_000], "cannot find variable `$x`");
        assert_eq!(
            errors(&format!("{}$n = true;{}", "{ ".repeat(63), "}".repeat(63))),
            ["expected an integer, found a boolean"]
        );
    }

    #[test]
    fn standalone_blocks() {
        let checked = check_text(&game(
            "var $n = 1;",
            "on enter { { $n = 2; { } { print(\"a\"); } } if $n == 2 { { quit(); } } }",
        ))
        .unwrap();
        let [Stmt::Block { body }, Stmt::If { branches, .. }] = &checked.rooms[0].on_enter[..]
        else {
            panic!("unexpected statements: {:?}", checked.rooms[0].on_enter);
        };
        let [
            Stmt::Assign { .. },
            Stmt::Block { body: empty },
            Stmt::Block { body: print },
        ] = &body[..]
        else {
            panic!("unexpected block: {body:?}");
        };
        assert!(empty.is_empty());
        assert!(
            matches!(&print[..], [Stmt::Print { text }] if text.written().as_deref() == Some("a"))
        );
        assert!(matches!(
            &branches[0].body[..],
            [Stmt::Block { body }] if matches!(body[..], [Stmt::Quit { .. }])
        ));
        // Errors inside blocks are reported.
        assert_eq!(
            messages(&game("", "on enter { { $x = 1; } { print(1); } }")),
            [
                "cannot find variable `$x`",
                "`print` requires a string literal"
            ]
        );
    }

    #[test]
    fn local_bindings() {
        use crate::game::{Expr, Local, Var};
        let checked = check_text(&game(
            "var $n = 1;",
            "var $r = 2; \
             on enter { var $a = $n + $r; { let $b = 3; $a = $b; } \
             if $a == 1 { var $c = true; $c = !$c; } }",
        ))
        .unwrap();
        let room = &checked.rooms[0];
        let local = |name: &str, mutable, ty| Local {
            name: name.to_string(),
            span: room.locals.iter().find(|l| l.name == name).unwrap().span,
            mutable,
            ty,
        };
        assert_eq!(
            room.locals,
            [
                local("$a", true, Type::Int),
                local("$b", false, Type::Int),
                local("$c", true, Type::Bool),
            ]
        );
        let [
            Stmt::Declare {
                local: 0,
                value: Expr::Binary { lhs, rhs, .. },
            },
            Stmt::Block { body },
            Stmt::If { branches, .. },
        ] = &room.on_enter[..]
        else {
            panic!("unexpected statements: {:?}", room.on_enter);
        };
        assert!(matches!(
            **lhs,
            Expr::Var {
                var: Var::Global(0),
                ..
            }
        ));
        assert!(matches!(
            **rhs,
            Expr::Var {
                var: Var::Room(0),
                ..
            }
        ));
        assert!(matches!(
            &body[..],
            [
                Stmt::Declare { local: 1, .. },
                Stmt::Assign {
                    var: Var::Local(0),
                    value: Expr::Var {
                        var: Var::Local(1),
                        ..
                    },
                    ..
                },
            ]
        ));
        assert!(matches!(
            &branches[0].body[..],
            [
                Stmt::Declare { local: 2, .. },
                Stmt::Assign {
                    var: Var::Local(2),
                    ..
                }
            ]
        ));
    }

    /// The binding each variable in the room's `on enter` refers to, in
    /// order, with an assignment's target after its value.
    /// The bindings `body` uses, in order: an assignment's target comes
    /// after its value.
    fn var_uses(body: &[Stmt]) -> Vec<crate::game::Var> {
        use crate::game::{Expr, Var};
        fn expr(e: &Expr, out: &mut Vec<Var>) {
            match e {
                Expr::Var { var, .. } => out.push(*var),
                Expr::Not { operand, .. } => expr(operand, out),
                Expr::Binary { lhs, rhs, .. } => {
                    expr(lhs, out);
                    expr(rhs, out);
                }
                Expr::HasLoop { number, .. } => expr(number, out),
                Expr::Int { .. }
                | Expr::Given { .. }
                | Expr::Bool { .. }
                | Expr::IsIn { .. }
                | Expr::Ego { .. }
                | Expr::Object { .. } => {}
            }
        }
        fn stmts(body: &[Stmt], out: &mut Vec<Var>) {
            for stmt in body {
                match stmt {
                    Stmt::Assign { var, value, .. } => {
                        expr(value, out);
                        out.push(*var);
                    }
                    Stmt::Declare { value, .. } => expr(value, out),
                    Stmt::Show { x, y, .. } => {
                        expr(x, out);
                        expr(y, out);
                    }
                    Stmt::Block { body }
                    | Stmt::Call { body, .. }
                    | Stmt::SuspendControl { body, .. } => stmts(body, out),
                    Stmt::If {
                        branches,
                        otherwise,
                    } => {
                        for branch in branches {
                            expr(&branch.condition, out);
                            stmts(&branch.body, out);
                        }
                        stmts(otherwise, out);
                    }
                    Stmt::Print { .. }
                    | Stmt::Quit { .. }
                    | Stmt::Picture { .. }
                    | Stmt::Default { .. }
                    | Stmt::Move { .. }
                    | Stmt::MoveEgo { .. }
                    | Stmt::Walk { .. }
                    | Stmt::Stop { .. }
                    | Stmt::WalkTo { .. }
                    | Stmt::StopObject { .. }
                    | Stmt::Play { .. }
                    | Stmt::ReleaseLoop { .. }
                    | Stmt::EndHandler { .. }
                    | Stmt::SetView { .. } => {}
                }
            }
        }
        let mut out = Vec::new();
        stmts(body, &mut out);
        out
    }

    fn uses(items: &str, room: &str) -> Vec<crate::game::Var> {
        var_uses(&check_text(&game(items, room)).unwrap().rooms[0].on_enter)
    }

    #[test]
    fn shadowing() {
        use crate::game::Expr;
        use crate::game::Var::{Global, Local, Room};
        // A room binding shadows a global after its declaration: a handler
        // written before it uses the global.
        assert_eq!(
            uses(
                "var $score = 10;",
                "on enter { $score += 1; } var $score = 20;"
            ),
            [Global(0)]
        );
        assert_eq!(
            uses(
                "var $score = 10;",
                "var $score = 20; on enter { $score += 1; }"
            ),
            [Room(0)]
        );
        // Its initializer, checked before it is declared, uses the global.
        let checked = check_text(&game("var $score = 10;", "var $score = $score + 1;")).unwrap();
        let Expr::Binary { lhs, .. } = &checked.rooms[0].bindings[0].value else {
            panic!("expected a sum");
        };
        assert!(matches!(**lhs, Expr::Var { var: Global(0), .. }));
        // A local shadows from its declaration to the end of its block, and
        // its initializer uses the outer binding. It may have another type
        // and mutability.
        assert_eq!(
            uses(
                "var $score = 10;",
                "var $n = 1; on enter { \
                     $score = 1; \
                     { var $score = $score + 1; $score = 2; \
                       { let $score = true; if $score {} } $score = 3; } \
                     $score = 4; \
                     if true { var $n = $n; $score = $n; } else { $n = 5; } \
                 }"
            ),
            [
                Global(0),
                Global(0),
                Local(0),
                Local(1),
                Local(0),
                Global(0),
                Room(0),
                Local(2),
                Global(0),
                Room(0),
            ]
        );
    }

    /// A game whose rooms and areas are `items`, starting in room `r`.
    fn world(items: &str) -> String {
        format!("{EGO}{items}")
    }

    #[test]
    fn areas() {
        // `ego` has no view, so the exits are warned about.
        let (checked, _) = check_files(
            &world(
                "room outside { east = r; } \
             area island { \
                 room r { west = outside; east = pool; } \
                 area caves { room pool { west = r; } area deep {} } \
                 room cove {} \
             } \
             area empty {}",
            ),
            &[],
        );
        let checked = checked.unwrap();
        let areas: Vec<(&str, Option<usize>)> = checked
            .areas
            .iter()
            .map(|area| (area.name.as_str(), area.parent))
            .collect();
        assert_eq!(
            areas,
            [
                ("island", None),
                ("caves", Some(0)),
                ("deep", Some(1)),
                ("empty", None)
            ]
        );
        let rooms: Vec<(&str, Option<usize>)> = checked
            .rooms
            .iter()
            .map(|room| (room.name.as_str(), room.area))
            .collect();
        assert_eq!(
            rooms,
            [
                ("outside", None),
                ("r", Some(0)),
                ("pool", Some(1)),
                ("cove", Some(0))
            ]
        );
        assert_eq!(checked.start_room, 1);
        // Exits name rooms in other areas by their bare names.
        assert_eq!(checked.rooms[1].exits[0].room, 0);
        assert_eq!(checked.rooms[1].exits[1].room, 2);
        assert_eq!(checked.chain(Some(2)), [0, 1, 2]);
        assert_eq!(checked.chain(None), [] as [usize; 0]);
    }

    #[test]
    fn area_scopes() {
        use crate::game::Var::{Area, Global, Local, Room};
        let room_uses = |items: &str, room: usize| {
            var_uses(&check_text(&world(items)).unwrap().rooms[room].on_enter)
        };
        // A room uses the bindings of its areas, the innermost first, and
        // its own bindings shadow theirs.
        let nested = "var $a = 0; var $b = 0; \
                      area island { \
                          var $a = 1; var $c = 2; \
                          room r { on enter { $a = 1; $b = 1; $c = 1; } } \
                          area caves { \
                              var $a = 3; \
                              room pool { var $c = 4; on enter { $a = 1; $b = 1; $c = 1; } } \
                          } \
                      }";
        assert_eq!(room_uses(nested, 0), [Area(0, 0), Global(1), Area(0, 1)]);
        assert_eq!(room_uses(nested, 1), [Area(1, 0), Global(1), Room(0)]);
        // A room or area declared before an area binding cannot see it, and
        // sees an outer binding of the same name instead.
        let order = "var $a = 0; \
                     area island { \
                         room r { on enter { $a = 1; } } \
                         area caves { room pool { on enter { $a = 1; } } } \
                         var $a = 1; \
                         room cove { on enter { $a = 1; } } \
                     }";
        assert_eq!(room_uses(order, 0), [Global(0)]);
        assert_eq!(room_uses(order, 1), [Global(0)]);
        assert_eq!(room_uses(order, 2), [Area(0, 0)]);
        // An initializer uses globals, enclosing areas' bindings and earlier
        // bindings of its own area, and a name it shadows is the outer one.
        let checked = check_text(&world(
            "var $g = 1; \
             area island { \
                 var $a = $g; \
                 area caves { var $b = $a + $g; var $a = $a + $b; room r {} } \
             }",
        ))
        .unwrap();
        let initializer_uses = |area: usize, binding: usize| {
            var_uses(&[Stmt::Declare {
                local: 0,
                value: checked.areas[area].bindings[binding].value.clone(),
            }])
        };
        assert_eq!(initializer_uses(0, 0), [Global(0)]);
        assert_eq!(initializer_uses(1, 0), [Area(0, 0), Global(0)]);
        assert_eq!(initializer_uses(1, 1), [Area(0, 0), Area(1, 0)]);
        // Area handlers use the area's bindings declared before them, and
        // have locals of their own.
        let checked = check_text(&world(
            "var $a = 0; \
             area island { \
                 on exit { $a = 1; } \
                 var $a = 1; \
                 on enter { var $n = $a; { let $a = true; } $a = $n; } \
                 room r {} \
             }",
        ))
        .unwrap();
        let area = &checked.areas[0];
        assert_eq!(var_uses(&area.on_exit), [Global(0)]);
        assert_eq!(var_uses(&area.on_enter), [Area(0, 0), Local(0), Area(0, 0)]);
        let locals: Vec<&str> = area.locals.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(locals, ["$n", "$a"]);
        assert!(checked.rooms[0].locals.is_empty());
    }

    #[test]
    fn area_errors() {
        let explained = |items: &str| {
            let text = world(items);
            check_text(&text)
                .unwrap_err()
                .into_iter()
                .map(|d| {
                    let span = d.span.expect("a span");
                    let notes = d
                        .notes
                        .into_iter()
                        .map(|n| match n.span {
                            Some(s) => format!("{} ({})", n.message, &text[s.start..s.end]),
                            None => n.message,
                        })
                        .collect::<Vec<_>>();
                    (d.message, text[span.start..span.end].to_string(), notes)
                })
                .collect::<Vec<_>>()
        };
        let error = |message: &str, at: &str, notes: &[&str]| {
            (
                message.to_string(),
                at.to_string(),
                notes.iter().map(|n| n.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            explained(
                "area island { var $tide = 0; room beach {} } room r { on enter { $tide = 1; } }"
            ),
            [error(
                "cannot find variable `$tide`",
                "$tide",
                &[
                    "a variable `$tide` is declared in area `island` ($tide)",
                    "an area variable can only be used in its area, and in the rooms and areas \
                     declared in it"
                ]
            )]
        );
        assert_eq!(
            explained("area island { room r { on enter { $tide = 1; } } var $tide = 0; }"),
            [error(
                "cannot find variable `$tide`",
                "$tide",
                &[
                    "`$tide` is declared later, here ($tide)",
                    "a variable can only be used after its declaration"
                ]
            )]
        );
        assert_eq!(
            explained("area island { var $a = 0; let $a = 1; room r {} }"),
            [error(
                "`$a` is declared more than once",
                "$a",
                &["first declared here ($a)"]
            )]
        );
        // An area's initializers and handlers cannot see its rooms' bindings.
        assert_eq!(
            explained("area island { room r { var $n = 0; } var $a = $n; on enter { $n = 1; } }")
                .into_iter()
                .map(|(message, at, _)| (message, at))
                .collect::<Vec<_>>(),
            [
                ("cannot find variable `$n`".to_string(), "$n".to_string()),
                ("cannot find variable `$n`".to_string(), "$n".to_string())
            ]
        );
        assert_eq!(
            explained("area island { let $a = 0; on enter { $a = 1; } room r {} }")[0].0,
            "cannot assign to `$a`"
        );
        assert_eq!(
            explained("area a { area c { room r {} } } area c {}"),
            [error(
                "area `c` is reopened at the top level",
                "c",
                &[
                    "first declared in area `a` here (c)",
                    "all of an area's fragments must be at the top level, or all directly in \
                     the same area"
                ]
            )]
        );
        assert_eq!(
            explained("area a { room r {} area r {} }"),
            [error(
                "`r` is declared more than once",
                "r",
                &["first declared here (r)"]
            )]
        );
        // Rooms in different areas share one namespace, so a room in
        // another area is a misplaced fragment.
        assert_eq!(
            explained("area a { room r {} } area b { room r {} }"),
            [error(
                "room `r` is reopened in area `b`",
                "r",
                &[
                    "first declared in area `a` here (r)",
                    "all of a room's fragments must be at the top level, or all directly in the \
                     same area"
                ]
            )]
        );
        assert_eq!(
            explained("area a { room r { east = a; } }"),
            [error(
                "`east` must name a room",
                "a",
                &[
                    "declared here (a)",
                    "`east` names the room `ego` goes to when it walks off the room's east edge"
                ]
            )]
        );
        assert_eq!(
            explained("area a { room r {} on leave {} }"),
            [error(
                "unknown event or verb `leave`",
                "leave",
                &[
                    "areas have `on enter`, `on exit`, `on key`, `on walk_end`, `on play_end` and `on touch` handlers, and one for each command"
                ]
            )]
        );
        assert_eq!(
            explained("area a { room r {} on enter {} on exit {} on exit {} on enter {} }"),
            [
                error(
                    "area `a` has more than one `on exit` handler",
                    "on exit",
                    &["first handler is here (on exit)", ONE_HANDLER_NOTE]
                ),
                error(
                    "area `a` has more than one `on enter` handler",
                    "on enter",
                    &["first handler is here (on enter)", ONE_HANDLER_NOTE]
                )
            ]
        );
        // Rooms still have no `on exit`.
        assert_eq!(
            explained("area a { room r { on exit {} } }")[0].0,
            "unknown event or verb `exit`"
        );
    }

    #[test]
    fn local_scope_errors() {
        let explained = |room: &str| {
            explain(&game("", room))
                .into_iter()
                .map(|(message, at, notes)| (message, at.to_string(), notes))
                .collect::<Vec<_>>()
        };
        let strings = |notes: &[&str]| notes.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // Used before its declaration.
        assert_eq!(
            explained("on enter { $a = 1; var $a = 2; }"),
            [(
                "cannot find variable `$a`".to_string(),
                "$a".to_string(),
                strings(&[
                    "`$a` is declared later, here",
                    "a variable can only be used after its declaration"
                ])
            )]
        );
        // In its own initializer, with no outer binding.
        assert_eq!(
            explained("on enter { var $a = $a + 1; }"),
            [(
                "cannot find variable `$a`".to_string(),
                "$a".to_string(),
                strings(&["a variable cannot be used in its own initializer"])
            )]
        );
        // After its block.
        let text = game("", "on enter { if true { var $a = 1; } $a = 2; }");
        let errors = check_text(&text).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "cannot find variable `$a`");
        let notes: Vec<(&str, Option<&str>)> = errors[0]
            .notes
            .iter()
            .map(|n| (n.message.as_str(), n.span.map(|s| &text[s.start..s.end])))
            .collect();
        assert_eq!(
            notes,
            [
                ("`$a` is declared in a block here", Some("$a")),
                (
                    "a variable declared in a block can only be used inside it",
                    None
                ),
            ]
        );
        // In a sibling block.
        assert_eq!(
            messages(&game("", "on enter { { var $a = 1; } { $a = 2; } }")),
            ["cannot find variable `$a`"]
        );
        // Assigning to a local `let`.
        assert_eq!(
            explained("on enter { let $a = 1; $a = 2; }"),
            [(
                "cannot assign to `$a`".to_string(),
                "$a".to_string(),
                strings(&[
                    "it is declared with `let`, so it is immutable",
                    "declare it with `var` to be able to assign to it"
                ])
            )]
        );
        // A local with an error in its initializer is still declared, so
        // its uses are not reported again.
        assert_eq!(
            messages(&game("", "on enter { var $a = $x; $a = 1; }")),
            ["cannot find variable `$x`"]
        );
    }

    /// A game whose many rooms each declare `$x`.
    fn game_text_with_room_vars(rooms: usize) -> String {
        let mut text = String::from("object ego { location = s; }\n");
        for room in 0..rooms {
            text += &format!("room r{room} {{ var $x = 1; }}\n");
        }
        text
    }

    #[test]
    fn redeclaration_and_shadowing() {
        assert_eq!(
            explain(&game("var $a = 1; let $a = 2;", "")),
            [(
                "`$a` is declared more than once".to_string(),
                "$a",
                vec!["first declared here".to_string()]
            )]
        );
        assert_eq!(
            explain(&game("", "var $a = 1; var $a = 2;")),
            [(
                "`$a` is declared more than once".to_string(),
                "$a",
                vec!["first declared here".to_string()]
            )]
        );
        // In a block, too, but a block may shadow its enclosing blocks.
        assert_eq!(
            explain(&game(
                "",
                "on enter { var $a = 1; { var $a = 2; } if true { let $a = true; } let $a = 3; }"
            )),
            [(
                "`$a` is declared more than once".to_string(),
                "$a",
                vec!["first declared here".to_string()]
            )]
        );
        // Different rooms may use the same name, and a global declared
        // after a room does not conflict with its bindings.
        check_text(
            "object ego { location = r; } room r { var $a = 1; } room s { var $a = true; } var $a = 2;",
        )
        .unwrap();
    }

    #[test]
    fn mutability_and_initializers() {
        assert_eq!(
            explain(&game("let $a = 1;", "on enter { $a += 1; }")),
            [(
                "cannot assign to `$a`".to_string(),
                "$a",
                vec![
                    "it is declared with `let`, so it is immutable".to_string(),
                    "declare it with `var` to be able to assign to it".to_string()
                ]
            )]
        );
        // A `let` initializer may use any visible binding, in every scope:
        // the `let` is immutable, not a constant.
        check_text(&game(
            "var $a = 1; let $b = $a + 1;",
            "var $c = 2; let $d = $c + $b; on enter { var $e = $d; let $f = ($e) * $a; }",
        ))
        .unwrap();
        // It still cannot be assigned, wherever it is.
        let cannot_assign =
            |items: &str, room: &str| -> Vec<String> { messages(&game(items, room)) };
        for (items, room) in [
            ("var $a = 1; let $b = $a;", "on enter { $b = 2; }"),
            ("var $a = 1;", "let $b = $a; on enter { $b += 1; }"),
            ("var $a = 1;", "on enter { let $b = $a; $b = 2; }"),
        ] {
            assert_eq!(cannot_assign(items, room), ["cannot assign to `$b`"]);
        }
        check_text(&game(
            "let $a = 1; let $b = $a + 1; var $c = $a + $b;",
            "var $d = $c; let $e = $b;",
        ))
        .unwrap();
    }

    /// A game with a view `v`, the objects `crab` and `gull` shown with
    /// it, `items` at the top level and `room` inside its room.
    fn with_objects(items: &str, room: &str) -> String {
        game(
            &format!(
                "view v {{ file = \"v.agv\"; }} unmanaged object crab {{ view = v; }} \
                 unmanaged object gull {{ view = v; }} {items}"
            ),
            room,
        )
    }

    #[test]
    fn decorative_objects() {
        use crate::game::Expr;
        let text = with_objects(
            "let $top = 4;",
            "on enter { crab.show(1, 2); if true { gull.show($top * 2, 3); } }",
        );
        let checked = check_text(&text).unwrap();
        let names: Vec<(&str, &str, usize)> = checked
            .objects
            .iter()
            .map(|o| (o.name.as_str(), &text[o.span.start..o.span.end], o.view))
            .collect();
        assert_eq!(names, [("crab", "crab", 0), ("gull", "gull", 0)]);
        assert!(checked.views[0].used);
        let [
            Stmt::Show {
                object: 0,
                x,
                y,
                span,
            },
            Stmt::If { branches, .. },
        ] = &checked.rooms[0].on_enter[..]
        else {
            panic!("unexpected statements: {:?}", checked.rooms[0].on_enter);
        };
        assert!(matches!(x, Expr::Int { digits, .. } if digits == "1"));
        assert!(matches!(y, Expr::Int { digits, .. } if digits == "2"));
        assert_eq!(&text[span.start..span.end], "crab.show(1, 2)");
        // Coordinates are integer expressions, folded later.
        let [Stmt::Show { object: 1, x, .. }] = &branches[0].body[..] else {
            panic!("unexpected branch: {:?}", branches[0].body);
        };
        assert!(matches!(x, Expr::Binary { .. }));
    }

    #[test]
    fn objects_and_views_can_be_used_before_their_declarations() {
        // The room shows the crab before the crab is declared, and the crab
        // names a view declared after it.
        let text = "object ego { location = r; }\n\
                    room r { on enter { crab.show(1, 2); } }\n\
                    unmanaged object crab { view = v; }\n\
                    view v { file = \"v.agv\"; }";
        let checked = check_text(text).unwrap();
        assert_eq!(checked.objects[0].name, "crab");
        assert_eq!(checked.objects[0].view, 0);
        assert!(checked.views[0].used);
        assert!(matches!(
            checked.rooms[0].on_enter[..],
            [Stmt::Show { object: 0, .. }]
        ));
    }

    #[test]
    fn object_declaration_errors() {
        let declared = |object: &str| {
            explain(&game(
                &format!("view v {{ file = \"v.agv\"; }} {object}"),
                "",
            ))
            .into_iter()
            .map(|(message, at, notes)| (message, at.to_string(), notes))
            .collect::<Vec<_>>()
        };
        let owned = |notes: &[&str]| notes.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let not_yet = |name: &str| {
            (
                format!("property `{name}` is not supported yet"),
                name.to_string(),
                owned(&["an unmanaged object's only property is its `view`"]),
            )
        };
        let managed_only = |name: &str| {
            (
                format!("unmanaged object `crab` cannot have `{name}`"),
                name.to_string(),
                owned(&[
                    "declared unmanaged here",
                    "only managed objects have a location, a name, words and a position; \
                     an unmanaged object is decoration that `show` displays",
                ]),
            )
        };
        assert_eq!(
            declared("unmanaged object crab { }"),
            [(
                "object `crab` has no `view`".to_string(),
                "crab".to_string(),
                owned(&[
                    "an unmanaged object must have a `view`: the view its `show` method \
                         displays"
                ])
            )]
        );
        assert_eq!(
            declared(
                "unmanaged object crab { view = v; location = r; name = \"c\"; words = \"c\"; \
                 x = 1; y = 2; colour = 3; }"
            ),
            [
                managed_only("location"),
                managed_only("name"),
                managed_only("words"),
                managed_only("x"),
                managed_only("y"),
                not_yet("colour"),
            ]
        );
        assert_eq!(
            declared("unmanaged object crab { view = v; view = v; }"),
            [(
                "`view` is set more than once".to_string(),
                "view".to_string(),
                owned(&["first set here"])
            )]
        );
        assert_eq!(
            declared("unmanaged object crab { view = r; }")[0].0,
            "`view` must name a view"
        );
    }

    #[test]
    fn objects_are_managed_unless_declared_unmanaged() {
        let text =
            |objects: &str| format!("{EGO}room r {{}} view v {{ file = \"v.agv\"; }} {objects}");
        // Managed objects, with or without the modifier, need no view, and
        // are not shown, so they are not in `Game::objects`.
        let game = check_text(&text(
            "object key {} managed object coin {} managed object coin {} \
             unmanaged object crab { view = v; } object crab {} unmanaged object crab {}",
        ))
        .unwrap();
        assert_eq!(game.objects.len(), 1);
        assert_eq!(game.objects[0].name, "crab");
        // `managed` and `unmanaged` are keywords only before `object`.
        let game = check_text(&text(
            "unmanaged object managed { view = v; } unmanaged object unmanaged { view = v; }",
        ))
        .unwrap();
        assert_eq!(game.objects.len(), 2);
        assert_eq!(game.objects[1].name, "unmanaged");
    }

    #[test]
    fn managed_object_locations_and_names() {
        use crate::game::{Location, Managed};
        let text = "object ego { location = r; } room r {} room s {}\n\
                    object shell { name = \"a shell\"; location = s; }\n\
                    object candle { location = ego; }\n\
                    object rock { location = r; }\n\
                    object ghost {}\n\
                    object candle { name = \"a candle\"; }";
        let game = check_text(text).unwrap();
        let summary: Vec<(&str, Option<String>, Location)> = game
            .managed
            .iter()
            .map(
                |Managed {
                     name,
                     inventory_name,
                     start,
                     ..
                 }| {
                    (
                        name.as_str(),
                        inventory_name.as_ref().and_then(Text::written),
                        *start,
                    )
                },
            )
            .collect();
        assert_eq!(
            summary,
            [
                ("shell", Some("a shell".to_string()), Location::Room(1)),
                ("candle", Some("a candle".to_string()), Location::Ego),
                ("rock", None, Location::Room(0)),
                ("ghost", None, Location::Nowhere),
            ]
        );
        let name = game.managed[0].inventory_name.as_ref().unwrap();
        assert_eq!(&text[name.span.start..name.span.end], "\"a shell\"");
        assert!(game.objects.is_empty());
    }

    #[test]
    fn object_handlers() {
        // Handlers from every fragment run in declaration order, each in
        // its own block; an empty handler still replaces the default.
        let text = "object ego { location = r; }\n\
                    var $n = 1;\n\
                    object shell { name = \"a shell\"; words = \"shell\";\n\
                        on take { default(); var $k = $n; $n = $k; }\n\
                        on drop {} }\n\
                    room r {}\n\
                    object shell { on take { let $k = true; if $k { default(); } } }\n\
                    object rock { words = \"rock\"; }";
        let game = check_text(text).unwrap();
        let shell = &game.managed[0];
        let Some([Stmt::Block { body: first }, Stmt::Block { body: second }]) =
            shell.on_take.as_deref()
        else {
            panic!("expected two blocks: {:?}", shell.on_take);
        };
        assert!(matches!(first[0], Stmt::Default { .. }));
        assert_eq!(first.len(), 3);
        assert_eq!(second.len(), 2);
        assert_eq!(shell.on_drop, Some(Vec::new()));
        let locals: Vec<_> = shell
            .locals
            .iter()
            .map(|local| local.name.as_str())
            .collect();
        assert_eq!(locals, ["$k", "$k"]);
        assert_eq!(
            (
                game.managed[1].on_take.clone(),
                game.managed[1].on_drop.clone()
            ),
            (None, None)
        );
    }

    #[test]
    fn object_handler_errors() {
        // Objects' handlers see the global bindings declared before them,
        // and no room's. They can show an unmanaged object. Rooms are
        // checked before objects' handlers.
        let text = "object ego { location = r; on take {} }\n\
                    unmanaged object gull { view = v; on drop {} }\n\
                    view v { file = \"v.agv\"; }\n\
                    object shell { name = \"a shell\"; words = \"shell\";\n\
                        on look {} on take {} on take {} on drop { $later = 1; } }\n\
                    object rock { name = \"a rock\"; words = \"rock\";\n\
                        on take { default(); quit(); default(); } }\n\
                    var $later = 0;\n\
                    room r { var $here = 1; on enter { default(); } }\n\
                    object shell { on take { $here = 2; } on drop { gull.show(1, 1); } }";
        let errors: Vec<_> = explain(text)
            .into_iter()
            .map(|(message, at, notes)| (message, at, notes.join(" / ")))
            .collect();
        let expected = [
            (
                "`default` can only be used in a handler for a command",
                "default",
                "`default()` runs the default action of the command the handler is for",
            ),
            (
                "`ego` cannot have an `on take` handler",
                "on take",
                "`ego` is the player, whom commands cannot name",
            ),
            (
                "unmanaged object `gull` cannot have an `on drop` handler",
                "on drop",
                "declared unmanaged here / the player can only name managed objects; an unmanaged object is decoration that `show` displays",
            ),
            (
                "unknown event or verb `look`",
                "look",
                "objects have `on take` and `on drop` handlers, and one for each verb",
            ),
            (
                "object `shell` has more than one `on take` handler",
                "on take",
                "first handler is here / an object can have one handler for each command in \
                 each of its fragments",
            ),
            (
                "cannot find variable `$later`",
                "$later",
                "`$later` is declared later, here / a variable can only be used after its \
                 declaration",
            ),
            (
                "cannot find variable `$here`",
                "$here",
                "a variable `$here` is declared in room `r` / a room variable can only be used \
                 in its own room",
            ),
        ];
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(message, at, notes)| (message.to_string(), at, notes.to_string()))
            .collect();
        assert_eq!(errors, expected);
    }

    #[test]
    fn handlers_that_never_run_are_warned_about() {
        let text = "object ego { location = r; } room r {}\n\
                    object rock { words = \"rock\"; on take { default(); } }\n\
                    object shell { name = \"a shell\"; on drop {} }";
        let (game, diagnostics) = check_files(text, &[]);
        assert!(game.is_some());
        let warnings: Vec<_> = diagnostics
            .iter()
            .map(|d| (d.message.as_str(), d.notes[0].message.as_str()))
            .collect();
        assert_eq!(
            warnings,
            [
                (
                    "object `rock` has no `name`, so its `on take` never runs",
                    "only an object with a `name` can be taken and dropped"
                ),
                (
                    "object `shell` has no `words`, so its `on drop` never runs",
                    "the player names an object in a command with one of its `words`"
                ),
            ]
        );
    }

    #[test]
    fn managed_object_errors() {
        let explained = |objects: &str| {
            explain(&format!(
                "{EGO}room r {{}} view v {{ file = \"v.agv\"; }} unmanaged object crab {{ view = v; }} {objects}"
            ))
            .into_iter()
            .map(|(message, at, notes)| (message, at.to_string(), notes))
            .collect::<Vec<_>>()
        };
        let location_note = "an object's `location` names the room it starts in, or `ego` if it \
                             starts carried; without one, it starts nowhere";
        let first = |objects: &str| {
            let mut errors = explained(objects);
            assert_eq!(errors.len(), 1, "{errors:?}");
            errors.remove(0)
        };
        let error = first("object key { location = v; }");
        assert_eq!(
            (error.0.as_str(), error.1.as_str()),
            ("`location` must name a room", "v")
        );
        assert_eq!(error.2, ["declared here", location_note]);
        for (value, at) in [("crab", "crab"), ("\"r\"", "\"r\""), ("3", "3")] {
            let error = first(&format!("object key {{ location = {value}; }}"));
            assert_eq!(
                (error.0.as_str(), error.1.as_str()),
                ("`location` must name a room", at)
            );
            assert_eq!(error.2.last().unwrap(), location_note);
        }
        let error = first("object key { location = nowhere; }");
        assert_eq!(error.0, "cannot find room `nowhere`");
        assert_eq!(
            first("object key { location = ego; }"),
            (
                "object `key` starts carried, but has no `name`".to_string(),
                "ego".to_string(),
                vec![
                    "only an object with a `name`, the name the inventory shows, can be carried"
                        .to_string()
                ]
            )
        );
        assert_eq!(
            first("object key { name = 3; }").0,
            "`name` must be a string literal"
        );
        assert_eq!(
            first("object key { name = key; }").0,
            "`name` must be a string literal"
        );
        let error = first("let $n = 1; object key { name = \"key $n\"; }");
        assert_eq!(
            (error.0.as_str(), error.1.as_str()),
            ("an object's `name` cannot interpolate a binding", "$n")
        );
        assert_eq!(
            first("object key { name = \"a\"; } object key { name = \"b\"; }"),
            (
                "`name` is set more than once".to_string(),
                "name".to_string(),
                vec!["first set here".to_string()]
            )
        );
        // Errors in both properties are reported.
        assert_eq!(explained("object key { name = 1; location = 2; }").len(), 2);
        // Positions.
        let at = |objects: &str| {
            let error = first(objects);
            (error.0, error.1)
        };
        let pair = |message: &str, at: &str| (message.to_string(), at.to_string());
        assert_eq!(
            at("object boat { view = v; location = r; }"),
            pair(
                "object `boat` has a `view` and starts in a room, but has no position",
                "view"
            )
        );
        assert_eq!(
            at("object boat { view = v; x = 1; }"),
            pair("object `boat` has `x` but no `y`", "x")
        );
        assert_eq!(
            at("object boat { view = v; y = 1; }"),
            pair("object `boat` has `y` but no `x`", "y")
        );
        assert_eq!(
            at("object boat { x = 1; y = 2; }"),
            pair("object `boat` has a position but no `view`", "x")
        );
        assert_eq!(
            at("object boat { view = v; x = r; y = 2; }"),
            pair("`x` must be an integer literal", "r")
        );
        assert_eq!(
            at("object boat { view = crab; }").0,
            "`view` must name a view"
        );
        // A view without a position is fine while the object is nowhere or
        // carried, and a position is fine wherever it starts.
        for fine in [
            "object boat { view = v; }",
            "object boat { name = \"a boat\"; view = v; location = ego; }",
            "object boat { view = v; x = 1; y = 2; }",
            "object boat { view = v; location = r; x = 1; y = 2; }",
        ] {
            // `ego` is drawn, as a portable object with a view needs.
            let ego = "object ego { location = r; view = v; x = 10; y = 50; }";
            let text = format!("{ego} room r {{}} view v {{ file = \"v.agv\"; }} {fine}");
            assert!(check_text(&text).is_ok(), "{fine}");
        }
        // Without a drawn `ego`, a portable object with a view is an error.
        let (message, at, notes) =
            explained("object boat { name = \"a boat\"; view = v; }").remove(0);
        assert_eq!(
            (message.as_str(), at.as_str()),
            (
                "object `boat` can be dropped, and has a `view`, but `ego` has none",
                "view"
            )
        );
        assert_eq!(
            notes[0],
            "a dropped object is drawn at `ego`'s feet, so `ego` needs a `view`"
        );
    }

    #[test]
    fn object_words() {
        let text = format!(
            "{EGO}room r {{}}\n\
             object shell {{ words = \"Shell\", \"seashell2\"; name = \"a shell\"; }}\n\
             object rock {{ words = \"rock\"; }}\n\
             object pebble {{}}"
        );
        let game = check_text(&text).unwrap();
        let words = |object: usize| -> Vec<&str> {
            game.managed[object]
                .words
                .iter()
                .map(|word| word.text.as_str())
                .collect()
        };
        assert_eq!(words(0), ["shell", "seashell2"]);
        assert_eq!(words(1), ["rock"]);
        assert!(words(2).is_empty());
        let span = game.managed[0].words[0].span;
        assert_eq!(&text[span.start..span.end], "\"Shell\"");
    }

    #[test]
    fn object_word_errors() {
        let explained = |objects: &str| {
            explain(&format!("{EGO}room r {{}} {objects}"))
                .into_iter()
                .map(|(message, at, notes)| (message, at.to_string(), notes))
                .collect::<Vec<_>>()
        };
        let one = |objects: &str| {
            let mut errors = explained(objects);
            assert_eq!(errors.len(), 1, "{objects}: {errors:?}");
            let (message, at, _) = errors.remove(0);
            (message, at)
        };
        let pair = |message: &str, at: &str| (message.to_string(), at.to_string());
        for (word, at) in [
            ("\"sea shell\"", "\"sea shell\""),
            ("\"2nd\"", "\"2nd\""),
            ("\"caf\u{e9}\"", "\"caf\u{e9}\""),
        ] {
            let objects = format!("object o {{ words = {word}; }}");
            assert_eq!(
                one(&objects),
                pair(
                    &format!(
                        "`{}` is not a word the player can type",
                        &word[1..word.len() - 1]
                    ),
                    at
                )
            );
        }
        assert_eq!(
            one("object o { words = \"\"; }"),
            pair("a word cannot be empty", "\"\"")
        );
        assert_eq!(
            one("object o { words = 3; }"),
            pair("each word must be a string literal", "3")
        );
        assert_eq!(
            one("let $n = 1; object o { words = \"a$n\"; }"),
            pair("a word cannot interpolate a binding", "$n")
        );
        let (message, at, notes) =
            explained("object o { words = \"shell\", \"SHELL\"; }").remove(0);
        assert_eq!(
            (message.as_str(), at.as_str()),
            ("word `shell` is repeated", "\"SHELL\"")
        );
        assert_eq!(notes[0], "first given here");
        let (message, at, notes) = explained("object o { words = \"Get\"; }").remove(0);
        assert_eq!(
            (message.as_str(), at.as_str()),
            (
                "`get` is a command word, so it cannot be an object's word",
                "\"Get\""
            )
        );
        assert_eq!(
            notes,
            ["the command words are `take`, `get`, `drop`, `inventory` and `i`"]
        );
        assert_eq!(
            one("object o { words = \"an\"; }"),
            pair(
                "`an` is ignored in commands, so it cannot be an object's word",
                "\"an\""
            )
        );
        let (message, at, notes) =
            explained("object o { words = \"rock\"; } object p { words = \"stone\", \"Rock\"; }")
                .remove(0);
        assert_eq!(
            (message.as_str(), at.as_str()),
            ("word `rock` already names object `o`", "\"Rock\"")
        );
        assert_eq!(notes[0], "given to `o` here");
        // Every error in a list is reported, and a fragment adds no second
        // list.
        assert_eq!(
            explained("object o { words = \"1\", \"take\", \"x y\"; }").len(),
            3
        );
        assert_eq!(
            one("object o { words = \"a1\"; } object o { words = \"b1\"; }"),
            pair("`words` is set more than once", "words")
        );
        // Unmanaged objects have no words.
        let errors = explained(
            "view v { file = \"v.agv\"; } unmanaged object o { view = v; words = \"o\"; }",
        );
        assert_eq!(errors[0].1, "words");
    }

    /// The objects and rooms the location method tests use.
    const PLACES: &str = "object ego { location = r; view = v; x = 10; y = 50; }\n\
        room r {} room s { picture = p; }\n\
        view v { file = \"v.agv\"; } picture p { file = \"p.agp\"; }\n\
        object shell { name = \"a shell\"; location = s; }\n\
        object rock { location = r; }\n\
        unmanaged object crab { view = v; }\n\
        object lamp { view = v; }\n\
        object boat { view = v; location = r; x = 10; y = 50; }\n\
        object gem { name = \"a gem\"; view = v; x = 10; y = 50; }\n";

    #[test]
    fn location_methods() {
        use crate::game::{Expr, Location};
        let text = format!(
            "{PLACES}var $had = ego.has(shell);\n\
             room r {{ on enter {{\n\
                 shell.move_to(ego); rock.move_to(s); shell.remove();\n\
                 if !rock.is_in(r) && shell.is_nowhere() {{ quit(); }}\n\
                 var $here = shell.is_in(ego);\n\
             }} on draw {{ rock.move_to(r); }} }}"
        );
        let game = check_text(&text).unwrap();
        let Expr::IsIn {
            object: 0,
            location: Location::Ego,
            span,
        } = game.globals[0].value
        else {
            panic!("unexpected initializer: {:?}", game.globals[0].value);
        };
        assert_eq!(&text[span.start..span.end], "ego.has(shell)");
        let room = &game.rooms[0];
        let moves: Vec<(usize, Location)> = room
            .on_enter
            .iter()
            .filter_map(|stmt| match stmt {
                Stmt::Move { object, to, .. } => Some((*object, *to)),
                _ => None,
            })
            .collect();
        assert_eq!(
            moves,
            [
                (0, Location::Ego),
                (1, Location::Room(1)),
                (0, Location::Nowhere)
            ]
        );
        let Stmt::If { branches, .. } = &room.on_enter[3] else {
            panic!("expected an `if`");
        };
        let Expr::Binary { lhs, rhs, .. } = &branches[0].condition else {
            panic!("expected `&&`");
        };
        assert!(matches!(
            &**lhs,
            Expr::Not { operand, .. }
                if matches!(**operand, Expr::IsIn { object: 1, location: Location::Room(0), .. })
        ));
        assert!(matches!(
            **rhs,
            Expr::IsIn {
                object: 0,
                location: Location::Nowhere,
                ..
            }
        ));
        assert_eq!(room.locals[0].ty, Type::Bool);
        // Moves are allowed in `on draw`.
        assert!(matches!(
            room.on_draw[..],
            [Stmt::Move {
                object: 1,
                to: Location::Room(0),
                ..
            }]
        ));
    }

    #[test]
    fn set_view_records_the_views_ego_is_given() {
        // `ego` is given `w` twice and `x` once, and its own view, `v`,
        // again, in a room's handlers and an object's: each view is
        // recorded once, where it is first named, and is used, so no view
        // is warned about. They are in source order, though the object's
        // handlers are checked after the room's.
        let text = "object ego { location = r; view = v; x = 10; y = 50; }\n\
                    view v { file = \"v.agv\"; } view w { file = \"v.agv\"; }\n\
                    view x { file = \"v.agv\"; }\n\
                    object shell { name = \"a shell\"; words = \"shell\"; location = r;\n\
                        on take { ego.set_view(v); } }\n\
                    room r {\n\
                        on draw { ego.set_view(x); }\n\
                        on enter { ego.set_view(w); if true { ego.set_view(w); } }\n\
                    }";
        let game = check_text(text).unwrap();
        let named: Vec<(usize, &str)> = game
            .ego_views
            .iter()
            .map(|&(view, span)| (view, &text[span.start..span.end]))
            .collect();
        assert_eq!(named, [(0, "v"), (2, "x"), (1, "w")]);
        assert!(game.views.iter().all(|view| view.used));
        let call = |view| Stmt::SetView {
            view,
            span: Span::new(0, 0),
        };
        let without_spans = |stmt: &Stmt| match stmt {
            Stmt::SetView { view, .. } => call(*view),
            other => other.clone(),
        };
        assert_eq!(
            game.rooms[0]
                .on_draw
                .iter()
                .map(without_spans)
                .collect::<Vec<_>>(),
            [call(2)]
        );
        assert_eq!(without_spans(&game.rooms[0].on_enter[0]), call(1));
    }

    /// A game whose `ego` has a view, with `body` in `on EVENT` of its room.
    fn drawn(event: &str, body: &str) -> String {
        format!("{PLACES} room t {{ on {event} {{ {body} }} }}")
    }

    #[test]
    fn questions_about_ego() {
        use crate::game::{Direction, EgoQuery, Expr};
        // A direction is meant even where a room has its name.
        let text = drawn(
            "enter",
            "let $x = ego.x(); let $y = ego.y(); let $c = ego.has_control(); \
             let $f = ego.is_facing(east);",
        ) + "room east {}";
        let game = check_text(&text).unwrap();
        let room = game.rooms.iter().find(|room| room.name == "t").unwrap();
        let queries: Vec<EgoQuery> = room
            .on_enter
            .iter()
            .map(|stmt| match stmt {
                Stmt::Declare {
                    value: Expr::Ego { query, .. },
                    ..
                } => *query,
                other => panic!("expected a question, found {other:?}"),
            })
            .collect();
        assert_eq!(
            queries,
            [
                EgoQuery::X,
                EgoQuery::Y,
                EgoQuery::HasControl,
                EgoQuery::IsFacing(Direction::East)
            ]
        );
        assert_eq!(
            room.locals.iter().map(|l| l.ty).collect::<Vec<_>>(),
            [Type::Int, Type::Int, Type::Bool, Type::Bool]
        );
        // They can be used in every handler, and in any binding.
        let uses = "var $a = ego.x(); area z { var $b = ego.y(); on enter { $b = ego.x(); } \
                    on exit { if ego.has_control() {} } \
                    room u { var $c = ego.is_facing(north); \
                    on draw { if ego.x() > 5 && ego.has_control() {} } \
                    on key(F2) { $c = !ego.is_facing(south); } } }";
        check_text(&format!("{PLACES}{uses}")).unwrap();
    }

    #[test]
    fn walks_of_objects() {
        use crate::game::{Direction, EgoQuery, Expr};
        let text = format!(
            "{PLACES} area a {{ on walk_end(crab) {{}} on walk_end(ego) {{}} room t {{ \
             var $x = crab.x(); on enter {{ crab.walk_to(1, 2); crab.walk_to($x, 2, 3); \
             if crab.walk_blocked() && crab.is_facing(west) {{ crab.stop(); }} }} \
             on walk_end(crab) {{ $x = crab.y(); }} }} }}"
        );
        let game = check_text(&text).unwrap();
        let area = &game.areas[0];
        assert_eq!(area.on_object_walk_end, [(0, Vec::new())]);
        assert_eq!(area.on_walk_end.len(), 1);
        let room = game.rooms.iter().find(|room| room.name == "t").unwrap();
        assert_eq!(room.on_object_walk_end.len(), 1);
        let [
            Stmt::WalkTo {
                object: 0, step, ..
            },
            Stmt::WalkTo { .. },
            Stmt::If { branches, .. },
        ] = &room.on_enter[..]
        else {
            panic!("unexpected statements: {:?}", room.on_enter);
        };
        assert!(matches!(step, Expr::Int { digits, .. } if digits == "1"));
        let Expr::Binary { lhs, rhs, .. } = &branches[0].condition else {
            panic!("unexpected condition");
        };
        let query = |expr: &Expr| match expr {
            Expr::Object {
                object: 0, query, ..
            } => *query,
            other => panic!("expected a question, found {other:?}"),
        };
        assert_eq!(query(lhs), EgoQuery::WalkBlocked);
        assert_eq!(query(rhs), EgoQuery::IsFacing(Direction::West));
        assert!(matches!(
            branches[0].body[..],
            [Stmt::StopObject { object: 0, .. }]
        ));
    }

    #[test]
    fn object_walk_errors() {
        let managed = "`lamp` is a managed object";
        let early = "that runs before a room has set up its objects; use `on enter` instead";
        let draw = "`on draw` prepares the room before it is shown, so it cannot show anything";
        for (event, body, message, at, note) in [
            (
                "enter",
                "ego.walk_to(1, 2);",
                "`walk_to` cannot be called on `ego`",
                "walk_to",
                "`ego` walks with `ego.walk(DIRECTION, DISTANCE)`",
            ),
            (
                "enter",
                "lamp.walk_to(1, 2);",
                "`walk_to` needs an unmanaged object",
                "walk_to",
                managed,
            ),
            (
                "enter",
                "lamp.stop();",
                "`stop` needs an unmanaged object",
                "stop",
                managed,
            ),
            (
                "enter",
                "if lamp.is_facing(east) {}",
                "`is_facing` needs an unmanaged object",
                "is_facing",
                managed,
            ),
            (
                "enter",
                "crab.walk_to(1);",
                "`walk_to` takes 2 or 3 arguments but 1 was given",
                "crab.walk_to(1)",
                "the column to walk to, the row, and optionally how many pixels to move at a time",
            ),
            (
                "enter",
                "crab.walk_to(1, 2, true);",
                "expected an integer, found a boolean",
                "true",
                "the step is how many pixels the object moves at a time",
            ),
            (
                "enter",
                "if crab.is_facing(up) {}",
                "`is_facing` takes a direction",
                "up",
                "the directions are `north`, `south`, `east` and `west`",
            ),
            (
                "enter",
                "crab.stop(1);",
                "`stop` takes 0 arguments but 1 was given",
                "crab.stop(1)",
                "it ends the object's walk",
            ),
            (
                "enter",
                "if crab.walk_to(1, 2) {}",
                "`walk_to` returns nothing, so it cannot be used as a value",
                "walk_to",
                "it is a statement, such as `crab.walk_to(...);`",
            ),
            (
                "draw",
                "crab.walk_to(1, 2);",
                "`walk_to` cannot be used in `on draw`",
                "walk_to",
                draw,
            ),
            (
                "draw",
                "crab.stop();",
                "`stop` cannot be used in `on draw`",
                "stop",
                draw,
            ),
            (
                "draw",
                "if crab.walk_blocked() {}",
                "`walk_blocked` cannot be used on an object in `on draw`",
                "walk_blocked",
                early,
            ),
            (
                "walk_end(lamp)",
                "",
                "`on walk_end` needs an unmanaged object",
                "lamp",
                managed,
            ),
            (
                "walk_end(crab) {} on walk_end(crab)",
                "",
                "room `t` has more than one `on walk_end(crab)` handler",
                "on walk_end",
                "first handler is here",
            ),
        ] {
            let text = drawn(event, body);
            let found = explain(&text);
            assert_eq!(found.len(), 1, "{event} {body}: {found:?}");
            let (found_message, found_at, notes) = &found[0];
            assert_eq!((found_message.as_str(), *found_at), (message, at), "{body}");
            assert_eq!(notes[0], note, "{body}");
        }
        for (event, body, message, at) in [
            (
                "enter",
                "nobody.walk_to(1, 2);",
                "cannot find object `nobody`",
                "nobody",
            ),
            (
                "enter",
                "s.walk_to(1, 2);",
                "`walk_to` needs an object",
                "s",
            ),
            (
                "walk_end(nobody)",
                "",
                "cannot find object `nobody`",
                "nobody",
            ),
        ] {
            let text = drawn(event, body);
            let found = explain(&text);
            assert_eq!((found[0].0.as_str(), found[0].1), (message, at));
            assert_eq!(found.len(), 1, "{body}: {found:?}");
        }
        // Bindings initialized before a room has set up its objects.
        for (binding, place) in [
            ("var $n = crab.x();", "the initializer of a global binding"),
            (
                "area a { var $n = crab.x(); }",
                "the initializer of an area's binding",
            ),
        ] {
            let text = format!("{PLACES}{binding}");
            let found = explain(&text);
            assert_eq!(found.len(), 1, "{found:?}");
            let message = format!("`x` cannot be used on an object in {place}");
            assert_eq!(found[0].0, message);
            assert_eq!(found[0].2, [early]);
        }
    }

    #[test]
    fn touches() {
        let text = format!(
            "{PLACES} area a {{ on touch(crab) {{}} room t {{ \
             on touch(crab) {{ ego.move_to(r); }} }} \
             room t {{ on touch(crab) {{ ego.stop(); }} }} }}"
        );
        let game = check_text(&text).unwrap();
        assert_eq!(game.areas[0].on_touch, [(0, Vec::new())]);
        let room = game.rooms.iter().find(|room| room.name == "t").unwrap();
        let [(0, first), (0, second)] = &room.on_touch[..] else {
            panic!("unexpected handlers: {:?}", room.on_touch);
        };
        assert!(matches!(first[..], [Stmt::MoveEgo { .. }]));
        assert!(matches!(
            second[..],
            [Stmt::Stop { .. }, Stmt::EndHandler { stops: true }]
        ));
        assert_eq!(room.repeated().count(), 2);
    }

    #[test]
    fn touch_errors() {
        let write = "write `on touch(OBJECT)`, with the name of an unmanaged object";
        for (event, message, at, note) in [
            (
                "touch",
                "`on touch` needs the object that `ego` touches",
                "touch",
                write,
            ),
            (
                "touch(crab, crab)",
                "`on touch` needs the object that `ego` touches",
                "(crab, crab)",
                write,
            ),
            ("touch(1)", "`on touch` takes an object", "1", write),
            (
                "touch(ego)",
                "`on touch` cannot be used with `ego`",
                "ego",
                "it runs when `ego` and the object it names begin to touch",
            ),
            (
                "touch(lamp)",
                "`on touch` needs an unmanaged object",
                "lamp",
                "`lamp` is a managed object",
            ),
            (
                "touch(s)",
                "`on touch` needs an object",
                "s",
                "declared here",
            ),
            (
                "touch(crab) {} on touch(crab)",
                "room `t` has more than one `on touch(crab)` handler",
                "on touch",
                "first handler is here",
            ),
        ] {
            let text = drawn(event, "");
            let found = explain(&text);
            assert_eq!(found.len(), 1, "{event}: {found:?}");
            assert_eq!((found[0].0.as_str(), found[0].1), (message, at), "{event}");
            assert_eq!(found[0].2[0], note, "{event}");
        }
        let nobody = drawn("touch(nobody)", "");
        assert_eq!(explain(&nobody)[0].0, "cannot find object `nobody`");
        // Without a view, `ego` is nowhere.
        let hidden = "object ego { location = r; } view v { file = \"v.agv\"; }\n\
             unmanaged object crab { view = v; } room r { on touch(crab) {} }";
        let found = explain(hidden);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            (found[0].0.as_str(), found[0].1),
            ("`on touch` needs `ego` to have a `view`", "on touch")
        );
        assert!(found[0].2[0].starts_with("only an `ego` with a `view` is drawn"));
        for object in ["managed object cup", "object ego", "unmanaged object crab"] {
            let text = format!("{PLACES} {object} {{ on touch(crab) {{}} }}");
            let found = explain(&text);
            assert_eq!(found[0].0, "`on touch` is not supported in objects");
            assert_eq!(
                found[0].2,
                ["write `on touch(OBJECT)` in a room, or in an area for all its rooms"]
            );
        }
    }

    #[test]
    fn question_errors() {
        let directions = "the directions are `north`, `south`, `east` and `west`";
        let cases = [
            (
                "if crab.has_control() {}",
                "`has_control` can only be called on `ego`",
                "has_control",
            ),
            ("var $x = shell.x();", "`x` needs an unmanaged object", "x"),
            (
                "var $x = ego.x(1);",
                "`x` takes 0 arguments but 1 was given",
                "ego.x(1)",
            ),
            (
                "if ego.is_facing() {}",
                "`is_facing` takes 1 argument but 0 were given",
                "ego.is_facing()",
            ),
            (
                "if ego.is_facing(up) {}",
                "`ego.is_facing` takes a direction",
                "up",
            ),
            (
                "if ego.is_facing(r) {}",
                "`ego.is_facing` takes a direction",
                "r",
            ),
            (
                "if ego.is_facing(\"west\") {}",
                "`ego.is_facing` takes a direction",
                "\"west\"",
            ),
            (
                "ego.y();",
                "`y` returns a value, so it cannot be a statement",
                "y",
            ),
            (
                "ego.has_control();",
                "`has_control` returns a value, so it cannot be a statement",
                "has_control",
            ),
        ];
        for (body, message, at) in cases {
            let text = drawn("enter", body);
            let found = explain(&text);
            assert_eq!((found[0].0.as_str(), found[0].1), (message, at), "{body}");
            assert_eq!(found.len(), 1, "{body}");
            if message.contains("is_facing") {
                assert_eq!(found[0].2, [directions], "{body}");
            }
        }
        // The types are checked, and a value is not known.
        for body in ["if ego.x() {}", "var $x = ego.has_control() + 1;"] {
            assert!(check_text(&drawn("enter", body)).is_err(), "{body}");
        }
    }

    #[test]
    fn suspending_control() {
        let text = drawn(
            "enter",
            "with ego.suspend_control { let $a = 1; quit(); } if true { with ego.suspend_control {} }",
        );
        let game = check_text(&text).unwrap();
        let room = game.rooms.iter().find(|room| room.name == "t").unwrap();
        let [Stmt::SuspendControl { body, span }, Stmt::If { .. }] = &room.on_enter[..] else {
            panic!("expected `with` and `if`");
        };
        assert!(matches!(
            body[..],
            [Stmt::Declare { .. }, Stmt::Quit { .. }]
        ));
        assert_eq!(&text[span.start..span.end], "with ego.suspend_control");
        // Its bindings are its own.
        let outside = drawn("enter", "with ego.suspend_control { var $a = 1; } $a = 2;");
        assert_eq!(explain(&outside).len(), 1);
    }

    #[test]
    fn suspending_control_errors() {
        let only = "the only `with` statement is `with ego.suspend_control { ... }`";
        let with = "with ego.suspend_control";
        let nested = "`with ego.suspend_control` cannot be used inside another";
        let cases = [
            (
                "enter",
                "with ego.play {}",
                "`with` cannot be used with `play`",
                "play",
                only,
            ),
            (
                "enter",
                "with crab.suspend_control {}",
                "`suspend_control` can only be used on `ego`",
                "crab",
                only,
            ),
            (
                "draw",
                "with ego.suspend_control {}",
                "`with ego.suspend_control` cannot be used in `on draw`",
                with,
                "`on draw` runs before `ego` is set up for the room; use `on enter` instead",
            ),
            (
                "enter",
                "with ego.suspend_control { if true { with ego.suspend_control {} } }",
                nested,
                with,
                "control is already suspended here",
            ),
        ];
        for (event, body, message, at, note) in cases {
            let text = drawn(event, body);
            assert_eq!(
                explain(&text),
                [(message.to_string(), at, vec![note.to_string()])],
                "{body}"
            );
        }
        // The nested one is reported, and points at the outer one.
        let text = drawn(
            "enter",
            "with ego.suspend_control { with ego.suspend_control {} }",
        );
        let error = check_text(&text).unwrap_err().remove(0);
        let first = text.find("with ego").unwrap();
        assert_eq!(error.span.unwrap().start, text.rfind("with ego").unwrap());
        assert_eq!(error.notes[0].span.unwrap().start, first);
        // Errors in the body are reported too.
        let text = drawn("enter", "with ego.play { $nothing = 1; }");
        assert_eq!(explain(&text).len(), 2);
    }

    #[test]
    fn scripted_walks() {
        use crate::game::{Direction, EgoQuery, Expr};
        // In two fragments, each with a handler of its own.
        let text = drawn(
            "walk_end(ego)",
            "ego.walk(east, ego.x() + 1); if ego.walk_blocked() { ego.stop(); }",
        ) + "room t { on walk_end(ego) { ego.walk(north, 8, 1 + 1); } } room east {}";
        let game = check_text(&text).unwrap();
        let room = game.rooms.iter().find(|room| room.name == "t").unwrap();
        let [first, second] = &room.on_walk_end[..] else {
            panic!("unexpected handlers: {:?}", room.on_walk_end);
        };
        // The end of the first is marked, as it may stop a walk.
        let [
            Stmt::Walk {
                direction: Direction::East,
                step: Expr::Int { digits, .. },
                ..
            },
            Stmt::If { branches, .. },
            Stmt::EndHandler { stops: true },
        ] = &first[..]
        else {
            panic!("unexpected statements: {first:?}");
        };
        assert_eq!(digits, "1");
        assert!(matches!(
            branches[0].condition,
            Expr::Ego {
                query: EgoQuery::WalkBlocked,
                ..
            }
        ));
        assert!(matches!(branches[0].body[..], [Stmt::Stop { .. }]));
        assert!(matches!(
            second[..],
            [Stmt::Walk {
                direction: Direction::North,
                ..
            }]
        ));
    }

    #[test]
    fn scripted_walk_errors() {
        let directions = "the directions are `north`, `south`, `east` and `west`";
        let set_up = "`on draw` runs before `ego` is set up for the room; use `on enter` instead";
        let arguments = "the direction, the distance in pixels, and optionally how many pixels to \
                         move at a time";
        for (event, body, message, at, note) in [
            (
                "enter",
                "ego.walk(up, 4);",
                "`ego.walk` takes a direction",
                "up",
                directions,
            ),
            (
                "enter",
                "ego.walk(west);",
                "`walk` takes 2 or 3 arguments but 1 was given",
                "ego.walk(west)",
                arguments,
            ),
            (
                "enter",
                "ego.walk(west, true);",
                "expected an integer, found a boolean",
                "true",
                "the distance `ego` walks is a number of pixels",
            ),
            (
                "enter",
                "ego.stop(1);",
                "`stop` takes 0 arguments but 1 was given",
                "ego.stop(1)",
                "it ends `ego`'s scripted walk and play",
            ),
            (
                "enter",
                "crab.walk(west, 4);",
                "`walk` can only be called on `ego`",
                "walk",
                "an unmanaged object walks with `OBJECT.walk_to(X, Y)`",
            ),
            (
                "draw",
                "ego.walk(west, 4);",
                "`ego.walk` cannot be used in `on draw`",
                "ego.walk(west, 4)",
                set_up,
            ),
            (
                "draw",
                "ego.stop();",
                "`ego.stop` cannot be used in `on draw`",
                "ego.stop()",
                set_up,
            ),
            (
                "enter",
                "if ego.stop() {}",
                "`stop` returns nothing, so it cannot be used as a value",
                "stop",
                "it is a statement, such as `ego.stop(...);`",
            ),
            (
                "enter",
                "ego.walk_blocked();",
                "`walk_blocked` returns a value, so it cannot be a statement",
                "walk_blocked",
                "use it in a condition, such as `if ego.walk_blocked() { ... }`",
            ),
            (
                "walk_end",
                "",
                "`on walk_end` needs the object whose walk ends",
                "walk_end",
                "write `on walk_end(ego)`",
            ),
            (
                "walk_end(1)",
                "",
                "`on walk_end` takes an object",
                "1",
                "write `on walk_end(ego)`, or the name of an unmanaged object",
            ),
            (
                "walk_end(ego) {} on walk_end(ego)",
                "",
                "room `t` has more than one `on walk_end(ego)` handler",
                "on walk_end",
                "first handler is here",
            ),
        ] {
            let text = drawn(event, body);
            let found = explain(&text);
            assert_eq!(found.len(), 1, "{event} {body}: {found:?}");
            let (found_message, found_at, notes) = &found[0];
            assert_eq!((found_message.as_str(), *found_at), (message, at), "{body}");
            assert_eq!(notes[0], note, "{body}");
        }
        // Not in an object's own declaration.
        let text = format!("{PLACES} managed object cup {{ on walk_end(ego) {{}} }}");
        assert_eq!(
            explain(&text)[0].0,
            "`on walk_end` is not supported in objects"
        );
    }

    #[test]
    fn plays() {
        use crate::game::Expr;
        let text = drawn(
            "play_end(ego)",
            "ego.play(4); ego.play(2 + 3, 2); if ego.has_loop(5) { ego.release_loop(); }",
        ) + "room t { on play_end(ego) { ego.move_to(r); } on walk_end(ego) { ego.stop(); } }";
        let game = check_text(&text).unwrap();
        let room = game.rooms.iter().find(|room| room.name == "t").unwrap();
        let [first, second] = &room.on_play_end[..] else {
            panic!("unexpected handlers: {:?}", room.on_play_end);
        };
        // The end of the first is marked, as it may end a play.
        let [
            Stmt::Play {
                time: Expr::Int { digits, .. },
                ..
            },
            Stmt::Play {
                number: Expr::Binary { .. },
                ..
            },
            Stmt::If { branches, .. },
            Stmt::EndHandler { stops: false },
        ] = &first[..]
        else {
            panic!("unexpected statements: {first:?}");
        };
        assert_eq!(digits, "1");
        assert!(matches!(branches[0].condition, Expr::HasLoop { .. }));
        assert!(matches!(branches[0].body[..], [Stmt::ReleaseLoop { .. }]));
        assert!(matches!(second[..], [Stmt::MoveEgo { .. }]));
        assert_eq!(room.on_walk_end.len(), 1);
    }

    #[test]
    fn play_errors() {
        let set_up = "`on draw` runs before `ego` is set up for the room; use `on enter` instead";
        let loops = "a loop of a view is named by its number, counting from 0";
        for (event, body, message, at, note) in [
            (
                "enter",
                "ego.play();",
                "`play` takes 1 or 2 arguments but 0 were given",
                "ego.play()",
                "the number of the loop, and optionally how long to show each cel",
            ),
            (
                "enter",
                "ego.play(true);",
                "expected an integer, found a boolean",
                "true",
                loops,
            ),
            (
                "enter",
                "ego.play(1, true);",
                "expected an integer, found a boolean",
                "true",
                "the time is how long each cel is shown",
            ),
            (
                "enter",
                "ego.release_loop(1);",
                "`release_loop` takes 0 arguments but 1 was given",
                "ego.release_loop(1)",
                "it shows the loop for the way `ego` faces again",
            ),
            (
                "enter",
                "crab.play(1);",
                "`play` can only be called on `ego`",
                "play",
                "other objects do not have it yet",
            ),
            (
                "enter",
                "if crab.has_loop(1) {}",
                "`has_loop` can only be called on `ego`",
                "has_loop",
                "other objects do not have it yet",
            ),
            (
                "enter",
                "if ego.has_loop() {}",
                "`has_loop` takes 1 argument but 0 were given",
                "ego.has_loop()",
                loops,
            ),
            (
                "enter",
                "if ego.has_loop(false) {}",
                "expected an integer, found a boolean",
                "false",
                loops,
            ),
            (
                "draw",
                "ego.play(1);",
                "`ego.play` cannot be used in `on draw`",
                "ego.play(1)",
                set_up,
            ),
            (
                "draw",
                "ego.release_loop();",
                "`ego.release_loop` cannot be used in `on draw`",
                "ego.release_loop()",
                set_up,
            ),
            (
                "enter",
                "if ego.play(1) {}",
                "`play` returns nothing, so it cannot be used as a value",
                "play",
                "it is a statement, such as `ego.play(...);`",
            ),
            (
                "enter",
                "ego.has_loop(1);",
                "`has_loop` returns a value, so it cannot be a statement",
                "has_loop",
                "use it in a condition, such as `if ego.has_loop(4) { ... }`",
            ),
            (
                "play_end",
                "",
                "`on play_end` needs the object whose play ends",
                "play_end",
                "write `on play_end(ego)`",
            ),
            (
                "play_end(crab)",
                "",
                "`on play_end` takes `ego`",
                "crab",
                "only `ego` can play a loop so far",
            ),
            (
                "play_end(ego) {} on play_end(ego)",
                "",
                "room `t` has more than one `on play_end(ego)` handler",
                "on play_end",
                "first handler is here",
            ),
        ] {
            let text = drawn(event, body);
            let found = explain(&text);
            assert_eq!(found.len(), 1, "{event} {body}: {found:?}");
            let (found_message, found_at, notes) = &found[0];
            assert_eq!((found_message.as_str(), *found_at), (message, at), "{body}");
            assert_eq!(notes[0], note, "{body}");
        }
        // Not in an object's own declaration.
        let text = format!("{PLACES} managed object cup {{ on play_end(ego) {{}} }}");
        assert_eq!(
            explain(&text)[0].0,
            "`on play_end` is not supported in objects"
        );
    }

    #[test]
    fn ego_must_be_drawn_to_be_controlled() {
        for (body, what) in [
            ("with ego.suspend_control {}", "`with ego.suspend_control`"),
            ("if ego.has_control() {}", "`ego.has_control`"),
            ("if ego.walk_blocked() {}", "`ego.walk_blocked`"),
            ("ego.walk(west, 4);", "`ego.walk`"),
            ("ego.play(1);", "`ego.play`"),
            ("ego.release_loop();", "`ego.release_loop`"),
            ("if ego.has_loop(1) {}", "`ego.has_loop`"),
            ("ego.stop();", "`ego.stop`"),
            ("if ego.is_facing(west) {}", "`ego.is_facing`"),
            ("var $x = ego.x();", "`ego.x`"),
        ] {
            let text = game("", &format!("on enter {{ {body} }}"));
            let found = explain(&text);
            assert_eq!(found.len(), 1, "{body}");
            assert_eq!(found[0].0, format!("{what} needs `ego` to have a `view`"));
        }
        // Without an `ego`, only that is reported.
        let text = "room r { on enter { with ego.suspend_control { var $x = ego.x(); } } }";
        let errors = check_text(text).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].message, "no `ego` object is declared");
    }

    /// Statements that need `ego` to have a view, each with its error.
    const NEED_A_VIEW: [(&str, &str); 13] = [
        (
            "with ego.suspend_control {}",
            "`with ego.suspend_control` needs `ego` to have a `view`",
        ),
        (
            "if ego.has_control() {}",
            "`ego.has_control` needs `ego` to have a `view`",
        ),
        (
            "if ego.walk_blocked() {}",
            "`ego.walk_blocked` needs `ego` to have a `view`",
        ),
        (
            "if ego.has_loop(1) {}",
            "`ego.has_loop` needs `ego` to have a `view`",
        ),
        (
            "if ego.is_facing(west) {}",
            "`ego.is_facing` needs `ego` to have a `view`",
        ),
        ("var $x = ego.x();", "`ego.x` needs `ego` to have a `view`"),
        ("var $y = ego.y();", "`ego.y` needs `ego` to have a `view`"),
        (
            "ego.walk(west, 4);",
            "`ego.walk` needs `ego` to have a `view`",
        ),
        ("ego.play(1);", "`ego.play` needs `ego` to have a `view`"),
        (
            "ego.release_loop();",
            "`ego.release_loop` needs `ego` to have a `view`",
        ),
        ("ego.stop();", "`ego.stop` needs `ego` to have a `view`"),
        (
            "ego.set_view(v);",
            "`ego.set_view` needs `ego` to have a `view`",
        ),
        (
            "ego.move_to(r, 5, 150);",
            "`ego` has no `view`, so it cannot be given a position",
        ),
    ];

    /// A game with `items`, whose `ego` has a view if `drawn`.
    fn view_game(drawn: bool, items: &str) -> String {
        let view = if drawn {
            "view = v; x = 10; y = 150;"
        } else {
            ""
        };
        format!(
            "view v {{ file = \"v.agv\"; }} object ego {{ location = r; {view} }} room r {{}} \
             object shell {{ view = v; location = r; x = 10; y = 150; }} verb use {{ grammar = \"use <object>\"; default {{}} }} {items}"
        )
    }

    #[test]
    fn a_trait_by_itself_does_not_need_ego_to_have_a_view() {
        for (body, message) in NEED_A_VIEW {
            for member in ["method m()", "on use", "on take", "on drop"] {
                let decl = format!("trait T {{ {member} {{ {body} }} }} trait N : T {{}}");
                for drawn in [false, true] {
                    // No object has it.
                    let text = view_game(drawn, &decl);
                    let found = explain(&text);
                    assert_eq!(found, [], "{body} in {member}");
                    // Objects have it, also through another trait. The error
                    // is reported once, for the first of them.
                    let one = "object one : T { words = \"one\"; name = \"one\"; }";
                    let two = "object two : N { words = \"two\"; name = \"two\"; }";
                    for (objects, first) in [
                        (one.to_string(), "one"),
                        (two.to_string(), "two"),
                        (format!("{one} {two}"), "one"),
                    ] {
                        let text = view_game(drawn, &format!("{decl} {objects}"));
                        let found = explain(&text);
                        if drawn {
                            assert_eq!(found, [], "{body} in {member}");
                            continue;
                        }
                        assert_eq!(found.len(), 1, "{body} in {member}: {found:?}");
                        let (error, at, notes) = &found[0];
                        assert_eq!(error, message, "{member}");
                        assert!(body.contains(at), "{body}: {at}");
                        let note = format!("this is for object `{first}`, which has trait `T`");
                        assert_eq!(notes.last(), Some(&note), "{body} in {member}");
                    }
                }
            }
        }
    }

    #[test]
    fn what_an_object_replaces_does_not_need_ego_to_have_a_view() {
        let decl = "trait T { method m() { ego.stop(); } on use { ego.stop(); } }";
        let replaced = "method m() {} on use {}";
        let object = |members: &str| {
            let items = format!("{decl} object a : T {{ words = \"box\"; {members} }}");
            explain(&view_game(false, &items)).len()
        };
        assert_eq!(object(""), 2);
        assert_eq!(object(replaced), 0);
        // It still can call what the trait supplies.
        assert_eq!(object("method m() { T::m(); } on use {}"), 1);
    }

    #[test]
    fn an_error_for_ego_without_a_view_is_reported_once_for_an_object() {
        // Wherever its method is called.
        let items = "trait T { method m() { ego.stop(); } } object a : T {} \
                     object b { words = \"tin\"; on use { a.m(); a.m(); } } \
                     room s { on enter { a.m(); } }";
        let text = view_game(false, items);
        let found = explain(&text);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn only_a_trait_can_wait_for_ego_to_have_a_view() {
        for (body, message) in NEED_A_VIEW {
            // After a trait, which must not change what comes next.
            for items in [
                format!(
                    "trait T {{ method m() {{ {body} }} on use {{ {body} }} }} \
                         object a {{ method m() {{ {body} }} }}"
                ),
                format!(
                    "trait T {{ on use {{ {body} }} }} \
                         object a {{ words = \"box\"; on use {{ {body} }} }}"
                ),
                format!(
                    "trait T {{ method m() {{ {body} }} }} room s {{ on key(F2) {{ {body} }} }}"
                ),
                format!(
                    "trait T {{ method m() {{ {body} }} }} \
                         verb go {{ grammar = \"go\"; default {{ {body} }} }}"
                ),
            ] {
                let text = view_game(false, &items);
                let found = explain(&text);
                assert_eq!(found.len(), 1, "{items}: {found:?}");
                assert_eq!(found[0].0, message, "{items}");
            }
        }
    }

    #[test]
    fn everything_else_in_a_trait_is_checked_by_itself() {
        for (body, message) in [
            ("ego.stop(1);", "`stop` takes 0 arguments but 1 was given"),
            (
                "ego.move_to(nowhere, 5, 150);",
                "cannot find room `nowhere`",
            ),
            ("ego.move_to(r, true, 150);", ""),
            ("ego.set_view(nothing);", "cannot find view `nothing`"),
            ("if ego.is_facing(up) {}", ""),
            ("ego.jump();", ""),
        ] {
            for member in ["method m()", "on use"] {
                let items = format!("trait T {{ {member} {{ {body} }} }}");
                let text = view_game(false, &items);
                let found = explain(&text);
                assert_eq!(found.len(), 1, "{body}: {found:?}");
                assert!(found[0].0.contains(message), "{body}: {found:?}");
                // Not again for an object that has it.
                let items = format!("{items} object box : T {{ words = \"box\"; }}");
                assert_eq!(explain(&view_game(true, &items)).len(), 1, "{body}");
            }
        }
    }

    #[test]
    fn set_view_errors() {
        let explained = |body: &str| -> Vec<(String, String)> {
            let text = format!("{PLACES}room r {{ on enter {{ {body} }} }}");
            explain(&text)
                .into_iter()
                .map(|(message, at, _)| (message, at.to_string()))
                .collect()
        };
        let one = |message: &str, at: &str| vec![(message.to_string(), at.to_string())];
        let cases = [
            (
                "crab.set_view(v);",
                "`set_view` can only be called on `ego`",
                "set_view",
            ),
            (
                "shell.set_view(v);",
                "`set_view` can only be called on `ego`",
                "set_view",
            ),
            (
                "ego.set_view();",
                "`set_view` takes 1 argument but 0 were given",
                "ego.set_view()",
            ),
            (
                "ego.set_view(v, v);",
                "`set_view` takes 1 argument but 2 were given",
                "ego.set_view(v, v)",
            ),
            ("ego.set_view(p);", "`set_view` must name a view", "p"),
            (
                "ego.set_view(\"v\");",
                "`set_view` must name a view",
                "\"v\"",
            ),
            (
                "ego.set_view(nothing);",
                "cannot find view `nothing`",
                "nothing",
            ),
            (
                "if ego.set_view(v) {}",
                "`set_view` returns nothing, so it cannot be used as a value",
                "set_view",
            ),
        ];
        for (body, message, at) in cases {
            assert_eq!(explained(body), one(message, at), "{body}");
        }
        // `ego` needs a view of its own to start with.
        let text = "object ego { location = r; }\nview v { file = \"v.agv\"; }\n\
                    room r { on enter { ego.set_view(v); } }";
        assert_eq!(
            explain(text)
                .into_iter()
                .map(|(message, at, _)| (message, at))
                .collect::<Vec<_>>(),
            [(
                "`ego.set_view` needs `ego` to have a `view`".to_string(),
                "ego.set_view(v)"
            )]
        );
    }

    #[test]
    fn ego_moves() {
        use crate::game::Expr;
        let text = format!(
            "{PLACES}area a {{ on key(F2) {{ ego.move_to(r); }} room t {{ on key(F3) {{ \
             ego.move_to(t, 3 + 4, 60); }} }} }}\n\
             object pearl {{ name = \"a pearl\"; words = \"pearl\"; on take {{ default(); ego.move_to(s); }} \
             on drop {{ ego.move_to(later); }} }}\n\
             room later {{}}"
        );
        let game = check_text(&text).unwrap();
        let room = |name: &str| {
            game.rooms
                .iter()
                .position(|room| room.name == name)
                .unwrap()
        };
        let moved = |stmt: &Stmt| match stmt {
            Stmt::MoveEgo { room, position, .. } => (*room, position.clone()),
            other => panic!("not a move: {other:?}"),
        };
        let area = &game.areas[0];
        assert_eq!(moved(&area.on_key[0].body[0]), (room("r"), None));
        let (to, position) = moved(&game.rooms[room("t")].on_key[0].body[0]);
        assert_eq!(to, room("t"));
        assert!(matches!(
            position,
            Some((Expr::Binary { .. }, Expr::Int { ref digits, .. })) if digits == "60"
        ));
        let pearl = game.managed.iter().position(|o| o.name == "pearl").unwrap();
        // The moves end the handlers, but what comes before still runs.
        assert!(matches!(
            game.managed[pearl].on_take.as_ref().unwrap()[0],
            Stmt::Default { .. }
        ));
        assert_eq!(
            moved(&game.managed[pearl].on_take.as_ref().unwrap()[1]),
            (room("s"), None)
        );
        assert_eq!(
            moved(&game.managed[pearl].on_drop.as_ref().unwrap()[0]),
            (room("later"), None)
        );
    }

    #[test]
    fn ego_move_errors() {
        let explained = |handler: &str, body: &str| -> Vec<(String, String, Vec<String>)> {
            let text = format!("{PLACES}area a {{ room t {{ {handler} {{ {body} }} }} }}");
            explain(&text)
                .into_iter()
                .map(|(message, at, notes)| (message, at.to_string(), notes))
                .collect()
        };
        let messages = |handler: &str, body: &str| -> Vec<(String, String)> {
            explained(handler, body)
                .into_iter()
                .map(|(message, at, _)| (message, at))
                .collect()
        };
        let one = |message: &str, at: &str| vec![(message.to_string(), at.to_string())];
        // Only handlers that run as the player acts can move `ego`.
        for handler in ["on enter", "on draw"] {
            let event = &handler[3..];
            assert_eq!(
                explained(handler, "ego.move_to(r);"),
                [(
                    format!("`ego.move_to` cannot be used in `on {event}`"),
                    "ego.move_to(r)".to_string(),
                    vec![
                        "`on draw`, `on enter` and `on exit` run as rooms change, so they \
                         cannot move `ego` to a room"
                            .to_string(),
                        "`ego.move_to` can be used in `on key`, `on walk_end`, `on play_end`, \
                         `on touch`, `on take`, `on drop`, and for verbs"
                            .to_string()
                    ]
                )],
                "{handler}"
            );
        }
        let in_exit = format!("{PLACES}area a {{ on exit {{ ego.move_to(r); }} room t {{}} }}");
        assert_eq!(
            explain(&in_exit)[0].0,
            "`ego.move_to` cannot be used in `on exit`"
        );
        let key = "on key(F2)";
        let cases = [
            (
                "ego.move_to();",
                "`move_to` takes 1 or 3 arguments but 0 were given",
                "ego.move_to()",
            ),
            (
                "ego.move_to(r, 1);",
                "`move_to` takes 1 or 3 arguments but 2 were given",
                "ego.move_to(r, 1)",
            ),
            ("ego.move_to(ego);", "`ego.move_to` must name a room", "ego"),
            (
                "ego.move_to(shell);",
                "`ego.move_to` must name a room",
                "shell",
            ),
            ("ego.move_to(v);", "`ego.move_to` must name a room", "v"),
            ("ego.move_to(3);", "`ego.move_to` must name a room", "3"),
            (
                "ego.move_to(nowhere);",
                "cannot find room `nowhere`",
                "nowhere",
            ),
            (
                "ego.move_to(r, 1, true);",
                "expected an integer, found a boolean",
                "true",
            ),
        ];
        for (body, message, at) in cases {
            assert_eq!(messages(key, body), one(message, at), "{body}");
        }
        // A position needs `ego` to be drawn.
        let text = "object ego { location = r; } room r { on key(F2) { ego.move_to(r, 1, 2); } }";
        assert_eq!(
            explain(text),
            [(
                "`ego` has no `view`, so it cannot be given a position".to_string(),
                "1, 2",
                vec!["only an `ego` with a `view` is drawn, so only it has a position".to_string()]
            )]
        );
        let text = "object ego { location = r; } room r { on key(F2) { ego.move_to(r); } }";
        assert!(check_text(text).is_ok());
    }

    #[test]
    fn location_method_errors() {
        let explained = |body: &str| -> Vec<(String, String)> {
            let text = format!("{PLACES}room r {{ on enter {{ {body} }} }}");
            explain(&text)
                .into_iter()
                .map(|(message, at, _)| (message, at.to_string()))
                .collect()
        };
        let one = |message: &str, at: &str| vec![(message.to_string(), at.to_string())];
        let cases = [
            // Receivers.
            ("ego.remove();", "`remove` cannot be called on `ego`", "ego"),
            (
                "if ego.is_in(r) {}",
                "`is_in` cannot be called on `ego`",
                "ego",
            ),
            (
                "crab.move_to(r);",
                "`move_to` can only be called on a managed object",
                "crab",
            ),
            (
                "crab.remove();",
                "`remove` can only be called on a managed object",
                "crab",
            ),
            (
                "if crab.is_nowhere() {}",
                "`is_nowhere` can only be called on a managed object",
                "crab",
            ),
            (
                "r.remove();",
                "a method can only be called on an object",
                "r",
            ),
            ("nobody.remove();", "cannot find object `nobody`", "nobody"),
            // Arguments.
            ("shell.move_to(v);", "`move_to` takes a room or `ego`", "v"),
            (
                "shell.move_to(rock);",
                "`move_to` takes a room or `ego`",
                "rock",
            ),
            ("shell.move_to(3);", "`move_to` takes a room or `ego`", "3"),
            (
                "shell.move_to(nowhere);",
                "cannot find room `nowhere`",
                "nowhere",
            ),
            ("if shell.is_in(p) {}", "`is_in` takes a room or `ego`", "p"),
            (
                "shell.move_to();",
                "`move_to` takes 1 or 3 arguments but 0 were given",
                "shell.move_to()",
            ),
            (
                "shell.remove(r);",
                "`remove` takes 0 arguments but 1 was given",
                "shell.remove(r)",
            ),
            (
                "if shell.is_in() {}",
                "`is_in` takes 1 argument but 0 were given",
                "shell.is_in()",
            ),
            (
                "if shell.is_nowhere(r) {}",
                "`is_nowhere` takes 0 arguments but 1 was given",
                "shell.is_nowhere(r)",
            ),
            // Positions.
            (
                "shell.move_to(r, 1, 2);",
                "object `shell` has no `view`, so it cannot be given a position",
                "1, 2",
            ),
            (
                "lamp.move_to(r);",
                "object `lamp` may not have a position yet, so `move_to` needs one",
                "lamp.move_to(r)",
            ),
            (
                "gem.move_to(ego, 1, 2);",
                "only a move to a room can give a position",
                "1, 2",
            ),
            (
                "boat.move_to(r, 1, true);",
                "expected an integer, found a boolean",
                "true",
            ),
            (
                "boat.move_to(r, 1);",
                "`move_to` takes 1 or 3 arguments but 2 were given",
                "boat.move_to(r, 1)",
            ),
            (
                "rock.move_to(ego);",
                "object `rock` cannot be carried, as it has no `name`",
                "ego",
            ),
            // `ego.has`.
            (
                "if ego.has(crab) {}",
                "`ego.has` can only test a managed object",
                "crab",
            ),
            (
                "if ego.has(ego) {}",
                "`ego.has` cannot test `ego` itself",
                "ego",
            ),
            ("if ego.has(r) {}", "`ego.has` takes an object", "r"),
            (
                "if ego.has(\"shell\") {}",
                "`ego.has` takes an object",
                "\"shell\"",
            ),
            (
                "if ego.has() {}",
                "`has` takes 1 argument but 0 were given",
                "ego.has()",
            ),
            (
                "if shell.has(rock) {}",
                "`has` can only be called on `ego`",
                "shell",
            ),
            // Statements and values.
            (
                "shell.is_in(r);",
                "`is_in` returns a value, so it cannot be a statement",
                "is_in",
            ),
            (
                "ego.has(shell);",
                "`has` returns a value, so it cannot be a statement",
                "has",
            ),
            (
                "var $x = shell.remove();",
                "`remove` returns nothing, so it cannot be used as a value",
                "remove",
            ),
            (
                "if crab.show(1, 2) {}",
                "`show` returns nothing, so it cannot be used as a value",
                "show",
            ),
            ("if shell.wave() {}", "cannot find method `wave`", "wave"),
            (
                "var $n = 1 + shell.is_nowhere();",
                "expected an integer, found a boolean",
                "shell.is_nowhere()",
            ),
        ];
        for (body, message, at) in cases {
            assert_eq!(explained(body), one(message, at), "{body}");
        }
        // Moving a portable object to `ego` is fine; testing whether a
        // non-portable one is carried is too, though it never is.
        // A placed object can move with or without a new position, and
        // one with a view that may have none, with one.
        let fine = "shell.move_to(ego); if ego.has(rock) || rock.is_in(ego) {} \
                    boat.move_to(s); boat.move_to(r, 1, 2 + 3); lamp.move_to(s, 4, 5); \
                    gem.move_to(ego);";
        assert!(check_text(&format!("{PLACES}room r {{ on enter {{ {fine} }} }}")).is_ok());
        // The carry error says why.
        let text = format!("{PLACES}room r {{ on enter {{ rock.move_to(ego); }} }}");
        assert_eq!(
            explain(&text)[0].2,
            [
                "declared here",
                "only an object with a `name`, the name the inventory shows, can be carried"
            ]
        );
    }

    #[test]
    fn object_classification_errors() {
        let explained = |objects: &str| {
            explain(&format!(
                "{EGO}room r {{}} view v {{ file = \"v.agv\"; }} {objects}"
            ))
            .into_iter()
            .map(|(message, at, notes)| (message, at.to_string(), notes))
            .collect::<Vec<_>>()
        };
        let owned = |notes: &[&str]| notes.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let decides = "an object's first declaration decides whether it is managed";
        assert_eq!(
            explained("object crab {} unmanaged object crab {}"),
            [(
                "object `crab` is managed, so it cannot be declared `unmanaged`".to_string(),
                "unmanaged".to_string(),
                owned(&["first declared here, without `unmanaged`", decides])
            )]
        );
        assert_eq!(
            explained("unmanaged object crab { view = v; } object crab {} managed object crab {}"),
            [(
                "object `crab` is unmanaged, so it cannot be declared `managed`".to_string(),
                "managed".to_string(),
                owned(&["first declared `unmanaged` here", decides])
            )]
        );
        assert_eq!(
            explained("managed object ego {} unmanaged object ego {}"),
            [
                (
                    "`ego` cannot be declared `managed`".to_string(),
                    "managed".to_string(),
                    owned(&["`ego` is the player, and is neither managed nor unmanaged"])
                ),
                (
                    "`ego` cannot be declared `unmanaged`".to_string(),
                    "unmanaged".to_string(),
                    owned(&["`ego` is the player, and is neither managed nor unmanaged"])
                ),
            ]
        );
        // A managed object's view is used, so it is not reported unused.
        let text =
            format!("{EGO}room r {{}} view v {{ file = \"v.agv\"; }} object crab {{ view = v; }}");
        assert!(check_text(&text).is_ok());
    }

    #[test]
    fn on_draw_and_picture_assignments() {
        let text = format!(
            "{EGO}picture p {{ file = \"p.agp\"; }} picture q {{ file = \"p.agp\"; }}
             area a {{
                 on enter {{ picture = q; }}
                 on exit {{ picture = p; }}
                 room r {{ on draw {{ if true {{ picture = q; }} }} on enter {{ picture = p; }} }}
             }}"
        );
        // `q` is only assigned, so it is used: there is no warning.
        let game = check_text(&text).unwrap();
        assert!(game.pictures.iter().all(|picture| picture.used));
        let room = &game.rooms[0];
        assert_eq!(room.picture, None);
        let [Stmt::If { branches, .. }] = &room.on_draw[..] else {
            panic!("expected an `if` in `on draw`");
        };
        assert!(matches!(
            branches[0].body[..],
            [Stmt::Picture { picture: 1, .. }]
        ));
        assert!(matches!(
            room.on_enter[..],
            [Stmt::Picture { picture: 0, .. }]
        ));
        assert!(matches!(
            game.areas[0].on_enter[..],
            [Stmt::Picture { picture: 1, .. }]
        ));
        assert!(matches!(
            game.areas[0].on_exit[..],
            [Stmt::Picture { picture: 0, .. }]
        ));
    }

    #[test]
    fn on_draw_and_picture_assignment_errors() {
        let explained = |room: &str| -> Vec<(String, String, Vec<String>)> {
            let text = with_objects("picture p { file = \"p.agp\"; }", room);
            explain(&text)
                .into_iter()
                .map(|(message, at, notes)| (message, at.to_string(), notes))
                .collect()
        };
        let one = |room: &str| {
            let mut errors = explained(room);
            assert_eq!(errors.len(), 1, "{errors:?}");
            let (message, at, _) = errors.remove(0);
            (message, at)
        };
        let pair = |message: &str, at: &str| (message.to_string(), at.to_string());
        assert_eq!(
            one("picture = p; on draw {} on draw {}"),
            pair("room `r` has more than one `on draw` handler", "on draw")
        );
        assert_eq!(
            one("picture = p; on draw { print(\"hi\"); }"),
            pair("`print` cannot be used in `on draw`", "print")
        );
        assert_eq!(
            one("picture = p; on draw { quit(); }"),
            pair("`quit` cannot be used in `on draw`", "quit")
        );
        let errors = explained("picture = p; on draw { if true { crab.show(1, 2); } }");
        assert_eq!(errors[0].0, "`show` cannot be used in `on draw`");
        assert_eq!(errors[0].1, "show");
        assert_eq!(
            errors[0].2,
            [
                "`on draw` prepares the room before it is shown, so it cannot show anything",
                "show objects in `on enter`, which shows them before any message",
            ]
        );
        assert_eq!(
            one("picture = p; on enter { view = p; }"),
            pair("property `view` cannot be assigned in a handler", "view")
        );
        assert_eq!(
            one("picture = p; on enter { picture = r; }"),
            pair("`picture` must name a picture", "r")
        );
        assert_eq!(
            one("picture = p; on enter { picture = nowhere; }"),
            pair("cannot find picture `nowhere`", "nowhere")
        );
        assert_eq!(
            one("picture = p; on leave {}"),
            pair("unknown event or verb `leave`", "leave")
        );
        // Areas have no `on draw`.
        let text = format!(
            "{EGO}picture p {{ file = \"p.agp\"; }} area a {{ on draw {{}} room r {{ picture = p; }} }}"
        );
        let errors = explain(&text);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, "`on draw` is not supported in areas");
        assert_eq!(errors[0].1, "on draw");
    }

    #[test]
    fn method_errors() {
        let explained = |room: &str| -> Vec<(String, String)> {
            let text = with_objects("", room);
            explain(&text)
                .into_iter()
                .map(|(message, at, _)| (message, at.to_string()))
                .collect()
        };
        let one = |message: &str, at: &str| vec![(message.to_string(), at.to_string())];
        assert_eq!(
            explained("on enter { crab.wave(); }"),
            one("cannot find method `wave`", "wave")
        );
        assert_eq!(
            explained("on enter { ego.show(1, 2); }"),
            one("`show` cannot be called on `ego`", "ego")
        );
        assert_eq!(
            explained("on enter { r.show(1, 2); }"),
            one("a method can only be called on an object", "r")
        );
        assert_eq!(
            explained("on enter { v.show(1, 2); }"),
            one("a method can only be called on an object", "v")
        );
        assert_eq!(
            explained("on enter { nobody.show(1, 2); }"),
            one("cannot find object `nobody`", "nobody")
        );
        // Only unmanaged objects are shown, and the error suggests one.
        let text = game(
            "view v { file = \"v.agv\"; } object key {}",
            "on enter { key.show(1, 2); }",
        );
        assert_eq!(
            explain(&text),
            [(
                "`show` can only be called on an unmanaged object".to_string(),
                "key",
                vec![
                    "declared here".to_string(),
                    "objects are managed unless declared otherwise; a decorative object that \
                     `show` displays is declared `unmanaged object key`"
                        .to_string()
                ]
            )]
        );
        assert_eq!(
            explained("on enter { crab.show(1); }"),
            one("`show` takes 2 arguments but 1 was given", "crab.show(1)")
        );
        assert_eq!(
            explained("on enter { crab.show(true, $nope); }"),
            [
                (
                    "expected an integer, found a boolean".to_string(),
                    "true".to_string()
                ),
                (
                    "cannot find variable `$nope`".to_string(),
                    "$nope".to_string()
                ),
            ]
        );
        // An object whose declaration has an error is not reported again
        // where it is shown.
        let text = game(
            "view v { file = \"v.agv\"; } unmanaged object crab { }",
            "on enter { crab.show(1, 2); }",
        );
        assert_eq!(messages(&text), ["object `crab` has no `view`"]);
    }

    #[test]
    fn type_errors() {
        let handler = |body: &str| {
            game(
                "var $n = 1; var $b = true;",
                &format!("on enter {{ {body} }}"),
            )
        };
        let cases = [
            (
                "$n = true;",
                "expected an integer, found a boolean",
                "true",
                "`$n` is an integer",
            ),
            (
                "$b = 1 + 1;",
                "expected a boolean, found an integer",
                "1 + 1",
                "`$b` is a boolean",
            ),
            (
                "$n = $n + $b;",
                "expected an integer, found a boolean",
                "$b",
                "`+` takes integers",
            ),
            (
                "$n = $b * 2;",
                "expected an integer, found a boolean",
                "$b",
                "`*` takes integers",
            ),
            (
                "$b = $b < 2;",
                "expected an integer, found a boolean",
                "$b",
                "`<` takes integers",
            ),
            (
                "$b = !$n;",
                "expected a boolean, found an integer",
                "$n",
                "`!` takes a boolean",
            ),
            (
                "$b = $n && $b;",
                "expected a boolean, found an integer",
                "$n",
                "`&&` takes booleans",
            ),
            (
                "$b = $b || (1);",
                "expected a boolean, found an integer",
                "(1)",
                "`||` takes booleans",
            ),
            (
                "$b = $n == $b;",
                "`==` cannot compare an integer with a boolean",
                "==",
                "both sides of a comparison must have the same type",
            ),
            (
                "$b = $b != 0;",
                "`!=` cannot compare a boolean with an integer",
                "!=",
                "both sides of a comparison must have the same type",
            ),
            // Comparisons do not chain.
            (
                "$b = 1 < $n < 3;",
                "expected an integer, found a boolean",
                "1 < $n",
                "`<` takes integers",
            ),
            (
                "$b += true;",
                "`+=` takes integers, but `$b` is a boolean",
                "+=",
                "declared here",
            ),
            (
                "if $n {}",
                "expected a boolean, found an integer",
                "$n",
                "an `if` condition must be a boolean; to test an integer, compare it, as in `$count != 0`",
            ),
            (
                "if $b {} else if 1 + 2 {}",
                "expected a boolean, found an integer",
                "1 + 2",
                "an `if` condition must be a boolean; to test an integer, compare it, as in `$count != 0`",
            ),
            (
                "$n = \"x\";",
                "expected an integer or a boolean, found a string literal",
                "\"x\"",
                "strings can only be printed so far",
            ),
            (
                "$n = r;",
                "`r` is not a value",
                "r",
                "values are integers, `true`, `false` and variables, whose names start with `$`",
            ),
        ];
        for (body, message, at, note) in cases {
            let text = handler(body);
            assert_eq!(
                explain(&text),
                [(message.to_string(), at, vec![note.to_string()])],
                "{body}"
            );
        }
        // Equality works on both types, and errors in conditions and
        // bodies are all reported.
        check_text(&handler("$b = $n == 1 && $b != false; if $b == true {}")).unwrap();
        let errors = messages(&handler(
            "if 1 { $n = true; } else if 2 { $b = 3; } else { $n = false; }",
        ));
        assert_eq!(errors.len(), 5, "{errors:?}");
        // An invalid initializer is reported once, not at each use.
        assert_eq!(
            messages(&game(
                "var $a = 1 + true;",
                "on enter { $a = 2; $a = true; }"
            )),
            ["expected an integer, found a boolean"]
        );
        assert_eq!(
            messages("object ego { location = $r; } room r {}"),
            ["`location` must name a room"]
        );
    }

    #[test]
    fn reopened_declarations_are_merged() {
        use crate::game::Var::{Area, Global, Local, Room};
        // One area and one room, with the second fragment's handler using
        // the first's binding.
        let game = check_text(&world(
            "area island { var $fishing = 0; room r { picture = p; } } \
             area island { room r { on enter { $fishing += 1; } } room harbor {} } \
             picture p { file = \"p.agp\"; }",
        ))
        .unwrap();
        assert_eq!(game.areas.len(), 1);
        assert_eq!(game.areas[0].bindings.len(), 1);
        let rooms: Vec<(&str, Option<usize>)> = game
            .rooms
            .iter()
            .map(|room| (room.name.as_str(), room.area))
            .collect();
        assert_eq!(rooms, [("r", Some(0)), ("harbor", Some(0))]);
        assert_eq!(game.rooms[0].picture, Some(0));
        assert_eq!(var_uses(&game.rooms[0].on_enter), [Area(0, 0)]);

        // Bindings are visible after their declarations, in declaration
        // order across fragments: the first handler sees the global, the
        // second the area's binding.
        let game = check_text(&world(
            "var $count = 10; var $seen = 0; \
             area island { room r { on enter { $seen = $count; } } } \
             area island { var $count = 20; room r { on enter { $seen = $count; } } }",
        ))
        .unwrap();
        let [Stmt::Block { body: first }, Stmt::Block { body: second }] =
            &game.rooms[0].on_enter[..]
        else {
            panic!("unexpected statements: {:?}", game.rooms[0].on_enter);
        };
        assert_eq!(var_uses(first), [Global(0), Global(1)]);
        assert_eq!(var_uses(second), [Area(0, 0), Global(1)]);

        // A room's bindings from every fragment are initialized in order,
        // before its handlers, which each have their own locals.
        let game = check_text(&world(
            "room r { var $visits = 0; on enter { var $n = 1; $visits += $n; } } \
             room r { let $initial = $visits; on enter { var $n = $initial; } }",
        ))
        .unwrap();
        let room = &game.rooms[0];
        let bindings: Vec<&str> = room.bindings.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(bindings, ["$visits", "$initial"]);
        assert_eq!(
            var_uses(&[Stmt::Declare {
                local: 0,
                value: room.bindings[1].value.clone()
            }]),
            [Room(0)]
        );
        let locals: Vec<&str> = room.locals.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(locals, ["$n", "$n"]);
        assert_eq!(var_uses(&room.on_enter), [Local(0), Room(0), Room(1)]);

        // A single handler is not wrapped in a block.
        let game = check_text(&world(
            "room r { on enter { quit(); } } room r { on draw { picture = p; } } \
             picture p { file = \"p.agp\"; }",
        ))
        .unwrap();
        assert!(matches!(game.rooms[0].on_enter[..], [Stmt::Quit { .. }]));
        assert!(matches!(game.rooms[0].on_draw[..], [Stmt::Picture { .. }]));

        // Areas' handlers are additive too.
        let game = check_text(&world(
            "area island { on exit { quit(); } room r {} } \
             area island { on exit { quit(); } on enter { quit(); } }",
        ))
        .unwrap();
        assert_eq!(game.areas[0].on_exit.len(), 2);
        assert!(matches!(game.areas[0].on_enter[..], [Stmt::Quit { .. }]));

        // Objects' properties come from all of their fragments, and the
        // required ones are checked on the merged object.
        let game = check_text(
            "object ego { location = r; view = v; x = 10; } room r {} \
             unmanaged object crab {} object ego { y = 120; } object crab { view = v; } \
             view v { file = \"v.agv\"; }",
        )
        .unwrap();
        assert_eq!(game.objects.len(), 1);
        assert_eq!(game.objects[0].view, 0);
        let position = game.ego_position.unwrap();
        assert_eq!(
            (position.x.digits.as_str(), position.y.digits.as_str()),
            ("10", "120")
        );
    }

    #[test]
    fn reopening_errors() {
        fn error<'a>(message: &str, at: &'a str, notes: &[&str]) -> (String, &'a str, Vec<String>) {
            (
                message.to_string(),
                at,
                notes.iter().map(|n| n.to_string()).collect(),
            )
        }
        // A property may be set in one fragment only.
        let text = world(
            "room r { picture = p; north = r; } room r { picture = p; } \
             picture p { file = \"p.agp\"; }",
        );
        assert_eq!(
            explain(&text),
            [error(
                "`picture` is set more than once",
                "picture",
                &["first set here"]
            )]
        );
        let text = "object ego { location = r; } object ego { location = r; } room r {}";
        assert_eq!(
            explain(text),
            [error(
                "`location` is set more than once",
                "location",
                &["first set here"]
            )]
        );
        // Same-scope redeclarations across fragments.
        let text = world(
            "var $a = 0; area island { var $b = 0; room r { var $c = 0; } } \
             area island { var $b = 1; room r { var $c = 1; var $a = 1; } }",
        );
        let errors: Vec<(String, &str)> = explain(&text)
            .into_iter()
            .map(|(message, at, _)| (message, at))
            .collect();
        assert_eq!(
            errors,
            [
                ("`$b` is declared more than once".to_string(), "$b"),
                ("`$c` is declared more than once".to_string(), "$c"),
            ]
        );
        // Bindings are not hoisted: a handler in an earlier fragment cannot
        // see a binding of a later one.
        let text = world(
            "area island { room r { on enter { $fishing += 1; } } } \
             area island { var $fishing = 0; }",
        );
        assert_eq!(
            explain(&text),
            [error(
                "cannot find variable `$fishing`",
                "$fishing",
                &[
                    "`$fishing` is declared later, here",
                    "a variable can only be used after its declaration"
                ]
            )]
        );
        // One handler for each event in each fragment.
        let text = world("room r { on enter {} } room r { on enter {} on enter {} }");
        assert_eq!(
            explain(&text),
            [error(
                "room `r` has more than one `on enter` handler",
                "on enter",
                &["first handler is here", ONE_HANDLER_NOTE]
            )]
        );
        // A fragment in another area.
        let text = world("room r {} area island { room r {} }");
        assert_eq!(
            explain(&text),
            [error(
                "room `r` is reopened in area `island`",
                "r",
                &[
                    "first declared at the top level here",
                    "all of a room's fragments must be at the top level, or all directly in the \
                     same area"
                ]
            )]
        );
        let text = world("area island { area caves { room r {} } area caves {} } area caves {}");
        assert_eq!(
            explain(&text),
            [error(
                "area `caves` is reopened at the top level",
                "caves",
                &[
                    "first declared in area `island` here",
                    "all of an area's fragments must be at the top level, or all directly in \
                     the same area"
                ]
            )]
        );
        // Merged objects still need their required properties.
        let text = "object ego { view = v; x = 10; } object ego { y = 120; } room r {} \
                    view v { file = \"v.agv\"; }";
        assert_eq!(
            explain(text),
            [error(
                "`ego` has no `location`",
                "ego",
                &["the game starts in the room named by `ego`'s `location` property"]
            )]
        );
        // Declaring one name as two kinds is still an error.
        let text = world("room r {} area r { room s {} }");
        assert_eq!(
            explain(&text),
            [error(
                "`r` is declared more than once",
                "r",
                &["first declared here"]
            )]
        );
    }

    #[test]
    fn collects_multiple_errors() {
        assert_eq!(
            messages("unmanaged object key {} room r { on exit { f(); } on enter { g(); } }"),
            [
                "object `key` has no `view`",
                "no `ego` object is declared",
                "unknown event or verb `exit`",
                "cannot find function `g`",
            ]
        );
    }

    #[test]
    fn key_handlers() {
        let game = check_text(&world(
            "area island { var $n = 0; on key(F8) { $n += 1; } \
                 room r { var $m = 0; on key(F6) { $m += $n; } on key(F2) { print(\"r\"); } } \
                 room r { on key(F6) { $m -= 1; } } }",
        ))
        .unwrap();
        let [area] = game.areas.as_slice() else {
            panic!("expected one area");
        };
        let keys = |handlers: &[KeyHandler]| {
            handlers
                .iter()
                .map(|handler| handler.key.name())
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&area.on_key), ["F8"]);
        assert!(matches!(area.on_key[0].body[..], [Stmt::Assign { .. }]));
        let room = &game.rooms[0];
        // In ascending key order, whatever the order they are declared in.
        assert_eq!(keys(&room.on_key), ["F2", "F6"]);
        assert!(matches!(room.on_key[0].body[..], [Stmt::Print { .. }]));
        // Each fragment's handler for a key runs, in order, in a block of
        // its own.
        assert!(matches!(
            room.on_key[1].body[..],
            [Stmt::Block { .. }, Stmt::Block { .. }]
        ));
        // The key is reported where it is first handled.
        let text = world("room r { on key(F10) {} }");
        let handler = &check_text(&text).unwrap().rooms[0].on_key[0];
        assert_eq!(handler.key, Key::named("F10").unwrap());
        assert_eq!(&text[handler.span.start..handler.span.end], "F10");
    }

    #[test]
    fn key_names() {
        for (name, number) in [("F1", 1), ("F6", 6), ("F10", 10)] {
            let key = Key::named(name).unwrap();
            assert_eq!((key.number(), key.name()), (number, name.to_string()));
        }
        for name in ["F0", "F11", "F01", "F+1", "f6", "F", "6", "G6"] {
            assert_eq!(Key::named(name), None, "{name}");
        }
    }

    #[test]
    fn key_handler_errors() {
        fn error<'a>(message: &str, at: &'a str, notes: &[&str]) -> (String, &'a str, Vec<String>) {
            (
                message.to_string(),
                at,
                notes.iter().map(|n| n.to_string()).collect(),
            )
        }
        let room = |handlers: &str| world(&format!("room r {{ {handlers} }}"));
        let needs = |at| {
            error(
                "`on key` needs a key",
                at,
                &[
                    "write the key in parentheses, such as `on key(F6)`",
                    KEYS_NOTE,
                ],
            )
        };
        let text = room("on key {}");
        assert_eq!(explain(&text), [needs("key")]);
        let text = room("on key() {}");
        assert_eq!(explain(&text), [needs("()")]);
        let text = room("on key(F1, F2 + 1) {}");
        assert_eq!(
            explain(&text),
            [error(
                "`on key` takes one key",
                "F2 + 1",
                &["a handler for several keys is written once for each key"]
            )]
        );
        let text = room("on key(\"F1\") {}");
        assert_eq!(
            explain(&text),
            [error(
                "expected a key name",
                "\"F1\"",
                &[
                    "a key is written as its name, such as `on key(F6)`",
                    KEYS_NOTE
                ]
            )]
        );
        for key in ["F11", "f6", "F0", "Enter"] {
            let text = room(&format!("on key({key}) {{}}"));
            assert_eq!(
                explain(&text),
                [error(&format!("unknown key `{key}`"), key, &[KEYS_NOTE])]
            );
        }
        // One handler for each key in each fragment.
        let text = room("on key(F6) {} on key(F8) {} on key(F6) {}");
        let [(message, at, notes)] = explain(&text).try_into().unwrap();
        assert_eq!(message, "room `r` has more than one `on key(F6)` handler");
        assert_eq!(at, "F6");
        assert_eq!(notes[0], "first handler is here");
        let text = world("area a { on key(F1) {} room r {} on key(F1) {} }");
        assert_eq!(
            messages(&text),
            ["area `a` has more than one `on key(F1)` handler"]
        );
        // The body is checked as any other handler's.
        assert_eq!(
            messages(&room("on key(F6) { $nope = 1; }")),
            ["cannot find variable `$nope`"]
        );
        // Only `on key` takes arguments.
        let text = room("on enter(F6) {}");
        assert_eq!(
            explain(&text),
            [error(
                "`on enter` takes no arguments",
                "(F6)",
                &["only `on key`, `on walk_end`, `on play_end` and `on touch` take an argument"]
            )]
        );
        assert_eq!(
            messages(&world("area a { on exit() {} room r {} }")),
            ["`on exit` takes no arguments"]
        );
        let text = world(
            "room r {} object shell { name = \"a shell\"; words = \"shell\"; location = r; \
             on take(F6) {} }",
        );
        assert_eq!(messages(&text), ["`on take` takes no arguments"]);
        // Objects have no keys.
        let in_object = |object: &str| {
            let text = format!("{object} room r {{}}");
            let notes = [
                "a room or area handles a key, in every room the player can be in when it is \
                 pressed",
            ];
            assert_eq!(
                explain(&text),
                [error(
                    "`on key` is not supported in objects",
                    "on key",
                    &notes
                )]
            );
        };
        in_object("object ego { location = r; on key(F6) {} }");
        in_object(
            "object ego { location = r; } object shell { name = \"a shell\"; \
             words = \"shell\"; location = r; on key(F6) {} }",
        );
        // Unknown events list `on key`.
        assert_eq!(
            explain(&room("on look {}")),
            [error(
                "unknown event or verb `look`",
                "look",
                &[
                    "rooms have `on enter`, `on draw`, `on key`, `on walk_end`, `on play_end` and `on touch` handlers, and one for each command"
                ]
            )]
        );
        assert_eq!(
            explain(&world("area a { on look {} room r {} }")),
            [error(
                "unknown event or verb `look`",
                "look",
                &[
                    "areas have `on enter`, `on exit`, `on key`, `on walk_end`, `on play_end` and `on touch` handlers, and one for each command"
                ]
            )]
        );
    }

    /// A game with objects to name, and `verbs`.
    fn with_verbs(verbs: &str) -> String {
        format!(
            "object ego {{ location = hello; }}\n\
             object fair {{ words = \"fair\", \"Around\"; location = hello; }}\n\
             object key {{ name = \"a key\"; words = \"key\", \"light\"; location = ego; }}\n\
             room hello {{}}\n{verbs}"
        )
    }

    #[test]
    fn verbs() {
        use game::Part;
        // Names of their own: a verb may share one with anything else. Words
        // are lower-cased, and several `grammar`s and fragments add up.
        let game = check_text(&with_verbs(
            "verb fair { grammar = \"Light <object>\", \"  set light  to <object>\"; }\n\
             var $lit = 0;\n\
             verb look { grammar = \"look\"; grammar = \"look north\"; default { ego.move_to(hello); } }\n\
             verb fair { grammar = \"ignite <object>\"; default { let $n = $lit + 1; $lit = $n; } }\n\
             verb verb { grammar = \"lend <held> to <object>\"; default {} }",
        ))
        .unwrap();
        let sentences = |verb: usize| {
            let sentences = &game.verbs[verb].sentences;
            sentences
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        };
        let names: Vec<&str> = game.verbs.iter().map(|verb| verb.name.as_str()).collect();
        assert_eq!(names, ["fair", "look", "verb"]);
        assert_eq!(
            sentences(0),
            ["light <object>", "set light to <object>", "ignite <object>"]
        );
        assert_eq!(sentences(1), ["look", "look north"]);
        assert_eq!(sentences(2), ["lend <held> to <object>"]);
        assert_eq!(
            game.verbs[2].sentences[0].places().collect::<Vec<_>>(),
            [&Part::Held, &Part::Object]
        );
        assert_eq!(game.verbs[0].default.len(), 2);
        assert_eq!(game.verbs[0].locals.len(), 1);
        assert!(matches!(game.verbs[1].default[..], [Stmt::MoveEgo { .. }]));
    }

    #[test]
    fn verb_errors() {
        for (verbs, expected) in [
            (
                "verb v { grammar = \"v\"; }",
                "verb `v` has no `default` block",
            ),
            ("verb v { default {} }", "verb `v` has no `grammar`"),
            (
                "verb v { grammar = \"v\"; default {} } verb v { default {} }",
                "verb `v` has more than one `default` block",
            ),
            (
                "verb v { grammar = \"v\"; words = \"w\"; default {} }",
                "verbs have no property `words`",
            ),
            (
                "verb touch { grammar = \"touch <object>\"; default {} }",
                "`touch` is an event, so a verb cannot have its name",
            ),
            (
                "verb inventory { grammar = \"items\"; }",
                "`inventory` is built in, and cannot be reopened",
            ),
            (
                "verb take { grammar = \"pick up <object>\"; default {} } verb drop { default {} }",
                "`take` cannot be given a `default` block|`drop` cannot be given a `default` block",
            ),
            (
                "verb take { grammar = \"pick up <held>\"; }",
                "a sentence of `take` must name one `<object>`",
            ),
            (
                "verb take { grammar = \"take <object> with <held>\", \"grab\"; }",
                "a sentence of `take` must name one `<object>`|\
                 a sentence of `take` must name one `<object>`",
            ),
            (
                "verb drop { grammar = \"put down <object>\"; }",
                "a sentence of `drop` must name one `<held>`",
            ),
            (
                "verb drop { words = \"dump\"; }",
                "verbs have no property `words`",
            ),
            (
                "verb take { grammar = \"get <object>\"; }",
                "`get <object>` can match the same line as the built-in `get <object>`",
            ),
            (
                "verb take { grammar = \"lift <object>\"; }\n\
                 verb raise { grammar = \"raise <object>\", \"lift <object>\"; default {} }",
                "`lift <object>` can match the same line as `lift <object>`",
            ),
            (
                "verb v { grammar = \"v\"; default { default(); } }",
                "`default` cannot be used in a verb's `default` block",
            ),
            (
                "verb v { grammar = \"v\"; default { print(\"$later\"); } } var $later = 1;",
                "cannot find variable `$later`",
            ),
        ] {
            let found = messages(&with_verbs(verbs)).join("|");
            assert_eq!(found, expected, "{verbs}");
        }
    }

    #[test]
    fn take_and_drop_gain_sentences() {
        let game = check_text(&with_verbs(
            "verb drop { grammar = \"put down <held>\"; }\n\
             verb take { grammar = \"pick up <object>\", \"lift <object>\"; } verb take {}\n\
             verb drop { grammar = \"let go of <held>\"; }",
        ))
        .unwrap();
        assert!(game.verbs.is_empty());
        let added: Vec<_> = game
            .added
            .iter()
            .map(|(command, sentence)| (*command, sentence.to_string()))
            .collect();
        assert_eq!(
            added,
            [
                (game::Command::Drop, "put down <held>".to_string()),
                (game::Command::Take, "pick up <object>".to_string()),
                (game::Command::Take, "lift <object>".to_string()),
                (game::Command::Drop, "let go of <held>".to_string()),
            ]
        );
    }

    #[test]
    fn sentence_errors() {
        for (sentences, expected) in [
            ("1", "each sentence must be a string literal"),
            ("\"look $x\"", "a sentence cannot interpolate a binding"),
            ("\" \"", "a sentence cannot be empty"),
            ("\"<object>\"", "a sentence must start with a word"),
            ("\"look up!\"", "`up!` is not a word the player can type"),
            ("\"look <thing>\"", "`<thing>` is not a place for an object"),
            (
                "\"look at The key\"",
                "`the` is ignored in commands, so it cannot be in a sentence",
            ),
            (
                "\"tie <object> <held> <object>\"",
                "a sentence can name at most 2 objects",
            ),
            (
                "\"look <object>\", \"look\"",
                "every sentence of `v` must name the same objects",
            ),
            (
                "\"use <object> on <held>\", \"use <held> with <object>\"",
                "every sentence of `v` must name the same objects",
            ),
        ] {
            let verb = format!("verb v {{ grammar = {sentences}; default {{}} }}");
            assert_eq!(messages(&with_verbs(&verb)), [expected], "{sentences}");
        }
    }

    #[test]
    fn a_line_means_one_thing() {
        // Each pair, declared in both orders, and whether one line could
        // match both. `around` and `light` are objects' words.
        for (first, second, clash) in [
            ("look", "look", true),
            ("look", "Look", true),
            ("look", "look north", false),
            ("look <object>", "look <held>", true),
            ("look <object>", "look around", true),
            ("look <object>", "look north", false),
            ("look <object>", "see <object>", false),
            ("look <object> up", "look <object> down", false),
            ("put <held> on <object>", "put light on <object>", true),
            ("put <held> on <object>", "put light on north", false),
            ("put <held> on <object>", "put <held> on around", true),
            ("light <object>", "light light", true),
        ] {
            for (a, b) in [(first, second), (second, first)] {
                let text = with_verbs(&format!(
                    "verb v {{ grammar = \"{a}\"; default {{}} }}\n\
                     verb w {{ grammar = \"{b}\"; default {{}} }}"
                ));
                let expected = clash.then(|| {
                    let (a, b) = (a.to_lowercase(), b.to_lowercase());
                    format!("`{b}` can match the same line as `{a}`")
                });
                let found = check_text(&text).map_or_else(
                    |errors| errors.into_iter().map(|error| error.message).collect(),
                    |_| Vec::new(),
                );
                assert_eq!(found, Vec::from_iter(expected), "{a} / {b}");
            }
        }
        // The built-in commands' sentences are declared before any other.
        for (sentence, clash) in [
            ("get <held>", Some("get <object>")),
            ("take light", Some("take <object>")),
            ("i", Some("i")),
            ("take cover", None),
            ("inventory key", None),
        ] {
            let text = with_verbs(&format!(
                "verb v {{ grammar = \"{sentence}\"; default {{}} }}"
            ));
            let found = check_text(&text).map_or_else(
                |errors| errors.into_iter().map(|error| error.message).collect(),
                |_| Vec::new(),
            );
            let expected = clash.map(|first| {
                format!("`{sentence}` can match the same line as the built-in `{first}`")
            });
            assert_eq!(found, Vec::from_iter(expected), "{sentence}");
        }
    }

    const UNLOCK: &str = "verb unlock { grammar = \"unlock <object> with <held>\"; default {} }\n\
        verb examine { grammar = \"examine <object>\"; default {} }\n\
        verb wave { grammar = \"wave <held>\"; default {} }\n\
        verb look { grammar = \"look\"; default {} }\n\
        object rock { location = hello; }\nview v { file = \"v.agv\"; }\n\
        unmanaged object gull { view = v; }\n";

    #[test]
    fn objects_respond_to_verbs() {
        let game = check_text(&with_verbs(
            "object fair { on unlock(key) { let $a = 1; print(\"$a\"); }\n\
                 on unlock { default(); ego.move_to(hello); } on examine {} }\n\
             verb unlock { grammar = \"unlock <object> with <held>\"; default {} }\n\
             verb examine { grammar = \"examine <object>\"; default {} }\n\
             object fair { on unlock { print(\"2\"); } on unlock(key) { print(\"3\"); } }\n\
             object key { on examine {} on unlock(key) {} }",
        ))
        .unwrap();
        let fair = &game.managed[0].on_verb;
        let found: Vec<_> = fair
            .iter()
            .map(|h| (h.verb, h.second, h.body.len()))
            .collect();
        // Each fragment's handler is a block of its own.
        assert_eq!(found, [(0, Some(1), 2), (0, None, 2), (1, None, 0)]);
        assert_eq!(game.managed[1].on_verb.len(), 2);
        assert_eq!(game.managed[0].locals.len(), 1);
    }

    #[test]
    fn verb_handler_errors() {
        for (handler, expected) in [
            (
                "object fair { on examine {} on examine {} }",
                "object `fair` has more than one `on examine` handler",
            ),
            (
                "object fair { on unlock(key) {} on unlock {} on unlock(key) {} }",
                "object `fair` has more than one `on unlock(key)` handler",
            ),
            (
                "object fair { on look {} }",
                "`look` names no object, so an object cannot respond to it",
            ),
            (
                "object fair { on examine(key) {} }",
                "`examine` names one object, so `on examine` takes no argument",
            ),
            (
                "object fair { on unlock() {} }",
                "`on unlock` takes one object",
            ),
            (
                "object fair { on unlock(1) {} }",
                "`on unlock` takes one object",
            ),
            (
                "object fair { on unlock(key, key) {} }",
                "`on unlock` takes one object",
            ),
            (
                "object fair { on unlock(ego) {} }",
                "`on unlock` cannot be for `ego`",
            ),
            (
                "object fair { on unlock(gull) {} }",
                "`on unlock` cannot be for `gull`, which is unmanaged",
            ),
            (
                "object fair { on unlock(hello) {} }",
                "`on unlock` takes an object, and `hello` is a room",
            ),
            (
                "object fair { on unlock(keys) {} }",
                "cannot find object `keys`",
            ),
            ("object fair { on open {} }", "unknown event or verb `open`"),
            (
                "object fair { on inventory {} }",
                "`inventory` is built in, and cannot be handled",
            ),
            (
                "room hello { on inventory {} }",
                "`inventory` is built in, and cannot be handled",
            ),
            (
                "area a { on examine {} on examine {} }",
                "area `a` has more than one `on examine` handler",
            ),
            (
                "room hello { on take {} on take {} on drop {} }",
                "room `hello` has more than one `on take` handler",
            ),
            (
                "room hello { on unlock(key) {} }",
                "`on unlock` takes no argument in a room or an area",
            ),
            (
                "area a { on take(key) {} on inventory {} }",
                "`on take` takes no argument in a room or an area|\
                 `inventory` is built in, and cannot be handled",
            ),
            (
                "verb bad { grammar = \"bad\"; } room hello { on bad { print(1); } }",
                "verb `bad` has no `default` block|`print` requires a string literal",
            ),
            ("room hello { on open {} }", "unknown event or verb `open`"),
            (
                "object gull { on examine {} }",
                "unmanaged object `gull` cannot have an `on examine` handler",
            ),
            (
                "object ego { on examine {} }",
                "`ego` cannot have an `on examine` handler",
            ),
            (
                "verb bad { grammar = \"bad <object>\"; } object fair { on bad { print(1); } }",
                "verb `bad` has no `default` block|`print` requires a string literal",
            ),
        ] {
            let found = messages(&with_verbs(&format!("{UNLOCK}{handler}")));
            assert_eq!(found.join("|"), expected, "{handler}");
        }
    }

    #[test]
    fn verb_handlers_that_never_run() {
        for (handler, expected) in [
            (
                "object rock { on examine {} }",
                "object `rock` has no `words`, so this `on examine` never runs",
            ),
            (
                "object fair { on wave {} }",
                "object `fair` has no `name`, so this `on wave` never runs",
            ),
            (
                "object key { on unlock(fair) {} }",
                "object `fair` has no `name`, so this `on unlock(fair)` never runs",
            ),
            (
                "object key { on unlock(rock) {} }",
                "object `rock` has no `words`, so this `on unlock(rock)` never runs",
            ),
        ] {
            let text = with_verbs(&format!("{UNLOCK}{handler}"));
            let (game, warnings) = check_files(&text, &[("v.agv", b"view data")]);
            assert!(game.is_some());
            let found: Vec<_> = warnings.iter().map(|w| w.message.as_str()).collect();
            assert_eq!(found, [expected], "{handler}");
        }
    }

    #[test]
    fn a_handler_ends_what_its_verbs_default_may() {
        let game = check_text(
            "object ego { location = r; view = v; x = 50; y = 100; } view v { file = \"v.agv\"; }\n\
             room r {}\n\
             object rock { words = \"rock\"; location = r; on poke { default(); } on push {} }\n\
             object box { words = \"box\"; location = r;\n\
                 on poke { ego.release_loop(); if ego.has_control() { default(); } } }\n\
             verb poke { grammar = \"poke <object>\"; default { ego.stop(); } }\n\
             verb push { grammar = \"push <object>\"; default { ego.stop(); } }",
        )
        .unwrap();
        let end = |object: usize, handler: usize| {
            let body = &game.managed[object].on_verb[handler].body;
            let ends = body
                .iter()
                .filter(|stmt| matches!(stmt, Stmt::EndHandler { .. }));
            assert!(ends.count() <= 1);
            body.last().cloned()
        };
        assert_eq!(end(0, 0), Some(Stmt::EndHandler { stops: true }));
        assert_eq!(end(0, 1), None);
        assert_eq!(end(1, 0), Some(Stmt::EndHandler { stops: true }));
    }

    #[test]
    fn rooms_and_areas_respond_to_commands() {
        use game::{Command, Handled};
        let game = check_text(
            "object ego { location = r; }\n\
             area a { var $a = 1; on look { $a += 1; default(); } on take { default(); }\n\
                 room r { var $r = 1; on wave { $r += 1; } on drop {} on look {} } room s {} }\n\
             verb look { grammar = \"look\"; default {} }\n\
             area a { room r { on look { $r += $a; } } }\n\
             verb wave { grammar = \"wave <held>\"; default {} }\n\
             object hat { name = \"hat\"; words = \"hat\"; location = r; }",
        )
        .unwrap();
        let handled = |handlers: &[CommandHandler]| {
            let command = |handler: &CommandHandler| handler.command;
            handlers.iter().map(command).collect::<Vec<_>>()
        };
        assert_eq!(
            handled(&game.areas[0].on_command),
            [Handled::Verb(0), Handled::BuiltIn(Command::Take)]
        );
        // Both fragments' `on look` are one, where the first is.
        assert_eq!(
            handled(&game.rooms[0].on_command),
            [
                Handled::Verb(1),
                Handled::BuiltIn(Command::Drop),
                Handled::Verb(0)
            ]
        );
        assert_eq!(game.rooms[0].on_command[2].body.len(), 2);
        assert_eq!(game.rooms[0].repeated().count(), 3);
    }

    #[test]
    fn room_and_area_handlers_that_never_run() {
        const OWN: &str = "every object it could be for has a handler of its own";
        const NONE: &str = "the game has no object this command could be for";
        const NESTED: &str = "every room in the area has a more specific `on examine`, its own or \
                              that of an area nested in this one";
        let verbs = "object ego { location = r; }\n\
            verb look { grammar = \"look\"; default {} }\n\
            verb examine { grammar = \"examine <object>\"; default {} }\n\
            verb wave { grammar = \"wave <held>\"; default {} }\n\
            verb open { grammar = \"open <object> with <held>\"; default {} }\n";
        // A portable object, one that is not, and one that cannot be named.
        let hat = |handlers: &str| {
            format!("object hat {{ name = \"hat\"; words = \"hat\"; location = r; {handlers} }}\n")
        };
        let box_ = |handlers: &str| {
            format!("object box {{ words = \"box\"; location = r; {handlers} }}\n")
        };
        let mist = "object mist { location = r; }\n";
        let examine = "on examine {}";
        for (text, expected) in [
            // Each object that can be named has its own.
            (
                [
                    &hat(examine),
                    &box_(examine),
                    mist,
                    "room r { on examine {} }",
                ]
                .concat(),
                vec![("`on examine` in room `r` never runs", OWN)],
            ),
            (
                [&hat(examine), &box_(""), mist, "room r { on examine {} }"].concat(),
                vec![],
            ),
            // An object that cannot be carried is none for `<held>`, and
            // neither is it one for `take` and `drop`.
            (
                [
                    &hat("on wave {} on take {} on drop {}"),
                    &box_(""),
                    "room r { on wave {} on take {} on drop {} }",
                ]
                .concat(),
                vec![
                    ("`on wave` in room `r` never runs", OWN),
                    ("`on take` in room `r` never runs", OWN),
                    ("`on drop` in room `r` never runs", OWN),
                ],
            ),
            (
                [
                    &hat("on take {}"),
                    &box_(""),
                    "room r { on wave {} on drop {} }",
                ]
                .concat(),
                vec![],
            ),
            (
                [
                    &box_(""),
                    "room r { on wave {} on take {} on examine {} on look {} }",
                ]
                .concat(),
                vec![
                    ("`on wave` in room `r` never runs", NONE),
                    ("`on take` in room `r` never runs", NONE),
                ],
            ),
            (
                [mist, "room r { on examine {} on look {} }"].concat(),
                vec![("`on examine` in room `r` never runs", NONE)],
            ),
            // For second objects: `hat` is the only one there can be, until
            // there is another.
            (
                [
                    &hat("on open(hat) {}"),
                    &box_("on open(hat) {}"),
                    "room r { on open {} }",
                ]
                .concat(),
                vec![("`on open` in room `r` never runs", OWN)],
            ),
            (
                [
                    &hat("on open(hat) {}"),
                    &box_("on open(hat) {}"),
                    "object pin { name = \"pin\"; words = \"pin\"; location = r; on open {} }\n",
                    "room r { on open {} }",
                ]
                .concat(),
                vec![],
            ),
            // An area whose rooms all have a more specific one, of their own
            // or of a nested area.
            (
                [
                    &hat(""),
                    "area a { on examine {} on look {} room r { on examine {} }\n",
                    "area b { on examine {} room s {} } }",
                ]
                .concat(),
                vec![("`on examine` in area `a` never runs", NESTED)],
            ),
            (
                [
                    &hat(""),
                    "area a { on examine {} room r { on examine {} }\n",
                    "area b { on examine {} room s {} } room t {} }",
                ]
                .concat(),
                vec![],
            ),
            (
                [
                    &hat(""),
                    "area a { on look {} room r { on look {} } } area b { on look {} }",
                ]
                .concat(),
                vec![(
                    "`on look` in area `a` never runs",
                    "every room in the area has a more specific `on look`, its own or that of an \
                     area nested in this one",
                )],
            ),
        ] {
            let (game, warnings) = check_files(&format!("{verbs}{text}"), &[]);
            assert!(game.is_some(), "{text}: {warnings:?}");
            let found: Vec<_> = warnings
                .iter()
                .map(|w| (w.message.as_str(), w.notes[0].message.as_str()))
                .collect();
            assert_eq!(found, expected, "{text}");
        }
    }
}
