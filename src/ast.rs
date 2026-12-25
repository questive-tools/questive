//! Syntax tree for the implemented language subset.

use crate::source::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Object(ObjectDecl),
    /// `trait NAME { ... }`, which holds what an object can, and never has a
    /// modifier.
    Trait(ObjectDecl),
    Room(RoomDecl),
    Area(AreaDecl),
    Picture(ResourceDecl),
    View(ResourceDecl),
    Verb(VerbDecl),
    /// A game-global binding.
    Binding(Binding),
    /// An import, which only the parser produces: loading the program
    /// replaces it by the imported file's declarations (see
    /// [`crate::load`]).
    Use(Use),
}

/// `use NAME::NAME::...;`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    /// The path's names, in order: directories, then the file's name
    /// without its `.qv`.
    pub path: Vec<Ident>,
    /// From `use` to the `;`.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ident {
    /// The name as written. `self.NAME`, a property that a trait declares, is
    /// one name, `self.` included, as it stands for one.
    pub name: String,
    pub span: Span,
}

/// `[managed | unmanaged] object NAME [: TRAIT, ...] { PROPERTY = VALUE; ...
/// BINDING ... $NAME = VALUE; ... on EVENT { ... } ... }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectDecl {
    /// `managed` or `unmanaged`, if written.
    pub modifier: Option<Modifier>,
    pub name: Ident,
    /// The traits it lists, in order.
    pub traits: Vec<Ident>,
    pub properties: Vec<Property>,
    /// The properties it declares, which only a trait can.
    pub declared: Vec<PropertyDecl>,
    pub methods: Vec<Method>,
    /// The object's own bindings, in order.
    pub bindings: Vec<Binding>,
    /// The first values it gives its traits' bindings, in order.
    pub firsts: Vec<FirstValue>,
    /// The `on take` and `on drop` handlers, or any other event, which the
    /// checker reports.
    pub handlers: Vec<Handler>,
}

/// `method NAME() { STATEMENT ... }` in an object or a trait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub name: Ident,
    pub body: Vec<Stmt>,
}

/// `property NAME : TYPE [= VALUE];`: a property that each object with the
/// trait has a value for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyDecl {
    pub name: Ident,
    pub ty: PropertyType,
    /// The value for objects that are given no other.
    pub value: Option<Expr>,
}

/// The type of a property that a trait declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyType {
    Object,
    Room,
    View,
    String,
    Integer,
}

impl PropertyType {
    pub const ALL: [PropertyType; 5] = [
        PropertyType::Object,
        PropertyType::Room,
        PropertyType::View,
        PropertyType::String,
        PropertyType::Integer,
    ];

    /// The type as written.
    pub fn name(self) -> &'static str {
        match self {
            PropertyType::Object => "object",
            PropertyType::Room => "room",
            PropertyType::View => "view",
            PropertyType::String => "string",
            PropertyType::Integer => "integer",
        }
    }

    /// The type with its article.
    pub fn noun(self) -> &'static str {
        match self {
            PropertyType::Object => "an object",
            PropertyType::Room => "a room",
            PropertyType::View => "a view",
            PropertyType::String => "a string",
            PropertyType::Integer => "an integer",
        }
    }
}

/// `$NAME = VALUE;` directly in an object or a trait: another first value
/// for a binding one of its traits declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstValue {
    /// The binding's name, including its `$`.
    pub name: Ident,
    pub value: Expr,
}

/// The `managed` or `unmanaged` before `object`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modifier {
    pub managed: bool,
    pub span: Span,
}

impl Modifier {
    /// The modifier as written.
    pub fn word(self) -> &'static str {
        if self.managed { "managed" } else { "unmanaged" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    pub name: Ident,
    pub value: Expr,
    /// The values after the first in a list, `PROPERTY = A, B, ...;`, which
    /// only `words` and a verb's `grammar` take.
    pub more: Vec<Expr>,
}

/// `verb NAME { grammar = SENTENCE, ...; default { ... } }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerbDecl {
    pub name: Ident,
    /// `grammar`, any number of times, or any other property, which the
    /// checker reports.
    pub properties: Vec<Property>,
    /// The `default` blocks. A verb has one, which the checker enforces.
    pub defaults: Vec<DefaultBlock>,
}

/// `default { ... }` in a verb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultBlock {
    /// The word `default`.
    pub span: Span,
    pub body: Vec<Stmt>,
}

/// `room NAME { PROPERTY = VALUE; ... BINDING ... on EVENT { ... } ... }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomDecl {
    pub name: Ident,
    pub properties: Vec<Property>,
    /// Bindings declared directly in the room, in order.
    pub bindings: Vec<Binding>,
    pub handlers: Vec<Handler>,
}

/// `area NAME { ... }`: a scope shared by the rooms declared in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaDecl {
    pub name: Ident,
    /// The area's bindings, rooms and nested areas, in declaration order.
    pub items: Vec<Item>,
    pub handlers: Vec<Handler>,
}

/// `var $NAME = VALUE;` or `let $NAME = VALUE;`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The `var` or `let` keyword.
    pub keyword: Span,
    /// Whether it was declared with `var`.
    pub mutable: bool,
    /// The variable's name, including its `$`.
    pub name: Ident,
    pub value: Expr,
}

/// A resource declaration: `picture NAME { PROPERTY = VALUE; ... }` or
/// `view NAME { ... }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceDecl {
    pub name: Ident,
    pub properties: Vec<Property>,
}

/// `on EVENT { STATEMENT ... }`, or `on EVENT(ARGUMENT, ...) { ... }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handler {
    /// The `on` keyword.
    pub on: Span,
    pub event: Ident,
    /// The parenthesized arguments, if written, as `on key(F6)` has.
    pub args: Option<HandlerArgs>,
    pub body: Vec<Stmt>,
}

/// The arguments of a handler, such as `(F6)` in `on key(F6)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandlerArgs {
    pub values: Vec<Expr>,
    /// From the opening parenthesis to the closing one.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stmt {
    Call(Call),
    /// `OBJECT.METHOD(ARGUMENT, ...);`
    Method(MethodCall),
    /// `TRAIT::METHOD();`
    Supplied(SuppliedCall),
    Assign(Assign),
    /// `PROPERTY = VALUE;`: an assignment to a property of the room, such
    /// as its `picture`.
    SetProperty(Property),
    If(If),
    /// A `var` or `let` declaration in a block.
    Binding(Binding),
    /// A standalone block, `{ ... }`.
    Block(Block),
    /// `with OBJECT.METHOD { ... }`
    With(With),
}

/// A standalone block statement: `{ STATEMENT ... }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The opening `{`.
    pub open: Span,
    pub body: Vec<Stmt>,
}

/// A `with` statement: `with OBJECT.METHOD { STATEMENT ... }`. The only one
/// is `with ego.suspend_control { ... }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct With {
    pub receiver: Ident,
    pub method: Ident,
    pub body: Vec<Stmt>,
    /// From `with` to the method's name.
    pub span: Span,
}

/// `$NAME OP VALUE;` or `OBJECT.$NAME OP VALUE;`, where `OP` is `=` or a
/// compound assignment such as `+=`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assign {
    /// The object whose binding it is, if it is named.
    pub object: Option<Ident>,
    /// The variable, including its `$`.
    pub target: Ident,
    /// The operator a compound assignment applies, or `None` for `=`.
    pub op: Option<BinaryOp>,
    pub op_span: Span,
    pub value: Expr,
}

impl Assign {
    /// What is assigned to, with its object if that is named.
    pub fn target_span(&self) -> Span {
        match &self.object {
            Some(object) => object.span.to(self.target.span),
            None => self.target.span,
        }
    }
}

/// `if CONDITION { ... }`, then any number of `else if CONDITION { ... }`,
/// then optionally `else { ... }`. The chain is a list, not nested, so a long
/// chain does not make the tree deep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct If {
    /// The `if` branch, then each `else if` branch, in order.
    pub branches: Vec<Branch>,
    /// The body of the final `else`, if any.
    pub otherwise: Option<Vec<Stmt>>,
}

/// One `if CONDITION { ... }` of an [`If`] chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// The `if` keyword.
    pub keyword: Span,
    pub condition: Expr,
    pub body: Vec<Stmt>,
}

/// A function call statement: `NAME(ARGUMENT, ...);`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub callee: Ident,
    pub args: Vec<Expr>,
    /// From the function name to the closing parenthesis.
    pub span: Span,
}

/// A call to a method of a named object, as a statement or, for a method
/// that returns a value, an expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodCall {
    pub receiver: Ident,
    pub method: Ident,
    pub args: Vec<Expr>,
    /// From the receiver to the closing parenthesis.
    pub span: Span,
}

/// A call to the method that a trait supplies, on the current object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuppliedCall {
    pub supplier: Ident,
    pub method: Ident,
    pub args: Vec<Expr>,
    /// From the trait's name to the closing parenthesis.
    pub span: Span,
}

/// Text written in a string literal, with its escapes replaced by the
/// characters they stand for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    /// Where each character of `text` comes from, in order: an escape's
    /// covers both its characters.
    pub spans: Vec<Span>,
}

impl Written {
    /// Text written without escapes, starting at byte offset `start`.
    pub fn plain(text: &str, start: usize) -> Self {
        Written {
            text: text.to_string(),
            spans: text
                .char_indices()
                .map(|(i, c)| Span::new(start + i, start + i + c.len_utf8()))
                .collect(),
        }
    }
}

/// A part of a string literal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StrPart {
    Text(Written),
    /// `$name` or `${name}`: the binding's name, with its `$`, and the
    /// interpolation's span, including any braces.
    Var(Ident),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    /// A string literal: its text and interpolations, in order.
    Str {
        parts: Vec<StrPart>,
        span: Span,
    },
    /// An integer literal, kept as its decimal digits: the language has no
    /// integer range of its own, so each use converts and checks it.
    Int {
        digits: String,
        span: Span,
    },
    Name(Ident),
    /// `self.NAME` of an integer or string property in a trait checked by
    /// itself, whose value depends on the object. The parser never makes one.
    Given {
        name: Ident,
        ty: PropertyType,
    },
    /// `true` or `false`.
    Bool {
        value: bool,
        span: Span,
    },
    /// A variable, including its `$`.
    Var(Ident),
    /// `OBJECT.$NAME`: a binding of an object, whose name includes its `$`.
    ObjectVar {
        object: Ident,
        name: Ident,
    },
    /// `!OPERAND`
    Not {
        op_span: Span,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        op_span: Span,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// `( EXPR )`
    Group {
        inner: Box<Expr>,
        span: Span,
    },
    /// `OBJECT.METHOD(ARGUMENT, ...)`
    Method(MethodCall),
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Str { span, .. }
            | Expr::Int { span, .. }
            | Expr::Bool { span, .. }
            | Expr::Group { span, .. } => *span,
            Expr::Name(ident) | Expr::Var(ident) | Expr::Given { name: ident, .. } => ident.span,
            Expr::Not { op_span, operand } => op_span.to(operand.span()),
            Expr::Method(call) => call.span,
            Expr::ObjectVar { object, name } => object.span.to(name.span),
            Expr::Binary { lhs, rhs, .. } => lhs.span().to(rhs.span()),
        }
    }
}

/// A binary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Rem => "%",
            BinaryOp::Eq => "==",
            BinaryOp::Ne => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::Le => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::Ge => ">=",
            BinaryOp::And => "&&",
            BinaryOp::Or => "||",
        }
    }
}
