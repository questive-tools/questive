//! Bindings: their scopes, mutability and initializers, and the types of the
//! expressions that use them.
//!
//! A binding is visible from the end of its declaration to the end of its
//! scope: the game for a global binding, its room for a room binding. Source
//! positions decide visibility, so a binding is not visible in a handler
//! written before it, or in its own initializer.

use std::collections::HashMap;

use crate::ast::{self, BinaryOp, Ident, Item, Program};
use crate::diagnostic::Diagnostic;
use crate::game::{Binding, Expr, Type, Var};
use crate::source::Span;

/// A declared binding, as the checker sees it.
struct Decl {
    /// The name, including its `$`.
    span: Span,
    /// The `var` or `let` keyword.
    keyword: Span,
    mutable: bool,
    /// The type, or `None` if the initializer has an error, which has been
    /// reported. Uses of the binding are then not type checked, to avoid
    /// cascading errors.
    ty: Option<Type>,
    /// Where the binding becomes visible: the end of its declaration.
    visible_from: usize,
}

impl Decl {
    /// A binding whose initializer has not been checked yet.
    fn new(binding: &ast::Binding) -> Self {
        Decl {
            span: binding.name.span,
            keyword: binding.keyword,
            mutable: binding.mutable,
            ty: None,
            visible_from: binding.value.span().end,
        }
    }
}

/// The bindings of one scope. The list keeps declaration order, which gives
/// the bindings' indexes; the maps find them by name in constant time.
#[derive(Default)]
struct Bindings<'a> {
    /// The bindings checked so far, in declaration order.
    list: Vec<Decl>,
    /// Indexes into `list` by name. A name declared more than once keeps
    /// its first declaration.
    index: HashMap<&'a str, usize>,
    /// Every binding of the scope, checked or not, by name: the first
    /// declaration's name. This explains uses before a declaration.
    declared: HashMap<&'a str, Span>,
}

impl<'a> Bindings<'a> {
    /// A scope that will declare `bindings`, in order.
    fn new(bindings: impl IntoIterator<Item = &'a ast::Binding>) -> Self {
        let mut declared = HashMap::new();
        for binding in bindings {
            declared
                .entry(binding.name.name.as_str())
                .or_insert(binding.name.span);
        }
        Bindings {
            declared,
            ..Bindings::default()
        }
    }

    /// The index of the binding named `name` that is visible at `at`.
    fn visible(&self, name: &str, at: usize) -> Option<usize> {
        self.index
            .get(name)
            .copied()
            .filter(|&index| self.list[index].visible_from <= at)
    }

    /// Declares `binding`, whose initializer has not been checked yet.
    /// Returns the first declaration's name if the name is declared again.
    fn declare(&mut self, binding: &'a ast::Binding) -> Option<Span> {
        let first = self
            .index
            .get(binding.name.name.as_str())
            .map(|&i| self.list[i].span);
        self.index
            .entry(&binding.name.name)
            .or_insert(self.list.len());
        self.list.push(Decl::new(binding));
        first
    }

    /// Sets the type of the binding declared last.
    fn set_last_type(&mut self, ty: Option<Type>) {
        self.list.last_mut().expect("a declared binding").ty = ty;
    }
}

/// The bindings declared so far: the game's, and those of the room being
/// checked, if any.
pub struct Scope<'a> {
    globals: Bindings<'a>,
    /// The bindings of the room being checked.
    room: Bindings<'a>,
    /// The name of the room being checked.
    room_name: Option<&'a str>,
    /// For each room binding name, the first two rooms declaring it, and
    /// where, for notes about a binding used outside its room. Two are
    /// enough to find one that is not the current room.
    rooms: HashMap<&'a str, [Option<(&'a str, Span)>; 2]>,
}

impl<'a> Scope<'a> {
    /// A scope for checking `program`, which has no bindings declared yet.
    pub fn new(program: &'a Program) -> Self {
        let globals = program.items.iter().filter_map(|item| match item {
            Item::Binding(binding) => Some(binding),
            Item::Object(_) | Item::Room(_) | Item::Picture(_) | Item::View(_) => None,
        });
        let mut rooms: HashMap<&str, [Option<(&str, Span)>; 2]> = HashMap::new();
        for item in &program.items {
            let Item::Room(room) = item else { continue };
            for binding in &room.bindings {
                let found = rooms.entry(&binding.name.name).or_default();
                let place = Some((room.name.name.as_str(), binding.name.span));
                match found {
                    [None, _] => found[0] = place,
                    [Some((first, _)), None] if *first != room.name.name => found[1] = place,
                    _ => {}
                }
            }
        }
        Scope {
            globals: Bindings::new(globals),
            room: Bindings::default(),
            room_name: None,
            rooms,
        }
    }

    /// Checks a game-global binding and declares it. Global bindings must be
    /// declared in source order.
    pub fn global(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        // Declared first, so that a use in its own initializer is explained.
        if let Some(first) = self.globals.declare(binding) {
            diagnostics.push(redeclared(&binding.name, first));
        }
        let checked = self.initializer(binding, diagnostics);
        self.globals
            .set_last_type(checked.as_ref().map(|(_, ty)| *ty));
        checked.map(|(value, ty)| new_binding(binding, ty, value))
    }

    /// Starts checking `room`, whose bindings are then declared with
    /// [`Scope::room_binding`].
    pub fn enter_room(&mut self, room: &'a ast::RoomDecl) {
        self.room = Bindings::new(&room.bindings);
        self.room_name = Some(&room.name.name);
    }

    /// Checks a binding of the current room and declares it. A room's
    /// bindings must be declared in source order.
    pub fn room_binding(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        let name = &binding.name;
        if let Some(first) = self.room.declare(binding) {
            diagnostics.push(redeclared(name, first));
        } else if let Some(global) = self.globals.visible(&name.name, name.span.start) {
            diagnostics.push(
                Diagnostic::error("shadowing is not supported yet")
                    .with_span(name.span)
                    .with_note_at(
                        self.globals.list[global].span,
                        format!("the global variable `{}` is declared here", name.name),
                    )
                    .with_note("a room variable cannot have the name of a global variable yet"),
            );
        }
        let checked = self.initializer(binding, diagnostics);
        self.room.set_last_type(checked.as_ref().map(|(_, ty)| *ty));
        checked.map(|(value, ty)| new_binding(binding, ty, value))
    }

    fn initializer(
        &self,
        binding: &ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        let context = if binding.mutable {
            Context::VarInitializer
        } else {
            Context::LetInitializer
        };
        self.typed(&binding.value, context, diagnostics)
    }

    /// Checks an expression in a handler, which must have type `want`.
    /// `why` explains the requirement, in a note.
    pub fn expect(
        &self,
        expr: &ast::Expr,
        want: Type,
        why: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Expr> {
        let (checked, ty) = self.typed(expr, Context::Handler, diagnostics)?;
        if ty != want {
            diagnostics.push(mismatch(expr.span(), want, ty).with_note(why));
            return None;
        }
        Some(checked)
    }

    /// Checks an assignment statement in a handler.
    pub fn assign(
        &self,
        assign: &ast::Assign,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Var, Expr)> {
        let target = &assign.target;
        let found = self.lookup(target, Context::Handler, diagnostics);
        let value = self.typed(&assign.value, Context::Handler, diagnostics);
        let (var, decl) = found?;
        if !decl.mutable {
            diagnostics.push(
                Diagnostic::error(format!("cannot assign to `{}`", target.name))
                    .with_span(target.span)
                    .with_note_at(
                        decl.keyword,
                        "it is declared with `let`, so it is immutable",
                    )
                    .with_note("declare it with `var` to be able to assign to it"),
            );
            return None;
        }
        let ty = decl.ty?;
        if let Some(op) = assign.op
            && ty != Type::Int
        {
            diagnostics.push(
                Diagnostic::error(format!(
                    "`{}=` takes integers, but `{}` is {}",
                    op.symbol(),
                    target.name,
                    ty.noun()
                ))
                .with_span(assign.op_span)
                .with_note_at(decl.span, "declared here"),
            );
            return None;
        }
        let (value, value_ty) = value?;
        if value_ty != ty {
            diagnostics.push(
                mismatch(assign.value.span(), ty, value_ty)
                    .with_note_at(decl.span, format!("`{}` is {}", target.name, ty.noun())),
            );
            return None;
        }
        Some((var, value))
    }

    /// Finds the binding `name` refers to.
    fn lookup(
        &self,
        name: &Ident,
        context: Context,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Var, &Decl)> {
        let at = name.span.start;
        let found = match self.room.visible(&name.name, at) {
            Some(index) => Some((Var::Room(index), &self.room.list[index])),
            None => self
                .globals
                .visible(&name.name, at)
                .map(|index| (Var::Global(index), &self.globals.list[index])),
        };
        let Some((var, decl)) = found else {
            diagnostics.push(self.not_found(name));
            return None;
        };
        if context == Context::LetInitializer && decl.mutable {
            diagnostics.push(
                Diagnostic::error(format!(
                    "the initializer of a `let` cannot use the `var` `{}`",
                    name.name
                ))
                .with_span(name.span)
                .with_note_at(decl.keyword, "declared with `var` here")
                .with_note("a `let` initializer can only use `let` variables"),
            );
            return None;
        }
        Some((var, decl))
    }

    fn not_found(&self, name: &Ident) -> Diagnostic {
        let error =
            Diagnostic::error(format!("cannot find variable `{}`", name.name)).with_span(name.span);
        let at = name.span.start;
        let declared = self
            .room
            .declared
            .get(name.name.as_str())
            .or_else(|| self.globals.declared.get(name.name.as_str()));
        if let Some(&span) = declared {
            // A binding declared before the use, but not visible there, is
            // being declared.
            return if span.start < at {
                error.with_note("a variable cannot be used in its own initializer")
            } else {
                error
                    .with_note_at(span, format!("`{}` is declared later, here", name.name))
                    .with_note("a variable can only be used after its declaration")
            };
        }
        let elsewhere = self
            .rooms
            .get(name.name.as_str())
            .into_iter()
            .flatten()
            .flatten()
            .find(|(room, _)| Some(*room) != self.room_name);
        match elsewhere {
            Some((room, span)) => error
                .with_note_at(
                    *span,
                    format!("a variable `{}` is declared in room `{room}`", name.name),
                )
                .with_note("a room variable can only be used in its own room"),
            None => error,
        }
    }

    /// Checks an expression and finds its type. Returns `None` if it has an
    /// error, which has been reported.
    fn typed(
        &self,
        expr: &ast::Expr,
        context: Context,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        match expr {
            ast::Expr::Int { digits, span } => Some((
                Expr::Int {
                    digits: digits.clone(),
                    span: *span,
                },
                Type::Int,
            )),
            ast::Expr::Bool { value, span } => Some((
                Expr::Bool {
                    value: *value,
                    span: *span,
                },
                Type::Bool,
            )),
            ast::Expr::Var(name) => {
                let (var, decl) = self.lookup(name, context, diagnostics)?;
                Some((
                    Expr::Var {
                        var,
                        span: name.span,
                    },
                    decl.ty?,
                ))
            }
            ast::Expr::Group { inner, .. } => self.typed(inner, context, diagnostics),
            ast::Expr::Not { op_span, operand } => {
                self.not(*op_span, operand, context, diagnostics)
            }
            ast::Expr::Binary {
                op,
                op_span,
                lhs,
                rhs,
            } => self.binary(*op, *op_span, lhs, rhs, context, diagnostics),
            ast::Expr::Str { span, .. } => {
                not_a_value(diagnostics, *span, None);
                None
            }
            ast::Expr::Name(name) => {
                not_a_value(diagnostics, name.span, Some(&name.name));
                None
            }
        }
    }

    // Expressions are checked recursively, as deeply as the parser allows,
    // so the recursive functions keep their stack frames small: errors are
    // built in separate functions.

    fn not(
        &self,
        op_span: Span,
        operand: &ast::Expr,
        context: Context,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        let (checked, ty) = self.typed(operand, context, diagnostics)?;
        if ty != Type::Bool {
            wrong_operand(
                diagnostics,
                operand.span(),
                Type::Bool,
                ty,
                "`!` takes a boolean",
            );
            return None;
        }
        Some((
            Expr::Not {
                operand: Box::new(checked),
                span: op_span.to(operand.span()),
            },
            Type::Bool,
        ))
    }

    fn binary(
        &self,
        op: BinaryOp,
        op_span: Span,
        lhs: &ast::Expr,
        rhs: &ast::Expr,
        context: Context,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<(Expr, Type)> {
        let left = self.typed(lhs, context, diagnostics);
        let right = self.typed(rhs, context, diagnostics);
        let (operands, result) = match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                (Some(Type::Int), Type::Int)
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                (Some(Type::Int), Type::Bool)
            }
            BinaryOp::And | BinaryOp::Or => (Some(Type::Bool), Type::Bool),
            BinaryOp::Eq | BinaryOp::Ne => (None, Type::Bool),
        };
        let mut ok = true;
        if let Some(want) = operands {
            for (side, checked) in [(lhs, &left), (rhs, &right)] {
                if let Some((_, ty)) = checked
                    && *ty != want
                {
                    wrong_operand_of(diagnostics, side.span(), want, *ty, op);
                    ok = false;
                }
            }
        }
        let (Some((left, left_ty)), Some((right, right_ty))) = (left, right) else {
            return None;
        };
        if operands.is_none() && left_ty != right_ty {
            different_types(diagnostics, op, op_span, left_ty, right_ty);
            ok = false;
        }
        ok.then(|| {
            (
                Expr::Binary {
                    op,
                    lhs: Box::new(left),
                    rhs: Box::new(right),
                    op_span,
                    span: lhs.span().to(rhs.span()),
                },
                result,
            )
        })
    }
}

#[cold]
#[inline(never)]
fn wrong_operand(
    diagnostics: &mut Vec<Diagnostic>,
    span: Span,
    want: Type,
    found: Type,
    why: &str,
) {
    diagnostics.push(mismatch(span, want, found).with_note(why));
}

#[cold]
#[inline(never)]
fn wrong_operand_of(
    diagnostics: &mut Vec<Diagnostic>,
    span: Span,
    want: Type,
    found: Type,
    op: BinaryOp,
) {
    let noun = if want == Type::Int {
        "integers"
    } else {
        "booleans"
    };
    let why = format!("`{}` takes {noun}", op.symbol());
    wrong_operand(diagnostics, span, want, found, &why);
}

#[cold]
#[inline(never)]
fn different_types(
    diagnostics: &mut Vec<Diagnostic>,
    op: BinaryOp,
    op_span: Span,
    left: Type,
    right: Type,
) {
    diagnostics.push(
        Diagnostic::error(format!(
            "`{}` cannot compare {} with {}",
            op.symbol(),
            left.noun(),
            right.noun()
        ))
        .with_span(op_span)
        .with_note("both sides of a comparison must have the same type"),
    );
}

/// Reports a string literal, if `name` is `None`, or a bare name used as a
/// value.
#[cold]
#[inline(never)]
fn not_a_value(diagnostics: &mut Vec<Diagnostic>, span: Span, name: Option<&str>) {
    diagnostics.push(match name {
        None => Diagnostic::error("expected an integer or a boolean, found a string literal")
            .with_span(span)
            .with_note("strings can only be printed so far"),
        Some(name) => Diagnostic::error(format!("`{name}` is not a value"))
            .with_span(span)
            .with_note(
                "values are integers, `true`, `false` and variables, whose names start with `$`",
            ),
    });
}

/// Where an expression is, which decides which bindings it may use.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    /// In a `var` initializer, which may use any binding it can see.
    VarInitializer,
    /// In a `let` initializer, which may only use `let` bindings.
    LetInitializer,
    /// In a handler.
    Handler,
}

fn new_binding(binding: &ast::Binding, ty: Type, value: Expr) -> Binding {
    Binding {
        name: binding.name.name.clone(),
        span: binding.name.span,
        mutable: binding.mutable,
        ty,
        value,
    }
}

fn redeclared(name: &Ident, first: Span) -> Diagnostic {
    Diagnostic::error(format!("`{}` is declared more than once", name.name))
        .with_span(name.span)
        .with_note_at(first, "first declared here")
}

fn mismatch(span: Span, want: Type, found: Type) -> Diagnostic {
    Diagnostic::error(format!("expected {}, found {}", want.noun(), found.noun())).with_span(span)
}
