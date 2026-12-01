//! The engine-independent semantic representation of a checked game.
//!
//! Target backends lower this representation; it holds no AGI-specific
//! details. Text stays Unicode until target-specific encoding.

use crate::source::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// Rooms in declaration order.
    pub rooms: Vec<Room>,
    /// Index into `rooms` of the room containing `ego` at the start.
    pub start_room: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub name: String,
    pub span: Span,
    /// Statements of the `on enter` handler, in order.
    pub on_enter: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stmt {
    /// Display literal text and wait for the player to dismiss it.
    Print { text: String, span: Span },
    /// End the game immediately.
    Quit { span: Span },
}
