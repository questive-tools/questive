//! Bindings: their scopes, mutability and initializers, and the types of the
//! expressions that use them.
//!
//! A binding is visible from the end of its declaration to the end of its
//! scope: the game for a global binding, its room for a room binding. Source
//! positions decide visibility, so a binding is not visible in a handler
//! written before it, or in its own initializer.

use crate::ast::{self, BinaryOp, Ident};
use crate::diagnostic::Diagnostic;
use crate::game::{Binding, Expr, Type, Var};
use crate::source::Span;

/// A declared binding, as the checker sees it.
struct Decl<'a> {
    name: &'a str,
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

impl<'a> Decl<'a> {
    /// A binding whose initializer has not been checked yet.
    fn new(binding: &'a ast::Binding) -> Self {
        Decl {
            name: &binding.name.name,
            span: binding.name.span,
            keyword: binding.keyword,
            mutable: binding.mutable,
            ty: None,
            visible_from: binding.value.span().end,
        }
    }
}

/// The bindings declared so far: the game's, and those of the room being
/// checked, if any.
#[derive(Default)]
pub struct Scope<'a> {
    globals: Vec<Decl<'a>>,
    /// The bindings of the room being checked.
    room: Vec<Decl<'a>>,
    /// The name of the room being checked.
    room_name: Option<&'a str>,
    /// The bindings of every room, by room name, for notes about a binding
    /// used outside its room.
    others: Vec<(&'a str, Vec<(&'a str, Span)>)>,
}

impl<'a> Scope<'a> {
    /// Records every room's binding names, for notes about bindings used
    /// outside their room.
    pub fn set_rooms(&mut self, rooms: &[&'a ast::RoomDecl]) {
        self.others = rooms
            .iter()
            .map(|room| {
                let names = room
                    .bindings
                    .iter()
                    .map(|binding| (binding.name.name.as_str(), binding.name.span))
                    .collect();
                (room.name.name.as_str(), names)
            })
            .collect();
    }

    /// Checks a game-global binding and declares it. Global bindings must be
    /// declared in source order.
    pub fn global(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        if let Some(first) = self.globals.iter().find(|d| d.name == binding.name.name) {
            diagnostics.push(redeclared(&binding.name, first.span));
        }
        // Declared first, so that a use in its own initializer is explained.
        self.globals.push(Decl::new(binding));
        let checked = self.initializer(binding, diagnostics);
        self.globals.last_mut().unwrap().ty = checked.as_ref().map(|(_, ty)| *ty);
        checked.map(|(value, ty)| new_binding(binding, ty, value))
    }

    /// Starts checking the room named `name`, whose bindings are then
    /// declared with [`Scope::room_binding`].
    pub fn enter_room(&mut self, name: &'a str) {
        self.room.clear();
        self.room_name = Some(name);
    }

    /// Checks a binding of the current room and declares it. A room's
    /// bindings must be declared in source order.
    pub fn room_binding(
        &mut self,
        binding: &'a ast::Binding,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Binding> {
        let name = &binding.name;
        if let Some(first) = self.room.iter().find(|d| d.name == name.name) {
            diagnostics.push(redeclared(name, first.span));
        } else if let Some(global) = self
            .globals
            .iter()
            .find(|d| d.name == name.name && d.visible_from <= name.span.start)
        {
            diagnostics.push(
                Diagnostic::error("shadowing is not supported yet")
                    .with_span(name.span)
                    .with_note_at(
                        global.span,
                        format!("the global variable `{}` is declared here", name.name),
                    )
                    .with_note("a room variable cannot have the name of a global variable yet"),
            );
        }
        self.room.push(Decl::new(binding));
        let checked = self.initializer(binding, diagnostics);
        self.room.last_mut().unwrap().ty = checked.as_ref().map(|(_, ty)| *ty);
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
    ) -> Option<(Var, &Decl<'a>)> {
        let at = name.span.start;
        let visible = |decl: &&Decl| decl.name == name.name && decl.visible_from <= at;
        let found = match self.room.iter().position(|d| visible(&d)) {
            Some(index) => Some((Var::Room(index), &self.room[index])),
            None => self
                .globals
                .iter()
                .position(|d| visible(&d))
                .map(|index| (Var::Global(index), &self.globals[index])),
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
        let later = self
            .room
            .iter()
            .chain(&self.globals)
            .find(|d| d.name == name.name);
        if let Some(decl) = later {
            return if decl.span.start < at {
                error.with_note("a variable cannot be used in its own initializer")
            } else {
                error
                    .with_note_at(
                        decl.span,
                        format!("`{}` is declared later, here", name.name),
                    )
                    .with_note("a variable can only be used after its declaration")
            };
        }
        let elsewhere = self.others.iter().find_map(|(room, names)| {
            let (_, span) = names.iter().find(|(n, _)| *n == name.name)?;
            (Some(*room) != self.room_name).then_some((room, span))
        });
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
                let (checked, ty) = self.typed(operand, context, diagnostics)?;
                if ty != Type::Bool {
                    diagnostics.push(
                        mismatch(operand.span(), Type::Bool, ty).with_note("`!` takes a boolean"),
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
            ast::Expr::Binary {
                op,
                op_span,
                lhs,
                rhs,
            } => {
                let left = self.typed(lhs, context, diagnostics);
                let right = self.typed(rhs, context, diagnostics);
                let (operands, result) = match op {
                    BinaryOp::Add
                    | BinaryOp::Sub
                    | BinaryOp::Mul
                    | BinaryOp::Div
                    | BinaryOp::Rem => (Some(Type::Int), Type::Int),
                    BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                        (Some(Type::Int), Type::Bool)
                    }
                    BinaryOp::And | BinaryOp::Or => (Some(Type::Bool), Type::Bool),
                    BinaryOp::Eq | BinaryOp::Ne => (None, Type::Bool),
                };
                let mut ok = true;
                if let Some(want) = operands {
                    let noun = if want == Type::Int {
                        "integers"
                    } else {
                        "booleans"
                    };
                    for (side, checked) in [(lhs, &left), (rhs, &right)] {
                        if let Some((_, ty)) = checked
                            && *ty != want
                        {
                            diagnostics.push(
                                mismatch(side.span(), want, *ty)
                                    .with_note(format!("`{}` takes {noun}", op.symbol())),
                            );
                            ok = false;
                        }
                    }
                }
                let (Some((left, left_ty)), Some((right, right_ty))) = (left, right) else {
                    return None;
                };
                if operands.is_none() && left_ty != right_ty {
                    diagnostics.push(
                        Diagnostic::error(format!(
                            "`{}` cannot compare {} with {}",
                            op.symbol(),
                            left_ty.noun(),
                            right_ty.noun()
                        ))
                        .with_span(*op_span)
                        .with_note("both sides of a comparison must have the same type"),
                    );
                    ok = false;
                }
                ok.then(|| {
                    (
                        Expr::Binary {
                            op: *op,
                            lhs: Box::new(left),
                            rhs: Box::new(right),
                            op_span: *op_span,
                        },
                        result,
                    )
                })
            }
            ast::Expr::Str { span, .. } => {
                diagnostics.push(
                    Diagnostic::error("expected an integer or a boolean, found a string literal")
                        .with_span(*span)
                        .with_note("strings can only be printed so far"),
                );
                None
            }
            ast::Expr::Name(name) => {
                diagnostics.push(
                    Diagnostic::error(format!("`{}` is not a value", name.name))
                        .with_span(name.span)
                        .with_note("values are integers, `true`, `false` and variables, whose names start with `$`"),
                );
                None
            }
        }
    }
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
