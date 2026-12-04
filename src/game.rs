//! The engine-independent semantic representation of a checked game.
//!
//! Target backends lower this representation; it holds no AGI-specific
//! details. Text stays Unicode until target-specific encoding. Resource file
//! contents are target-native data that the checker reads but does not
//! interpret; the target validates them.

use crate::source::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// Rooms in declaration order.
    pub rooms: Vec<Room>,
    /// Pictures in declaration order, including unused ones.
    pub pictures: Vec<Resource>,
    /// Views in declaration order, including unused ones.
    pub views: Vec<Resource>,
    /// Index into `rooms` of the room containing `ego` at the start.
    pub start_room: usize,
    /// Index into `views` of the view showing `ego`, if it has one.
    pub ego_view: Option<usize>,
    /// Where `ego` is when the game starts. A game whose `ego` has a view
    /// always has one.
    pub ego_position: Option<Position>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub name: String,
    pub span: Span,
    /// Index into `pictures` of the picture shown when the room is entered.
    pub picture: Option<usize>,
    /// Where `ego` goes when it walks off each edge of the room that has an
    /// exit, in declaration order.
    pub exits: Vec<Exit>,
    /// Statements of the `on enter` handler, in order.
    pub on_enter: Vec<Stmt>,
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

/// An imported resource: a picture or a view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub name: String,
    /// The `file` path as written in the source.
    pub path: String,
    /// The string literal giving the path, including its quotes. Problems
    /// with the file's contents are reported here.
    pub path_span: Span,
    /// The file's contents.
    pub data: Vec<u8>,
    /// Whether anything refers to the resource. An unused resource is
    /// still validated, but not packaged.
    pub used: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stmt {
    /// Display literal text and wait for the player to dismiss it.
    Print { text: String, span: Span },
    /// End the game immediately.
    Quit { span: Span },
}
