//! The engine-independent semantic representation of a checked game.
//!
//! Target backends lower this representation; it holds no AGI-specific
//! details. Text stays Unicode until target-specific encoding. Resource file
//! contents are target-native data that the checker reads but does not
//! interpret; the target validates them.

use std::fmt;

pub use crate::ast::BinaryOp;
pub use crate::ast::Written;
use crate::source::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// Rooms in the order of their first declarations, including those in
    /// areas. A room reopened in several fragments is one room.
    pub rooms: Vec<Room>,
    /// Areas in the order of their first declarations, each before the
    /// areas nested in it. An area reopened in several fragments is one
    /// area.
    pub areas: Vec<Area>,
    /// Pictures in declaration order, including unused ones.
    pub pictures: Vec<Resource>,
    /// Views in declaration order, including unused ones.
    pub views: Vec<Resource>,
    /// Index into `rooms` of the room containing `ego` at the start.
    pub start_room: usize,
    /// Index into `views` of the view showing `ego`, if it has one.
    pub ego_view: Option<usize>,
    /// The value of `ego`'s `view` property, where problems with how the
    /// view suits walking are reported.
    pub ego_view_span: Option<Span>,
    /// The views `ego` is given by `ego.set_view`, each once, in the order
    /// they are first named: an index into `views`, which is marked as
    /// used, and the first argument naming it, where problems with how the
    /// view suits walking are reported.
    pub ego_views: Vec<(usize, Span)>,
    /// Where `ego` is when the game starts. A game whose `ego` has a view
    /// always has one.
    pub ego_position: Option<Position>,
    /// Game-global bindings, and those of objects, in declaration order,
    /// which is the order they are initialized in when the game starts or
    /// restarts.
    pub globals: Vec<Binding>,
    /// The unmanaged objects, in the order of their first declarations.
    pub objects: Vec<Object>,
    /// The managed objects, in the order of their first declarations.
    pub managed: Vec<Managed>,
    /// The verbs the author declares, in the order of their first
    /// declarations.
    pub verbs: Vec<Verb>,
    /// The sentences the author adds to `take` and `drop`, in source order.
    pub added: Vec<(Command, Sentence)>,
    /// The handlers of each trait by itself, which are not part of the game,
    /// but whose known values are checked, even if no object has it.
    pub unattached: Vec<Unattached>,
    /// The literals given to the properties that traits declare.
    pub given: Vec<Given>,
}

/// The index, in a trait's handlers by themselves, of the object `self` is,
/// and of the object, room or view that a property stands for. It is no
/// declaration's, and only used in [`Unattached`].
pub const ANY: usize = usize::MAX;

/// A trait's handlers, and their local bindings. The object with the index
/// [`ANY`] is any that has the trait, or that a property stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unattached {
    pub body: Vec<Stmt>,
    pub locals: Vec<Local>,
}

impl Game {
    /// The statements that typed commands can run in any room: every object's
    /// handlers, and every verb's `default` block.
    pub fn commanded(&self) -> impl Iterator<Item = &[Stmt]> {
        self.managed
            .iter()
            .flat_map(|object| {
                let verbs = object.on_verb.iter().map(|handler| &handler.body);
                object.on_take.iter().chain(&object.on_drop).chain(verbs)
            })
            .chain(self.verbs.iter().map(|verb| &verb.default))
            .map(Vec::as_slice)
    }

    /// Every sentence the author declares, and its command: those added to
    /// built-in commands, and then the verbs'.
    pub fn sentences(&self) -> impl Iterator<Item = (Handled, &Sentence)> {
        let added = self.added.iter();
        let added = added.map(|(command, sentence)| (Handled::BuiltIn(*command), sentence));
        added.chain(self.verbs.iter().enumerate().flat_map(|(index, verb)| {
            let sentences = verb.sentences.iter();
            sentences.map(move |sentence| (Handled::Verb(index), sentence))
        }))
    }

    /// The objects command `command` names, in order: every sentence of a
    /// verb names the same.
    pub fn command_places(&self, command: Handled) -> Vec<&Part> {
        match command {
            Handled::BuiltIn(command) => command.place().into_iter().collect(),
            Handled::Verb(verb) => self.verbs[verb].sentences[0].places().collect(),
        }
    }

    /// What object `object` says itself to `command`, when it is the first
    /// the command names.
    pub fn own(&self, command: Handled, object: usize) -> Own {
        let object = &self.managed[object];
        let built_in = |handler: &Option<_>| {
            if object.inventory_name.is_none() || handler.is_some() {
                Own::Always
            } else {
                Own::Seconds(Vec::new())
            }
        };
        match command {
            Handled::BuiltIn(Command::Take) => built_in(&object.on_take),
            Handled::BuiltIn(_) => built_in(&object.on_drop),
            Handled::Verb(verb) => {
                let handlers = object.on_verb.iter().filter(|handler| handler.verb == verb);
                let seconds: Option<Vec<usize>> = handlers.map(|handler| handler.second).collect();
                seconds.map_or(Own::Always, Own::Seconds)
            }
        }
    }

    /// The objects the player can name in a place for `part`, wherever they
    /// are when it is typed.
    pub fn nameable(&self, part: &Part) -> impl Iterator<Item = usize> {
        let held = *part == Part::Held;
        let objects = self.managed.iter().enumerate();
        objects
            .filter(move |(_, object)| {
                !object.words.is_empty() && (!held || object.inventory_name.is_some())
            })
            .map(|(index, _)| index)
    }

    /// Whether the player can type `command` with objects that leave it to
    /// the room, wherever they are.
    pub fn left_to_rooms(&self, command: Handled) -> bool {
        let places = self.command_places(command);
        let Some(first) = places.first() else {
            return true;
        };
        self.nameable(first)
            .any(|object| match (self.own(command, object), places.get(1)) {
                (Own::Always, _) => false,
                (Own::Seconds(_), None) => true,
                (Own::Seconds(seconds), Some(second)) => self
                    .nameable(second)
                    .any(|second| !seconds.contains(&second)),
            })
    }

    /// Whether a room or an area has a handler for a command.
    pub fn rooms_respond(&self) -> bool {
        let areas = self.areas.iter().map(|area| &area.on_command);
        let rooms = self.rooms.iter().map(|room| &room.on_command);
        areas.chain(rooms).any(|handlers| !handlers.is_empty())
    }
}

/// An unmanaged object: decoration, with a view, that handlers can show,
/// animated, until the room is left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub name: String,
    pub span: Span,
    /// Index into `views` of the view showing it.
    pub view: usize,
}

/// A managed object: one with a location, which may be portable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Managed {
    pub name: String,
    pub span: Span,
    /// The name the inventory shows, from its `name` property, which has no
    /// interpolations. Only an object with one is portable: it can be
    /// carried.
    pub inventory_name: Option<Text>,
    /// Where it is when the game starts or restarts.
    pub start: Location,
    /// Index into `views` of the view it is drawn with while it is in the
    /// room the player is in, if it has one.
    pub view: Option<usize>,
    /// Its position when the game starts or restarts. An object with a view
    /// that starts in a room has one; one without a view never does.
    pub position: Option<Position>,
    /// The nouns the player can type for it, from its `words` property, in
    /// order. No two objects share one.
    pub words: Vec<Word>,
    /// The statements of its `on take` handlers, which replace the default
    /// action of `take`, or `None` if it has none.
    pub on_take: Option<Vec<Stmt>>,
    /// The statements of its `on drop` handlers, or `None`.
    pub on_drop: Option<Vec<Stmt>>,
    /// What it does for the author's verbs, instead of their `default`.
    pub on_verb: Vec<VerbHandler>,
    /// The bindings declared in its handlers and their blocks, in
    /// declaration order.
    pub locals: Vec<Local>,
}

/// A word the player can type: ASCII letters and digits, starting with a
/// letter, in lower case, as words are matched without regard to case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    /// The string literal that gives it.
    pub span: Span,
}

/// A built-in command the player can type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Take,
    Drop,
    Inventory,
}

/// A command that handlers can respond to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handled {
    /// `take` or `drop`.
    BuiltIn(Command),
    /// A verb the author declares, an index into [`Game::verbs`].
    Verb(usize),
}

/// What the first object of a command says itself, so that no room or area
/// responds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Own {
    /// Nothing, or only for these second objects: indices into
    /// [`Game::managed`].
    Seconds(Vec<usize>),
    /// Something, whatever the second object is. That an object cannot be
    /// taken is one such thing.
    Always,
}

/// What a room or an area does for a command whose first object has no
/// handler of its own: its `on VERB`, `on take` or `on drop` handlers. It has
/// at most one for each command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandHandler {
    pub command: Handled,
    /// The first of the handlers.
    pub span: Span,
    pub body: Vec<Stmt>,
}

impl Command {
    /// The object its sentences name, if any.
    pub fn place(self) -> Option<&'static Part> {
        match self {
            Command::Take => Some(&Part::Object),
            Command::Drop => Some(&Part::Held),
            Command::Inventory => None,
        }
    }
}

/// The words that start the built-in commands.
pub const COMMAND_WORDS: &[(&str, Command)] = &[
    ("take", Command::Take),
    ("get", Command::Take),
    ("drop", Command::Drop),
    ("inventory", Command::Inventory),
    ("i", Command::Inventory),
];

/// The words commands ignore wherever they appear.
pub const IGNORED_WORDS: &[&str] = &["the", "a", "an"];

/// A verb the author declares: sentences the player can type, and what they
/// do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verb {
    pub name: String,
    pub span: Span,
    /// The sentences, from every fragment. Each names the same objects in the
    /// same order, and no line matches two sentences of the game, including
    /// the built-in commands'.
    pub sentences: Vec<Sentence>,
    /// The statements of its `default` block, which run when nothing else
    /// responds.
    pub default: Vec<Stmt>,
    /// The bindings declared in the block, in declaration order.
    pub locals: Vec<Local>,
}

/// What an object does when it is the first a verb's sentence names: its `on
/// VERB` or `on VERB(OBJECT)` handlers. An object has at most one for each
/// verb and second object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerbHandler {
    /// An index into [`Game::verbs`].
    pub verb: usize,
    /// The only second object it is for, an index into [`Game::managed`], or
    /// `None` for any that has no handler of its own.
    pub second: Option<usize>,
    pub body: Vec<Stmt>,
}

/// How many objects a sentence can name.
pub const MAX_PLACES: usize = 2;

/// One sentence of a verb: a whole line, which starts with a word and names
/// at most two objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub parts: Vec<Part>,
    /// The string literal that gives it.
    pub span: Span,
}

impl Sentence {
    /// The places where the player names an object, in order.
    pub fn places(&self) -> impl Iterator<Item = &Part> {
        self.parts
            .iter()
            .filter(|part| !matches!(part, Part::Word(_)))
    }
}

impl fmt::Display for Sentence {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (index, part) in self.parts.iter().enumerate() {
            let space = if index == 0 { "" } else { " " };
            write!(f, "{space}{part}")?;
        }
        Ok(())
    }
}

/// A part of a [`Sentence`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// A word, as for [`Word`], and none of [`IGNORED_WORDS`].
    Word(String),
    /// `<object>`: a word of a managed object, which must be in the current
    /// room or carried.
    Object,
    /// `<held>`: a word of a managed object, which must be carried.
    Held,
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Part::Word(word) => word,
            Part::Object => "<object>",
            Part::Held => "<held>",
        })
    }
}

/// Where a managed object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    /// In a room, an index into [`Game::rooms`].
    Room(usize),
    /// Carried by `ego`.
    Ego,
    /// Out of play.
    Nowhere,
}

/// A position in the target's coordinates. Its meaning and range are the
/// target's: on AGI, `x` is the left edge of an object and `y` its bottom
/// row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pub x: Coordinate,
    pub y: Coordinate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coordinate {
    /// The decimal digits of the integer literal, exactly as written. The
    /// language sets no range, so the target converts and checks them.
    pub digits: String,
    /// The integer literal giving the value.
    pub span: Span,
}

impl Coordinate {
    /// The value, if it fits in a `u64`; a larger value is out of range for
    /// every target so far.
    pub fn value(&self) -> Option<u64> {
        self.digits.parse().ok()
    }
}

impl Game {
    /// The areas a room in `area` is in, outermost first: `area` and the
    /// areas enclosing it.
    pub fn chain(&self, area: Option<usize>) -> Vec<usize> {
        let mut chain: Vec<usize> =
            std::iter::successors(area, |&index| self.areas[index].parent).collect();
        chain.reverse();
        chain
    }
}

/// An area: a scope shared by the rooms declared in it and in the areas
/// nested in it. Its bindings live while the player is in one of those
/// rooms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub name: String,
    pub span: Span,
    /// Index into [`Game::areas`] of the area enclosing it, if any, which
    /// comes before it.
    pub parent: Option<usize>,
    /// The area's bindings, in declaration order, which is the order they
    /// are initialized in on every entry to the area, before `on enter`.
    pub bindings: Vec<Binding>,
    /// Statements of the `on enter` handler, run on entering the area.
    pub on_enter: Vec<Stmt>,
    /// Statements of the `on exit` handler, run on leaving the area.
    pub on_exit: Vec<Stmt>,
    /// The keys the area handles, in any room in it or in its nested
    /// areas.
    pub on_key: Vec<KeyHandler>,
    /// The bodies of the area's `on walk_end(ego)` handlers, one for each
    /// fragment that has one, in declaration order. Each runs only if the
    /// event still stands.
    pub on_walk_end: Vec<Vec<Stmt>>,
    /// The bodies of its `on play_end(ego)` handlers, likewise.
    pub on_play_end: Vec<Vec<Stmt>>,
    /// Its `on walk_end(OBJECT)` handlers for unmanaged objects, in the same
    /// order: each object, an index into [`Game::objects`], and the body.
    pub on_object_walk_end: Vec<(usize, Vec<Stmt>)>,
    /// Its `on touch(OBJECT)` handlers, likewise. They all run.
    pub on_touch: Vec<(usize, Vec<Stmt>)>,
    /// Its handlers for commands, for the rooms in it that nothing more
    /// specific responds in.
    pub on_command: Vec<CommandHandler>,
    /// The bindings declared in the area's handlers and their blocks, in
    /// declaration order.
    pub locals: Vec<Local>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub name: String,
    pub span: Span,
    /// Index into [`Game::areas`] of the innermost area the room is in.
    pub area: Option<usize>,
    /// Index into `pictures` of the picture the room is shown with when it
    /// is entered, unless its `on draw` chooses another.
    pub picture: Option<usize>,
    /// Where `ego` goes when it walks off each edge of the room that has an
    /// exit, in declaration order.
    pub exits: Vec<Exit>,
    /// The room's bindings, in declaration order, which is the order they
    /// are initialized in on every entry to the room, before `on enter`.
    pub bindings: Vec<Binding>,
    /// Statements of the `on draw` handler, which runs on every entry,
    /// before the room is shown, and chooses its picture. It shows and
    /// prints nothing, and does not use the room's bindings that need
    /// initializing.
    pub on_draw: Vec<Stmt>,
    /// Statements of the `on enter` handler, in order.
    pub on_enter: Vec<Stmt>,
    /// The keys the room handles.
    pub on_key: Vec<KeyHandler>,
    /// The bodies of the room's `on walk_end(ego)` handlers, as for
    /// [`Area::on_walk_end`].
    pub on_walk_end: Vec<Vec<Stmt>>,
    /// The bodies of its `on play_end(ego)` handlers, likewise.
    pub on_play_end: Vec<Vec<Stmt>>,
    /// As [`Area::on_object_walk_end`].
    pub on_object_walk_end: Vec<(usize, Vec<Stmt>)>,
    /// As [`Area::on_touch`].
    pub on_touch: Vec<(usize, Vec<Stmt>)>,
    /// Its handlers for commands.
    pub on_command: Vec<CommandHandler>,
    /// The bindings declared in the room's handlers and their blocks, in
    /// declaration order. Each is initialized by a [`Stmt::Declare`].
    pub locals: Vec<Local>,
}

impl Area {
    /// The bodies of the handlers that can run any number of times while
    /// the player stays in a room: those of keys, of the ends of walks and
    /// plays, of contact, and of commands.
    pub fn repeated(&self) -> impl Iterator<Item = &[Stmt]> {
        repeated(
            &self.on_key,
            &self.on_walk_end,
            &self.on_play_end,
            &self.on_object_walk_end,
            &self.on_touch,
            &self.on_command,
        )
    }
}

impl Room {
    /// As [`Area::repeated`].
    pub fn repeated(&self) -> impl Iterator<Item = &[Stmt]> {
        repeated(
            &self.on_key,
            &self.on_walk_end,
            &self.on_play_end,
            &self.on_object_walk_end,
            &self.on_touch,
            &self.on_command,
        )
    }
}

fn repeated<'a>(
    on_key: &'a [KeyHandler],
    on_walk_end: &'a [Vec<Stmt>],
    on_play_end: &'a [Vec<Stmt>],
    on_object_walk_end: &'a [(usize, Vec<Stmt>)],
    on_touch: &'a [(usize, Vec<Stmt>)],
    on_command: &'a [CommandHandler],
) -> impl Iterator<Item = &'a [Stmt]> {
    on_key
        .iter()
        .map(|handler| handler.body.as_slice())
        .chain(on_walk_end.iter().chain(on_play_end).map(Vec::as_slice))
        .chain(
            on_object_walk_end
                .iter()
                .chain(on_touch)
                .map(|(_, body)| body.as_slice()),
        )
        .chain(on_command.iter().map(|handler| handler.body.as_slice()))
}

/// A `var` or `let` binding declared in a handler or a block. It lives
/// from its declaration to the end of the enclosing block, and is
/// initialized each time its declaration runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    /// The name, including its `$`.
    pub name: String,
    pub span: Span,
    /// `var` rather than `let`.
    pub mutable: bool,
    /// The type, which is the initializer's.
    pub ty: Type,
}

/// An exit from a room over one of its edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    pub direction: Direction,
    /// Index into `rooms` of the room it leads to, which may be the same
    /// room.
    pub room: usize,
    /// The exit's property name, where problems with it are reported.
    pub span: Span,
}

/// A compass direction, naming an edge of a room: on AGI, north is the
/// horizon, south the bottom of the screen, east the right and west the
/// left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    // In the order of `ALL`.
    North,
    South,
    East,
    West,
}

impl Direction {
    pub const ALL: [Direction; 4] = [
        Direction::North,
        Direction::South,
        Direction::East,
        Direction::West,
    ];

    /// The name of the room property giving the exit in this direction.
    pub fn name(self) -> &'static str {
        match self {
            Direction::North => "north",
            Direction::South => "south",
            Direction::East => "east",
            Direction::West => "west",
        }
    }
}

/// The `on key` handlers of a room or area for one key: those of all its
/// fragments, run in order. A room's or area's are in ascending key order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyHandler {
    pub key: Key,
    /// The key's name in the first handler, where problems with the key
    /// are reported.
    pub span: Span,
    /// The statements of every handler for the key, in order.
    pub body: Vec<Stmt>,
}

/// A key that `on key` can handle: a function key, `F1` to `F10`. Whether
/// a target can give it to a game is the target's to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(u8);

impl Key {
    /// The key with this name, if there is one.
    pub fn named(name: &str) -> Option<Key> {
        let number: u8 = name.strip_prefix('F')?.parse().ok()?;
        // `F01` and `F+1` are not key names.
        (name == format!("F{number}") && (1..=10).contains(&number)).then_some(Key(number))
    }

    /// The function key's number, 1 for `F1`.
    pub fn number(self) -> u8 {
        self.0
    }

    /// The key's name, as written in `on key`.
    pub fn name(self) -> String {
        format!("F{}", self.0)
    }
}

/// An imported resource: a picture or a view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub name: String,
    /// The `file` path as written in the source.
    pub path: String,
    /// The string literal giving the path, including its quotes. Problems
    /// with the file's contents are reported here.
    pub path_span: Span,
    /// The file's contents. For a view built from frames, empty until the
    /// target encodes it.
    pub data: Vec<u8>,
    /// For a view declared with `directory`, its frames, which the target
    /// reads and encodes; `path` is then the directory.
    pub frames: Option<Frames>,
    /// For a view, the first cel of each loop's walking cycle while `ego`
    /// has the view: 0, or 1 if cel 0 is only shown standing.
    pub walk_from: u8,
    /// Whether anything refers to the resource. An unused resource is
    /// still validated, but not packaged.
    pub used: bool,
}

/// The frames of a view declared with `directory`: one image file per cel,
/// in the directory `path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frames {
    /// The file names of each loop's cels, in loop and cel order.
    pub loops: Vec<Vec<String>>,
    pub palette: Palette,
}

/// How the colours of a view's frames are matched with the target's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Palette {
    /// Every opaque colour must be one of the target's.
    #[default]
    Strict,
    /// An opaque colour that is not one of the target's is mapped to the
    /// nearest, with a warning.
    Normalize,
}

impl Frames {
    /// The path of a frame file, `name`, in the directory `dir`, as written
    /// in the source, which may end with `/`.
    pub fn path(dir: &str, name: &str) -> String {
        format!("{}/{name}", dir.strip_suffix('/').unwrap_or(dir))
    }
}

/// Text to display, from a string literal: written text and the values of
/// bindings, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub segments: Vec<Segment>,
    /// The string literal, including its quotes.
    pub span: Span,
}

impl Text {
    /// The text of a string literal at byte offset `start` that has no
    /// escapes or interpolations.
    pub fn plain(text: &str, start: usize) -> Self {
        Text {
            segments: if text.is_empty() {
                Vec::new()
            } else {
                vec![Segment::Written(Written::plain(text, start + 1))]
            },
            span: Span::new(start, start + text.len() + 2),
        }
    }

    /// The text, if it has no interpolations.
    pub fn written(&self) -> Option<String> {
        self.segments
            .iter()
            .map(|segment| match segment {
                Segment::Written(written) => Some(written.text.as_str()),
                Segment::Value { .. } => None,
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Written(Written),
    /// An interpolated binding of type `ty`: an [`Expr::Var`], whose span
    /// is the interpolation's, or, once folded, the literal its known value
    /// is.
    Value {
        value: Expr,
        ty: Type,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stmt {
    /// Display text and wait for the player to dismiss it.
    Print { text: Text },
    /// End the game immediately.
    Quit { span: Span },
    /// `picture = NAME`: chooses the picture of the room the player is in,
    /// an index into [`Game::pictures`], for the rest of the visit. In `on
    /// draw`, it chooses the picture the room is first shown with;
    /// anywhere else, it replaces the picture on the screen, unless it is
    /// the one shown.
    Picture { picture: usize, span: Span },
    /// `$NAME = VALUE`, or a compound assignment such as `$NAME += VALUE`,
    /// which applies `op` to the variable's value and `value`.
    Assign {
        var: Var,
        op: Option<BinaryOp>,
        value: Expr,
        /// The variable being assigned.
        span: Span,
        /// The assignment operator.
        op_span: Span,
    },
    /// Runs the body of the first branch whose condition is true, or
    /// `otherwise` if none is.
    If {
        branches: Vec<Branch>,
        otherwise: Vec<Stmt>,
    },
    /// Declares a local binding, an index into the [`Room::locals`] or
    /// [`Area::locals`] of the room or area whose handler it is in, and
    /// initializes it with `value`. It lives until the end of the
    /// enclosing block.
    Declare { local: usize, value: Expr },
    /// A standalone block, whose local bindings live until its end.
    Block { body: Vec<Stmt> },
    /// A call to a method of an object: runs `body`, a copy of the method's
    /// statements, as a block.
    Call {
        body: Vec<Stmt>,
        /// The whole call.
        span: Span,
    },
    /// `OBJECT.show(X, Y)`: shows an object, an index into
    /// [`Game::objects`], with its left edge at column `x` and its bottom
    /// edge at row `y`, animated, until the room is left. If it is already
    /// shown, it moves there, keeping its animation's phase. Both are
    /// integers.
    Show {
        object: usize,
        x: Expr,
        y: Expr,
        /// The whole call.
        span: Span,
    },
    /// `default()`, in an object's `on take` or `on drop`: runs the
    /// command's default action, unless one has run already for this
    /// command.
    Default { span: Span },
    /// `OBJECT.move_to(ROOM)`, `OBJECT.move_to(ROOM, X, Y)`,
    /// `OBJECT.move_to(ego)` or `OBJECT.remove()`: moves a managed object,
    /// an index into [`Game::managed`]. Only a portable object is moved to
    /// [`Location::Ego`]. A move to a room may give an object with a view
    /// a new position, two integers; without one, it keeps its position.
    Move {
        object: usize,
        to: Location,
        position: Option<(Expr, Expr)>,
        /// The whole call.
        span: Span,
    },
    /// `ego.move_to(ROOM)` or `ego.move_to(ROOM, X, Y)`: moves the player
    /// to a room, an index into [`Game::rooms`], which may be the current
    /// one, as a transition, ending the handler and everything else the
    /// player did in the same moment. Without a position, two integers,
    /// `ego` keeps its own. Only in `on key`, `on walk_end`, `on play_end`,
    /// `on take` and `on drop`.
    MoveEgo {
        room: usize,
        position: Option<(Expr, Expr)>,
        /// The whole call.
        span: Span,
    },
    /// `ego.set_view(VIEW)`: gives `ego` a view, an index into
    /// [`Game::views`], from now on. Outside `on draw`, it is shown at
    /// once, keeping `ego`'s position and, where the view has them, its
    /// loop and cel; in `on draw`, it is the view `ego` enters the room
    /// with.
    SetView {
        view: usize,
        /// The whole call.
        span: Span,
    },
    /// `with ego.suspend_control { ... }`: runs `body` at once, with the
    /// player unable to move `ego`. Never within another in a handler, but
    /// a handler that runs because of its body, such as an `on exit`, may
    /// have its own.
    SuspendControl {
        body: Vec<Stmt>,
        /// From `with` to `suspend_control`.
        span: Span,
    },
    /// `ego.walk(DIRECTION, DISTANCE, STEP)`: starts a scripted walk,
    /// replacing any under way, which takes control from the player until it
    /// ends. `distance` is worked out once, now, and `step`, at least 1, is
    /// known when the game is compiled. Never in `on draw`.
    Walk {
        direction: Direction,
        distance: Expr,
        step: Expr,
        /// The whole call.
        span: Span,
    },
    /// `OBJECT.walk_to(X, Y, STEP)`: starts a walk of an unmanaged object, an
    /// index into [`Game::objects`], to a position as for [`Stmt::Show`],
    /// replacing any under way. The position and `step`, at least 1, are
    /// known when the game is compiled. Never in `on draw`.
    WalkTo {
        object: usize,
        x: Expr,
        y: Expr,
        step: Expr,
        /// The whole call.
        span: Span,
    },
    /// `OBJECT.stop()`: ends an unmanaged object's walk at once, without its
    /// event, and discards that of one that has just ended. Never in `on
    /// draw`.
    StopObject {
        object: usize,
        /// The whole call.
        span: Span,
    },
    /// `ego.play(LOOP, TIME)`: plays a loop once, replacing any play under
    /// way, and keeps showing it. `number`, which some view of `ego`'s has,
    /// and `time`, at least 1, are known when the game is compiled. Never in
    /// `on draw`.
    Play {
        number: Expr,
        time: Expr,
        /// The whole call.
        span: Span,
    },
    /// `ego.release_loop()`: shows the loop for `ego`'s facing again, if
    /// [`Stmt::Play`] has locked another, ending a play under way without its
    /// event. Never in `on draw`.
    ReleaseLoop { span: Span },
    /// `ego.stop()`: ends a scripted walk and a play at once, without their
    /// events, and discards those of any that have just ended. The loop
    /// played stays locked.
    Stop { span: Span },
    /// The end of a handler that may have ended the last thing a hold on
    /// `ego`'s control was waiting for: then the hold ends here. The handlers
    /// of walks' and plays' ends leave that to the last of them.
    EndHandler {
        /// Whether it has a [`Stmt::Stop`], which can end a walk. Otherwise
        /// it has a [`Stmt::ReleaseLoop`] or a [`Stmt::SetView`], which can
        /// only end a play.
        stops: bool,
    },
}

/// One `if CONDITION { ... }` of an `if` chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// A boolean expression.
    pub condition: Expr,
    pub body: Vec<Stmt>,
}

/// A `var` or `let` binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The name, including its `$`.
    pub name: String,
    pub span: Span,
    /// `var` rather than `let`.
    pub mutable: bool,
    /// The type, which is the initializer's.
    pub ty: Type,
    /// The initializer, which only uses bindings declared before this one.
    pub value: Expr,
    /// Other first values that an object's traits give it, which must be the
    /// same as `value`.
    pub others: Vec<Expr>,
    /// The object, or the trait, it belongs to, so its initializer's value
    /// must be known when the game is compiled. `None` for any other
    /// binding.
    pub owner: Option<Owner>,
    /// Whether anything refers to it. This is only worked out for an
    /// object's own, which takes no storage if nothing does.
    pub used: bool,
}

/// The object or trait a binding belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub name: String,
    /// The name in its first declaration.
    pub span: Span,
    /// Every trait it has, directly or through others.
    pub traits: Vec<String>,
}

/// A literal given to a property that a trait declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    /// The property and what gives it, such as "`arrive_x` of object `door`".
    pub name: String,
    /// The digits of an integer, or `None` for a string.
    pub digits: Option<String>,
    pub span: Span,
    /// Where `self.NAME` stands for it. A value that is not valid is only
    /// reported at `span`.
    pub uses: Vec<Span>,
}

/// A binding a statement or expression refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Var {
    /// An index into [`Game::globals`].
    Global(usize),
    /// An index into the [`Room::bindings`] of the room containing the
    /// reference.
    Room(usize),
    /// An index into the [`Room::locals`] or [`Area::locals`] of the room
    /// or area whose handler contains the reference.
    Local(usize),
    /// An area, an index into [`Game::areas`], and an index into its
    /// [`Area::bindings`].
    Area(usize, usize),
}

/// The type of a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Int,
    Bool,
}

impl Type {
    /// The type's name with an article, as in "an integer".
    pub fn noun(self) -> &'static str {
        match self {
            Type::Int => "an integer",
            Type::Bool => "a boolean",
        }
    }
}

/// A well-typed expression. Parentheses are gone: the tree gives the
/// grouping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    /// An integer literal. The decimal digits are kept exactly as written;
    /// the target converts and checks them.
    Int {
        digits: String,
        span: Span,
    },
    Bool {
        value: bool,
        span: Span,
    },
    /// An integer property in a trait by itself: known when the game is
    /// compiled, but different for each object. It is only used in
    /// [`Unattached`] and in a trait's own bindings.
    Given {
        span: Span,
    },
    Var {
        var: Var,
        span: Span,
    },
    /// `!OPERAND`, where the operand is a boolean.
    Not {
        operand: Box<Expr>,
        span: Span,
    },
    /// `LHS OP RHS`. The operands of arithmetic and ordering operators are
    /// integers, those of `&&` and `||` booleans, and those of `==` and
    /// `!=` have the same type.
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        /// The operator.
        op_span: Span,
        /// From the start of `lhs` to the end of `rhs`, including any
        /// parentheses around them.
        span: Span,
    },
    /// `OBJECT.is_in(ROOM)`, `OBJECT.is_in(ego)`, `OBJECT.is_nowhere()` or
    /// `ego.has(OBJECT)`: a boolean, whether a managed object, an index into
    /// [`Game::managed`], is at `location`. It is never known when the game
    /// is compiled.
    IsIn {
        object: usize,
        location: Location,
        /// The whole call.
        span: Span,
    },
    /// `ego.has_loop(LOOP)`: a boolean, whether `ego`'s current view has loop
    /// `number`, which is known when the game is compiled, and which some
    /// view of `ego`'s has. The answer is never known then.
    HasLoop {
        number: Box<Expr>,
        /// The whole call.
        span: Span,
    },
    /// A question about `ego`, such as `ego.x()`, whose answer is never
    /// known when the game is compiled.
    Ego {
        query: EgoQuery,
        /// The whole call.
        span: Span,
    },
    /// The same about an unmanaged object, an index into [`Game::objects`],
    /// such as `gull.x()`. Never [`EgoQuery::HasControl`], and only where the
    /// room has set up its objects. Until an object is shown in a room, its
    /// position is 0, 0.
    Object {
        object: usize,
        query: EgoQuery,
        /// The whole call.
        span: Span,
    },
}

/// What an [`Expr::Ego`] asks, or an [`Expr::Object`] of another object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EgoQuery {
    /// `ego.x()`: the column of its left edge, an integer. Before `ego` is
    /// set up for a room, as in `on draw`, where it is about to be put.
    X,
    /// `ego.y()`: the row of its bottom edge, likewise.
    Y,
    /// `ego.has_control()`: whether the player can move `ego`.
    HasControl,
    /// `ego.walk_blocked()`: whether the last scripted walk ended before it
    /// reached its target. False while one is under way, after one was
    /// cancelled, and before the first.
    WalkBlocked,
    /// `ego.is_facing(DIRECTION)`: whether that is the way the player last
    /// walked `ego`, or `east` if they have not yet.
    IsFacing(Direction),
}

impl EgoQuery {
    pub fn ty(self) -> Type {
        match self {
            EgoQuery::X | EgoQuery::Y => Type::Int,
            EgoQuery::HasControl | EgoQuery::WalkBlocked | EgoQuery::IsFacing(_) => Type::Bool,
        }
    }
}

impl Expr {
    /// The source text the expression comes from, without any parentheses
    /// around the whole expression.
    pub fn span(&self) -> Span {
        match self {
            Expr::Int { span, .. }
            | Expr::Bool { span, .. }
            | Expr::Given { span }
            | Expr::Var { span, .. }
            | Expr::Not { span, .. }
            | Expr::Binary { span, .. }
            | Expr::IsIn { span, .. }
            | Expr::HasLoop { span, .. }
            | Expr::Ego { span, .. }
            | Expr::Object { span, .. } => *span,
        }
    }
}
