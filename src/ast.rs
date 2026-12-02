//! Syntax tree for the implemented language subset.

use crate::source::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Object(ObjectDecl),
    Room(RoomDecl),
    Picture(ResourceDecl),
    View(ResourceDecl),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

/// `object NAME { PROPERTY = VALUE; ... }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectDecl {
    pub name: Ident,
    pub properties: Vec<Property>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    pub name: Ident,
    pub value: Expr,
}

/// `room NAME { PROPERTY = VALUE; ... on EVENT { ... } ... }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomDecl {
    pub name: Ident,
    pub properties: Vec<Property>,
    pub handlers: Vec<Handler>,
}

/// A resource declaration: `picture NAME { PROPERTY = VALUE; ... }` or
/// `view NAME { ... }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceDecl {
    pub name: Ident,
    pub properties: Vec<Property>,
}

/// `on EVENT { STATEMENT ... }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handler {
    /// The `on` keyword.
    pub on: Span,
    pub event: Ident,
    pub body: Vec<Call>,
}

/// A function call statement: `NAME(ARGUMENT, ...);`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub callee: Ident,
    pub args: Vec<Expr>,
    /// From the function name to the closing parenthesis.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    /// A string literal, without its quotes.
    Str {
        value: String,
        span: Span,
    },
    /// An integer literal. A value too large for `u64` is stored as
    /// `u64::MAX`; no target accepts such a value, and the language does not
    /// yet limit integers itself.
    Int {
        value: u64,
        span: Span,
    },
    Name(Ident),
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Str { span, .. } | Expr::Int { span, .. } => *span,
            Expr::Name(ident) => ident.span,
        }
    }
}
