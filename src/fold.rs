//! Constant folding: works out every compile-time-known value, as defined in
//! `docs/DESIGN.md`, and checks it against the target's integer range.
//!
//! Known values are integer and boolean literals, `let` bindings with known
//! initializers, in any scope, and operators applied to known values. A `var` binding is
//! never known, so its run-time arithmetic is left to the target. Values are exact
//! while they are worked out: a known value outside the target's range, at
//! any step, is a source-located error rather than being wrapped. A known
//! zero divisor is an error too.
//!
//! Folding keeps the evaluation order. The right operand of `&&` and `||`
//! is only checked when it may be evaluated, so in `false && $x / 0 > 1`
//! the division is not an error. Statements are always checked, even in a
//! branch whose condition is known to be false.

use std::collections::HashMap;

use crate::diagnostic::Diagnostic;
use crate::game::{
    BinaryOp, Binding, Branch, CommandHandler, Expr, Game, Local, Owner, Segment, Stmt, Text, Var,
    VerbHandler,
};
use crate::source::Span;

/// The target's integers: from 0 to `max`.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// At most `u32::MAX`, so that exact products of in-range values fit
    /// in an `i128`.
    pub max: u32,
    /// The target's name, for diagnostics.
    pub target: &'static str,
    /// The most loops any view `ego` can have has, if that is known.
    pub ego_loops: Option<u32>,
    /// The same if `ego` could also have the views that code which nothing
    /// runs gives it, for checking that code.
    pub unattached_ego_loops: Option<u32>,
}

/// A game's bindings and statements, folded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folded {
    /// The game's global bindings, in the same order.
    pub globals: Vec<Binding>,
    /// For each area, in the same order.
    pub areas: Vec<FoldedArea>,
    /// For each room, in the same order.
    pub rooms: Vec<FoldedRoom>,
    /// For each managed object, in the same order.
    pub managed: Vec<FoldedManaged>,
    /// For each verb, in the same order.
    pub verbs: Vec<FoldedVerb>,
    /// The statements of [`Game::unattached`], which are only checked.
    pub unattached: Vec<Vec<Stmt>>,
    /// Each set of several properties' values that something is worked out
    /// from, as indexes into [`Game::given`], in order. A [`Span::given`]
    /// past the end of that goes on into this.
    pub combined: Vec<Vec<u32>>,
}

/// A verb's `default` block, folded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldedVerb {
    pub default: Vec<Stmt>,
    /// Its local bindings, unchanged.
    pub locals: Vec<Local>,
}

/// A managed object's handlers, folded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldedManaged {
    pub on_take: Option<Vec<Stmt>>,
    pub on_drop: Option<Vec<Stmt>>,
    pub on_verb: Vec<VerbHandler>,
    /// The object's local bindings, unchanged.
    pub locals: Vec<Local>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldedArea {
    pub bindings: Vec<Binding>,
    pub on_enter: Vec<Stmt>,
    pub on_exit: Vec<Stmt>,
    /// The bodies of the area's `on key` handlers, in the same order.
    pub on_key: Vec<Vec<Stmt>>,
    /// The bodies of its `on walk_end` handlers, in the same order.
    pub on_walk_end: Vec<Vec<Stmt>>,
    /// The bodies of its `on play_end` handlers, in the same order.
    pub on_play_end: Vec<Vec<Stmt>>,
    /// Its `on walk_end` handlers for unmanaged objects, in the same order.
    pub on_object_walk_end: Vec<(usize, Vec<Stmt>)>,
    /// Its `on touch` handlers, in the same order.
    pub on_touch: Vec<(usize, Vec<Stmt>)>,
    /// Its handlers for commands, in the same order.
    pub on_command: Vec<CommandHandler>,
    /// The area's local bindings, unchanged.
    pub locals: Vec<Local>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldedRoom {
    pub bindings: Vec<Binding>,
    pub on_draw: Vec<Stmt>,
    pub on_enter: Vec<Stmt>,
    /// The bodies of the room's `on key` handlers, in the same order.
    pub on_key: Vec<Vec<Stmt>>,
    /// The bodies of its `on walk_end` handlers, in the same order.
    pub on_walk_end: Vec<Vec<Stmt>>,
    /// The bodies of its `on play_end` handlers, in the same order.
    pub on_play_end: Vec<Vec<Stmt>>,
    /// Its `on walk_end` handlers for unmanaged objects, in the same order.
    pub on_object_walk_end: Vec<(usize, Vec<Stmt>)>,
    /// Its `on touch` handlers, in the same order.
    pub on_touch: Vec<(usize, Vec<Stmt>)>,
    /// Its handlers for commands, in the same order.
    pub on_command: Vec<CommandHandler>,
    /// The room's local bindings, unchanged.
    pub locals: Vec<Local>,
}

impl FoldedArea {
    /// As [`crate::game::Area::repeated`].
    pub fn repeated(&self) -> impl Iterator<Item = &[Stmt]> {
        self.on_key
            .iter()
            .chain(&self.on_walk_end)
            .chain(&self.on_play_end)
            .chain(self.on_object_walk_end.iter().map(|(_, body)| body))
            .chain(self.on_touch.iter().map(|(_, body)| body))
            .chain(self.on_command.iter().map(|handler| &handler.body))
            .map(Vec::as_slice)
    }
}

impl FoldedRoom {
    /// As [`crate::game::Area::repeated`].
    pub fn repeated(&self) -> impl Iterator<Item = &[Stmt]> {
        self.on_key
            .iter()
            .chain(&self.on_walk_end)
            .chain(&self.on_play_end)
            .chain(self.on_object_walk_end.iter().map(|(_, body)| body))
            .chain(self.on_touch.iter().map(|(_, body)| body))
            .chain(self.on_command.iter().map(|handler| &handler.body))
            .map(Vec::as_slice)
    }
}

/// Folds every expression in `game`. In the result, every known value is
/// a literal, in range, and a use of a `let` binding with a known value is
/// replaced by the value.
pub fn fold(game: &Game, limits: Limits) -> Result<Folded, Vec<Diagnostic>> {
    let mut folder = Folder {
        limits,
        globals: Vec::new(),
        areas: Vec::new(),
        room: Vec::new(),
        room_bindings: Vec::new(),
        locals: Vec::new(),
        immutable: Vec::new(),
        firsts: Vec::new(),
        diagnostics: Vec::new(),
        given: game.given.len(),
        combined: Vec::new(),
    };
    let globals = game
        .globals
        .iter()
        .map(|binding| {
            let (binding, known) = folder.binding(binding);
            folder.globals.push(known);
            binding
        })
        .collect();
    folder.first_values_that_disagree();
    // An area comes before the areas nested in it and before its rooms,
    // which can use its bindings.
    let areas = game
        .areas
        .iter()
        .map(|area| {
            folder.enter(&area.locals);
            folder.areas.push(Vec::new());
            let bindings = area
                .bindings
                .iter()
                .map(|binding| {
                    let (binding, known) = folder.binding(binding);
                    folder.areas.last_mut().expect("the area").push(known);
                    binding
                })
                .collect();
            let on_enter = folder.stmts(&area.on_enter);
            let on_exit = folder.stmts(&area.on_exit);
            let on_key = area
                .on_key
                .iter()
                .map(|handler| folder.stmts(&handler.body))
                .collect();
            let on_walk_end = area.on_walk_end.iter().map(|b| folder.stmts(b)).collect();
            let on_play_end = area.on_play_end.iter().map(|b| folder.stmts(b)).collect();
            let on_object_walk_end = folder.object_handlers(&area.on_object_walk_end);
            let on_touch = folder.object_handlers(&area.on_touch);
            let on_command = folder.command_handlers(&area.on_command);
            FoldedArea {
                bindings,
                on_enter,
                on_exit,
                on_key,
                on_walk_end,
                on_play_end,
                on_object_walk_end,
                on_touch,
                on_command,
                locals: area.locals.clone(),
            }
        })
        .collect();
    let rooms = game
        .rooms
        .iter()
        .map(|room| {
            folder.room.clear();
            folder.room_bindings = room
                .bindings
                .iter()
                .map(|binding| (binding.name.clone(), binding.span))
                .collect();
            folder.enter(&room.locals);
            let bindings = room
                .bindings
                .iter()
                .map(|binding| {
                    let (binding, known) = folder.binding(binding);
                    folder.room.push(known);
                    binding
                })
                .collect();
            // `on draw` runs before the room's bindings are initialized, so
            // it can only use those whose values are known: anywhere in it,
            // even where folding skips an operand that is never evaluated.
            folder.draw_uses(&room.on_draw);
            let on_draw = folder.stmts(&room.on_draw);
            let on_enter = folder.stmts(&room.on_enter);
            let on_key = room
                .on_key
                .iter()
                .map(|handler| folder.stmts(&handler.body))
                .collect();
            let on_walk_end = room.on_walk_end.iter().map(|b| folder.stmts(b)).collect();
            let on_play_end = room.on_play_end.iter().map(|b| folder.stmts(b)).collect();
            let on_object_walk_end = folder.object_handlers(&room.on_object_walk_end);
            let on_touch = folder.object_handlers(&room.on_touch);
            let on_command = folder.command_handlers(&room.on_command);
            FoldedRoom {
                bindings,
                on_draw,
                on_enter,
                on_key,
                on_walk_end,
                on_play_end,
                on_object_walk_end,
                on_touch,
                on_command,
                locals: room.locals.clone(),
            }
        })
        .collect();
    // An object's handlers run in any room, and see only the global
    // bindings.
    folder.room.clear();
    folder.room_bindings.clear();
    let managed = game
        .managed
        .iter()
        .map(|object| {
            folder.enter(&object.locals);
            FoldedManaged {
                on_take: object.on_take.as_deref().map(|stmts| folder.stmts(stmts)),
                on_drop: object.on_drop.as_deref().map(|stmts| folder.stmts(stmts)),
                on_verb: object
                    .on_verb
                    .iter()
                    .map(|handler| VerbHandler {
                        verb: handler.verb,
                        second: handler.second,
                        body: folder.stmts(&handler.body),
                    })
                    .collect(),
                locals: object.locals.clone(),
            }
        })
        .collect();
    // So do verbs' `default` blocks.
    let verbs = game
        .verbs
        .iter()
        .map(|verb| {
            folder.enter(&verb.locals);
            FoldedVerb {
                default: folder.stmts(&verb.default),
                locals: verb.locals.clone(),
            }
        })
        .collect();
    folder.limits.ego_loops = limits.unattached_ego_loops;
    let unattached = game
        .unattached
        .iter()
        .map(|unattached| {
            folder.enter(&unattached.locals);
            folder.stmts(&unattached.body)
        })
        .collect();
    for given in &game.given {
        let Some(digits) = &given.digits else {
            continue;
        };
        let value = Expr::Int {
            digits: digits.clone(),
            span: given.span,
        };
        if limits.known(&value).is_none() {
            // Where it is used has been reported too, but is not the cause.
            folder
                .diagnostics
                .retain(|found| found.span.is_none_or(|span| !given.uses.contains(&span)));
            literal_out_of_range(&mut folder.diagnostics, limits, given.span);
        }
    }
    // What a trait gives several objects has the same errors in each.
    crate::diagnostic::dedupe_values(&mut folder.diagnostics);
    crate::diagnostic::show_values(&mut folder.diagnostics, &game.given, &folder.combined);
    if folder.diagnostics.is_empty() {
        Ok(Folded {
            globals,
            areas,
            rooms,
            managed,
            verbs,
            unattached,
            combined: folder.combined,
        })
    } else {
        Err(folder.diagnostics)
    }
}

/// Reports a first value of an object's binding `name` that is not known.
fn unknown_first(name: &str, value: &Expr) -> Diagnostic {
    Diagnostic::error(format!(
        "the first value of `{name}` must be known when the game is compiled"
    ))
    .with_span(value.span())
    .with_note(
        "an object's variables are set before anything else runs; use literals, \
         `let` bindings with known values, and operators on them",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Int(i128),
    Bool(bool),
    /// Known for each object, in a trait checked by itself, which it is not
    /// known for: the value of an integer property, or worked out from one.
    Given,
}

/// The first values that traits give a binding of `owner`.
struct FirstValues {
    owner: Owner,
    /// The binding's name, and where it is.
    name: String,
    span: Span,
    /// Each that is known, and where it is given.
    values: Vec<(Span, Value)>,
}

impl FirstValues {
    fn pairs(&self) -> impl Iterator<Item = [&(Span, Value); 2]> {
        let after = |at: usize| self.values[at + 1..].iter();
        (0..self.values.len())
            .flat_map(move |at| after(at).map(move |other| [&self.values[at], other]))
    }
}

/// Whether two first values differ, whatever a property's value is.
fn differ((_, one): &(Span, Value), (_, other): &(Span, Value)) -> bool {
    one != other && ![one, other].contains(&&Value::Given)
}

/// The value of a binding, and the properties' values it is worked out from,
/// if any, as for [`Span::given`].
type Known = (Value, Option<u32>);

struct Folder {
    limits: Limits,
    /// The known values of the global bindings folded so far: `None` for a
    /// `var`, or a `let` whose value is not known.
    globals: Vec<Option<Known>>,
    /// The same for the bindings of each area folded so far.
    areas: Vec<Vec<Option<Known>>>,
    /// The same for the bindings of the room being folded.
    room: Vec<Option<Known>>,
    /// The name and declaration of each of those bindings.
    room_bindings: Vec<(String, Span)>,
    /// The same for the local bindings of the room or area being folded,
    /// set as their declarations are folded, which is before any use.
    locals: Vec<Option<Known>>,
    /// Whether each of those local bindings is a `let`.
    immutable: Vec<bool>,
    /// The bindings that traits give more than one first value.
    firsts: Vec<FirstValues>,
    diagnostics: Vec<Diagnostic>,
    /// How many values properties are given.
    given: usize,
    /// See [`Folded::combined`].
    combined: Vec<Vec<u32>>,
}

impl Folder {
    /// What is worked out from both `one` and `other`, as for
    /// [`Span::given`].
    #[inline(never)]
    fn both(&mut self, one: Option<u32>, other: Option<u32>) -> Option<u32> {
        let (Some(one), Some(other)) = (one, other) else {
            return one.or(other);
        };
        if one == other {
            return Some(one);
        }
        let mut values = Vec::new();
        for given in [one, other] {
            match (given as usize).checked_sub(self.given) {
                Some(index) => values.extend(&self.combined[index]),
                None => values.push(given),
            }
        }
        values.sort_unstable();
        values.dedup();
        let old = self.combined.iter().position(|of| *of == values);
        let index = old.unwrap_or_else(|| {
            self.combined.push(values);
            self.combined.len() - 1
        });
        u32::try_from(self.given + index).ok()
    }

    /// Starts folding the handlers of a room or area whose local bindings
    /// are `locals`.
    fn enter(&mut self, locals: &[Local]) {
        self.locals = vec![None; locals.len()];
        self.immutable = locals.iter().map(|local| !local.mutable).collect();
    }

    /// Reports the first values that the traits of an object, or of a trait,
    /// disagree about, unless one of those traits has the same disagreement.
    fn first_values_that_disagree(&mut self) {
        let firsts = std::mem::take(&mut self.firsts);
        let mut disagreeing: HashMap<(&str, usize), &FirstValues> = HashMap::new();
        for all in &firsts {
            if all.pairs().any(|[one, other]| differ(one, other)) {
                disagreeing.insert((&all.owner.name, all.span.start), all);
            }
        }
        for all in &firsts {
            let reported: Vec<_> = all
                .owner
                .traits
                .iter()
                .filter_map(|name| disagreeing.get(&(name.as_str(), all.span.start)))
                .collect();
            let disagreement = all.pairs().find(|[one, other]| {
                let in_trait = |has: &FirstValues| {
                    let has = |at: Span| has.values.iter().any(|&(span, _)| span == at);
                    has(one.0) && has(other.0)
                };
                differ(one, other) && !reported.iter().any(|has| in_trait(has))
            });
            let Some([(one, _), (other, _)]) = disagreement else {
                continue;
            };
            let (owner, name) = (&all.owner, &all.name);
            self.diagnostics.push(
                Diagnostic::error(format!(
                    "the traits of `{}` give `{name}` different first values",
                    owner.name
                ))
                .with_span(owner.span)
                .with_note_at(*one, "one is given here")
                .with_note_at(*other, "another is given here")
                .with_note(format!(
                    "give `{}` a first value of its own, as in `{name} = VALUE;`, which \
                     replaces both",
                    owner.name
                )),
            );
        }
    }

    /// Folds a binding's initializer, and returns the binding's value if it
    /// is a `let` with a known value.
    fn binding(&mut self, binding: &Binding) -> (Binding, Option<Known>) {
        let errors = self.diagnostics.len();
        let value = self.expr(&binding.value);
        let known = self.limits.known(&value);
        if let Some(owner) = &binding.owner {
            if known.is_none() && self.diagnostics.len() == errors {
                self.diagnostics
                    .push(unknown_first(&binding.name, &binding.value));
            }
            let mut values = Vec::new();
            values.extend(known.map(|known| (binding.value.span(), known)));
            for other in &binding.others {
                let errors = self.diagnostics.len();
                let value = self.expr(other);
                match self.limits.known(&value) {
                    _ if self.diagnostics.len() > errors => {}
                    Some(value) => values.push((other.span(), value)),
                    None => self.diagnostics.push(unknown_first(&binding.name, other)),
                }
            }
            if values.len() > 1 {
                self.firsts.push(FirstValues {
                    owner: owner.clone(),
                    name: binding.name.clone(),
                    span: binding.span,
                    values,
                });
            }
        }
        let known = known.filter(|_| !binding.mutable);
        let known = known.map(|known| (known, value.span().given));
        // Built field by field, so that the original initializer is not
        // copied only to be replaced.
        (
            Binding {
                name: binding.name.clone(),
                span: binding.span,
                mutable: binding.mutable,
                ty: binding.ty,
                value,
                others: Vec::new(),
                owner: binding.owner.clone(),
                used: binding.used,
            },
            known,
        )
    }

    fn stmts(&mut self, stmts: &[Stmt]) -> Vec<Stmt> {
        stmts.iter().map(|stmt| self.stmt(stmt)).collect()
    }

    fn command_handlers(&mut self, handlers: &[CommandHandler]) -> Vec<CommandHandler> {
        handlers
            .iter()
            .map(|handler| CommandHandler {
                command: handler.command,
                span: handler.span,
                body: self.stmts(&handler.body),
            })
            .collect()
    }

    fn object_handlers(&mut self, handlers: &[(usize, Vec<Stmt>)]) -> Vec<(usize, Vec<Stmt>)> {
        handlers
            .iter()
            .map(|(object, body)| (*object, self.stmts(body)))
            .collect()
    }

    fn stmt(&mut self, stmt: &Stmt) -> Stmt {
        match stmt {
            Stmt::Print { text } => Stmt::Print {
                text: Text {
                    segments: text
                        .segments
                        .iter()
                        .map(|segment| match segment {
                            Segment::Written(_) => segment.clone(),
                            Segment::Value { value, ty } => Segment::Value {
                                value: self.expr(value),
                                ty: *ty,
                            },
                        })
                        .collect(),
                    span: text.span,
                },
            },
            Stmt::Quit { .. }
            | Stmt::Picture { .. }
            | Stmt::Default { .. }
            | Stmt::Stop { .. }
            | Stmt::StopObject { .. }
            | Stmt::ReleaseLoop { .. }
            | Stmt::EndHandler { .. }
            | Stmt::SetView { .. } => stmt.clone(),
            Stmt::Walk {
                direction,
                distance,
                step,
                span,
            } => Stmt::Walk {
                direction: *direction,
                distance: self.expr(distance),
                step: self.at_least_1(
                    step,
                    "the step given to `ego.walk`",
                    "it is how many pixels `ego` moves at a time, so with 0 it would never move",
                ),
                span: *span,
            },
            Stmt::WalkTo {
                object,
                x,
                y,
                step,
                span,
            } => Stmt::WalkTo {
                object: *object,
                x: self.coordinate(x, "walk_to"),
                y: self.coordinate(y, "walk_to"),
                step: self.at_least_1(
                    step,
                    "the step given to `walk_to`",
                    "it is how many pixels the object moves at a time, so with 0 it would never \
                     move",
                ),
                span: *span,
            },
            Stmt::Play { number, time, span } => Stmt::Play {
                number: self.ego_loop(number, "ego.play"),
                time: self.at_least_1(
                    time,
                    "the time given to `ego.play`",
                    "it is how long each cel is shown, so with 0 the loop would never advance",
                ),
                span: *span,
            },
            Stmt::MoveEgo {
                room,
                position,
                span,
            } => Stmt::MoveEgo {
                room: *room,
                position: position.as_ref().map(|(x, y)| {
                    (
                        self.coordinate(x, "ego.move_to"),
                        self.coordinate(y, "ego.move_to"),
                    )
                }),
                span: *span,
            },
            Stmt::Move {
                object,
                to,
                position,
                span,
            } => Stmt::Move {
                object: *object,
                to: *to,
                position: position
                    .as_ref()
                    .map(|(x, y)| (self.coordinate(x, "move_to"), self.coordinate(y, "move_to"))),
                span: *span,
            },
            Stmt::Assign {
                var,
                op,
                value: written,
                span,
                op_span,
            } => {
                let value = self.expr(written);
                if matches!(op, Some(BinaryOp::Div | BinaryOp::Rem))
                    && self.limits.known(&value) == Some(Value::Int(0))
                {
                    division_by_zero(&mut self.diagnostics, written, value.span().given);
                }
                Stmt::Assign {
                    var: *var,
                    op: *op,
                    value,
                    span: *span,
                    op_span: *op_span,
                }
            }
            Stmt::If {
                branches,
                otherwise,
            } => Stmt::If {
                branches: branches
                    .iter()
                    .map(|branch| Branch {
                        condition: self.expr(&branch.condition),
                        body: self.stmts(&branch.body),
                    })
                    .collect(),
                otherwise: self.stmts(otherwise),
            },
            Stmt::Declare { local, value } => {
                let value = self.expr(value);
                if self.immutable[*local] {
                    let known = self.limits.known(&value);
                    self.locals[*local] = known.map(|known| (known, value.span().given));
                }
                Stmt::Declare {
                    local: *local,
                    value,
                }
            }
            Stmt::Block { body } => Stmt::Block {
                body: self.stmts(body),
            },
            Stmt::Call { body, span } => Stmt::Call {
                body: self.stmts(body),
                span: *span,
            },
            Stmt::SuspendControl { body, span } => Stmt::SuspendControl {
                body: self.stmts(body),
                span: *span,
            },
            Stmt::Show { object, x, y, span } => Stmt::Show {
                object: *object,
                x: self.coordinate(x, "show"),
                y: self.coordinate(y, "show"),
                span: *span,
            },
        }
    }

    /// Reports every use in `stmts`, a room's `on draw`, of a room binding
    /// that needs initializing, which happens after `on draw` runs. Every
    /// use is reported, including those in operands that are never
    /// evaluated, as the rule is about what `on draw` can name.
    fn draw_uses(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::Assign {
                    var, value, span, ..
                } => {
                    self.draw_use(*var, *span);
                    self.draw_expr_uses(value);
                }
                Stmt::If {
                    branches,
                    otherwise,
                } => {
                    for branch in branches {
                        self.draw_expr_uses(&branch.condition);
                        self.draw_uses(&branch.body);
                    }
                    self.draw_uses(otherwise);
                }
                Stmt::Declare { value, .. } => self.draw_expr_uses(value),
                Stmt::Block { body }
                | Stmt::Call { body, .. }
                | Stmt::SuspendControl { body, .. } => self.draw_uses(body),
                Stmt::Show { x, y, .. }
                | Stmt::Move {
                    position: Some((x, y)),
                    ..
                } => {
                    self.draw_expr_uses(x);
                    self.draw_expr_uses(y);
                }
                // `on draw` has none of the statements about walks and plays.
                Stmt::Walk { .. }
                | Stmt::Play { .. }
                | Stmt::ReleaseLoop { .. }
                | Stmt::Stop { .. }
                | Stmt::WalkTo { .. }
                | Stmt::StopObject { .. }
                | Stmt::EndHandler { .. }
                | Stmt::Print { .. }
                | Stmt::Quit { .. }
                | Stmt::Picture { .. }
                | Stmt::MoveEgo { .. }
                | Stmt::Default { .. }
                | Stmt::Move { .. }
                | Stmt::SetView { .. } => {}
            }
        }
    }

    fn draw_expr_uses(&mut self, expr: &Expr) {
        match expr {
            Expr::Var { var, span } => self.draw_use(*var, *span),
            Expr::Not { operand, .. } => self.draw_expr_uses(operand),
            Expr::Binary { lhs, rhs, .. } => {
                self.draw_expr_uses(lhs);
                self.draw_expr_uses(rhs);
            }
            Expr::HasLoop { number, .. } => self.draw_expr_uses(number),
            Expr::Int { .. }
            | Expr::Bool { .. }
            | Expr::Given { .. }
            | Expr::IsIn { .. }
            | Expr::Ego { .. }
            | Expr::Object { .. } => {}
        }
    }

    /// Reports a use, at `span`, of `var` in `on draw` if it is a room
    /// binding that needs initializing.
    fn draw_use(&mut self, var: Var, span: Span) {
        if let Var::Room(index) = var
            && self.room[index].is_none()
        {
            self.uninitialized(index, span);
        }
    }

    /// Reports a use, at `span`, of the room binding at `index` in `on
    /// draw`, which runs before it is initialized.
    fn uninitialized(&mut self, index: usize, span: Span) {
        let (name, declared) = &self.room_bindings[index];
        self.diagnostics.push(
            Diagnostic::error(format!("`{name}` cannot be used in `on draw`"))
                .with_span(span)
                .with_note_at(*declared, "it is a binding of the room, declared here")
                .with_note(
                    "`on draw` runs before the room's bindings are initialized, so it can only \
                     use those that are `let` bindings with values known when the game is \
                     compiled",
                ),
        );
    }

    /// Folds a coordinate given to `show`, which must be known.
    /// Folds a coordinate given to `method`, which must be known.
    fn coordinate(&mut self, written: &Expr, method: &str) -> Expr {
        let errors = self.diagnostics.len();
        let value = self.expr(written);
        // An error in the expression, such as a value out of range, has
        // been reported, and leaves it unknown.
        if self.diagnostics.len() == errors && self.limits.known(&value).is_none() {
            self.diagnostics.push(
                Diagnostic::error(format!(
                    "the position given to `{method}` must be known when the game is compiled"
                ))
                .with_span(written.span())
                .with_note(
                    "use integer literals, `let` bindings with known values, and \
                         arithmetic on them",
                )
                .with_note("a position worked out as the game runs is not supported yet"),
            );
        }
        value
    }

    /// Folds an argument that must be known, called `what`, and returns it
    /// with its value, or `None` if an error has been reported.
    fn known_argument(&mut self, written: &Expr, what: &str) -> (Expr, Option<i128>) {
        let errors = self.diagnostics.len();
        let value = self.expr(written);
        let known = match self.limits.known(&value) {
            _ if self.diagnostics.len() > errors => None,
            Some(Value::Int(known)) => Some(known),
            Some(Value::Given) => None,
            _ => {
                self.diagnostics.push(
                    Diagnostic::error(format!("{what} must be known when the game is compiled"))
                        .with_span(written.span())
                        .with_note(
                            "use an integer literal, `let` bindings with known values, and \
                         arithmetic on them",
                        ),
                );
                None
            }
        };
        (value, known)
    }

    /// Folds an argument that must be known, and at least 1 for the reason
    /// `why`.
    fn at_least_1(&mut self, written: &Expr, what: &str, why: &str) -> Expr {
        let (value, known) = self.known_argument(written, what);
        if known == Some(0) {
            self.diagnostics.push(
                Diagnostic::error(format!("{what} must be at least 1"))
                    .with_span(written.span().with_given(value.span().given))
                    .with_note(why),
            );
        }
        value
    }

    /// Folds the `LOOP` given to `method`, which must be known, and a loop
    /// of some view `ego` can have.
    fn ego_loop(&mut self, written: &Expr, method: &str) -> Expr {
        let (value, known) = self.known_argument(written, &format!("the loop given to `{method}`"));
        if let (Some(number), Some(loops)) = (known, self.limits.ego_loops)
            && number >= i128::from(loops)
        {
            let has = match loops {
                1 => "its views have only loop 0".to_string(),
                _ => format!(
                    "loops are numbered from 0, and its views have none past {}",
                    loops - 1
                ),
            };
            self.diagnostics.push(
                Diagnostic::error(format!("no view `ego` can have has loop {number}"))
                    .with_span(written.span().with_given(value.span().given))
                    .with_note(has),
            );
        }
        value
    }

    // Expressions are folded recursively, as deeply as the parser allows,
    // so the recursive functions keep their stack frames small: errors are
    // built in separate functions.

    fn expr(&mut self, expr: &Expr) -> Expr {
        match expr {
            Expr::Int { span, .. } => {
                if self.limits.known(expr).is_none() {
                    literal_out_of_range(&mut self.diagnostics, self.limits, *span);
                }
                expr.clone()
            }
            // Where an object is is never known when the game is compiled,
            // and neither is anything about `ego` or how an object walks.
            Expr::Bool { .. }
            | Expr::Given { .. }
            | Expr::IsIn { .. }
            | Expr::Ego { .. }
            | Expr::Object { .. } => expr.clone(),
            Expr::HasLoop { number, span } => Expr::HasLoop {
                number: Box::new(self.ego_loop(number, "ego.has_loop")),
                span: *span,
            },
            Expr::Var { var, span } => {
                let known = match var {
                    Var::Global(index) => self.globals[*index],
                    Var::Room(index) => self.room[*index],
                    Var::Local(index) => self.locals[*index],
                    Var::Area(area, index) => self.areas[*area][*index],
                };
                match known {
                    Some((value, given)) => literal(value, span.with_given(given)),
                    None => expr.clone(),
                }
            }
            Expr::Not { operand, span } => {
                let operand = self.expr(operand);
                match self.limits.known(&operand) {
                    Some(Value::Bool(value)) => Expr::Bool {
                        value: !value,
                        span: span.with_given(operand.span().given),
                    },
                    Some(Value::Given) => Expr::Given { span: *span },
                    _ => Expr::Not {
                        operand: Box::new(operand),
                        span: *span,
                    },
                }
            }
            Expr::Binary {
                op,
                lhs,
                rhs,
                op_span,
                span,
            } => self.binary(*op, lhs, rhs, *op_span, *span),
        }
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        lhs: &Expr,
        written: &Expr,
        op_span: Span,
        span: Span,
    ) -> Expr {
        let lhs = self.expr(lhs);
        // The right operand of `&&` and `||` is not evaluated if the left
        // one decides the result, and is the result if it does not.
        if let (BinaryOp::And | BinaryOp::Or, Some(Value::Bool(left))) =
            (op, self.limits.known(&lhs))
        {
            if left == (op == BinaryOp::Or) {
                return Expr::Bool { value: left, span };
            }
            let rhs = self.expr(written);
            // A known result covers the whole expression.
            return match self.limits.known(&rhs) {
                Some(value) => literal(value, span),
                None => rhs,
            };
        }
        let rhs = self.expr(written);
        if matches!(op, BinaryOp::Div | BinaryOp::Rem)
            && self.limits.known(&rhs) == Some(Value::Int(0))
        {
            division_by_zero(&mut self.diagnostics, written, rhs.span().given);
        } else if let (Some(left), Some(right)) = (self.limits.known(&lhs), self.limits.known(&rhs))
            && let Some(value) = apply(op, left, right)
        {
            let span = span.with_given(self.both(lhs.span().given, rhs.span().given));
            if let Value::Int(int) = value
                && !(0..=i128::from(self.limits.max)).contains(&int)
            {
                value_out_of_range(&mut self.diagnostics, self.limits, span, int);
            } else {
                return literal(value, span);
            }
        }
        Expr::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
            op_span,
            span,
        }
    }
}

impl Limits {
    /// The value of a folded expression, if it is known. Out-of-range
    /// literals have been reported, and are not known.
    fn known(self, expr: &Expr) -> Option<Value> {
        match expr {
            Expr::Int { digits, .. } => digits
                .parse::<u32>()
                .ok()
                .filter(|&value| value <= self.max)
                .map(|value| Value::Int(value.into())),
            Expr::Bool { value, .. } => Some(Value::Bool(*value)),
            Expr::Given { .. } => Some(Value::Given),
            Expr::Var { .. }
            | Expr::Not { .. }
            | Expr::Binary { .. }
            | Expr::IsIn { .. }
            | Expr::HasLoop { .. }
            | Expr::Ego { .. }
            | Expr::Object { .. } => None,
        }
    }
}

fn literal(value: Value, span: Span) -> Expr {
    match value {
        Value::Int(value) => Expr::Int {
            digits: value.to_string(),
            span,
        },
        Value::Bool(value) => Expr::Bool { value, span },
        Value::Given => Expr::Given { span },
    }
}

/// Applies `op` to known operands, which are in range, so the exact result
/// fits.
/// Division by zero has been ruled out.
fn apply(op: BinaryOp, left: Value, right: Value) -> Option<Value> {
    use Value::{Bool, Given, Int};
    Some(match (op, left, right) {
        (_, Given, _) | (_, _, Given) => Given,
        (BinaryOp::Add, Int(a), Int(b)) => Int(a + b),
        (BinaryOp::Sub, Int(a), Int(b)) => Int(a - b),
        (BinaryOp::Mul, Int(a), Int(b)) => Int(a * b),
        (BinaryOp::Div, Int(a), Int(b)) => Int(a / b),
        (BinaryOp::Rem, Int(a), Int(b)) => Int(a % b),
        (BinaryOp::Lt, Int(a), Int(b)) => Bool(a < b),
        (BinaryOp::Le, Int(a), Int(b)) => Bool(a <= b),
        (BinaryOp::Gt, Int(a), Int(b)) => Bool(a > b),
        (BinaryOp::Ge, Int(a), Int(b)) => Bool(a >= b),
        (BinaryOp::Eq, a, b) => Bool(a == b),
        (BinaryOp::Ne, a, b) => Bool(a != b),
        (BinaryOp::And, Bool(a), Bool(b)) => Bool(a && b),
        (BinaryOp::Or, Bool(a), Bool(b)) => Bool(a || b),
        _ => return None,
    })
}

fn range_note(limits: Limits) -> String {
    format!("{} integers are from 0 to {}", limits.target, limits.max)
}

#[cold]
#[inline(never)]
fn literal_out_of_range(diagnostics: &mut Vec<Diagnostic>, limits: Limits, span: Span) {
    diagnostics.push(
        Diagnostic::error(format!("integer out of range for {}", limits.target))
            .with_span(span)
            .with_note(range_note(limits)),
    );
}

#[cold]
#[inline(never)]
fn value_out_of_range(diagnostics: &mut Vec<Diagnostic>, limits: Limits, span: Span, value: i128) {
    diagnostics.push(
        Diagnostic::error(format!("integer out of range for {}", limits.target))
            .with_span(span)
            .with_label(format!("this works out to {value}"))
            .with_note(range_note(limits)),
    );
}

#[cold]
#[inline(never)]
/// Reports a divisor, as written, that is known to be zero.
/// `given` is what it is worked out from, as for [`Span::given`].
fn division_by_zero(diagnostics: &mut Vec<Diagnostic>, divisor: &Expr, given: Option<u32>) {
    let span = divisor.span().with_given(given);
    let mut error = Diagnostic::error("division by zero").with_span(span);
    // A literal speaks for itself; a binding or an expression does not.
    if !matches!(divisor, Expr::Int { .. }) {
        error = error.with_label("this is always 0");
    }
    diagnostics.push(error);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_source;
    use crate::source::SourceFile;

    const AGI: Limits = Limits {
        max: 255,
        target: "AGI",
        ego_loops: None,
        unattached_ego_loops: None,
    };

    /// Checks and folds a game with `items` at the top level and `room`
    /// inside its room.
    fn folded(items: &str, room: &str) -> (String, Result<Folded, Vec<Diagnostic>>) {
        let text = format!("{items}\nobject ego {{ location = r; }}\nroom r {{ {room} }}");
        let file = SourceFile::new("t.qv", &text);
        let program = parse_source(file).unwrap();
        let mut read = |_, _: &str| Err(std::io::Error::other("no files"));
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        let game = game.unwrap_or_else(|| panic!("{diagnostics:?}"));
        let result = fold(&game, AGI);
        (text, result)
    }

    /// As [`folded`], for a game whose bindings are errors, and which may
    /// have a view.
    fn folded_errors(items: &str) -> (String, Vec<Diagnostic>) {
        let text = format!("{items}\nobject ego {{ location = r; }}\nroom r {{}}");
        let program = parse_source(SourceFile::new("t.qv", &text)).unwrap();
        let mut read = |_, _: &str| Ok(Vec::new());
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        let game = game.unwrap_or_else(|| panic!("{diagnostics:?}"));
        (text, fold(&game, AGI).unwrap_err())
    }

    /// The source text of `expr`.
    fn source<'a>(text: &'a str, expr: &Expr) -> &'a str {
        let span = expr.span();
        &text[span.start..span.end]
    }

    /// Describes a folded expression: a known value, or `?` for one that is
    /// not, followed by its source text.
    fn describe(text: &str, expr: &Expr) -> String {
        match expr {
            Expr::Int { digits, .. } => format!("{digits} <- {}", source(text, expr)),
            Expr::Bool { value, .. } => format!("{value} <- {}", source(text, expr)),
            _ => format!("? <- {}", source(text, expr)),
        }
    }

    /// The errors from folding, each as its message, the text at its span,
    /// its label and its notes.
    #[test]
    fn key_handlers_are_folded() {
        let (_, result) = folded(
            "let $two = 2;",
            "on key(F6) { var $a = $two + 1; } on key(F2) {}",
        );
        let room = &result.unwrap().rooms[0];
        // In the room's key order: F2, then F6.
        let [f2, f6] = room.on_key.as_slice() else {
            panic!("expected two key handlers");
        };
        assert!(f2.is_empty());
        let [Stmt::Declare { value, .. }] = f6.as_slice() else {
            panic!("unexpected statements: {f6:?}");
        };
        assert!(
            matches!(value, Expr::Int { digits, .. } if digits == "3"),
            "{value:?}"
        );
        let zero = |at: &str| ("division by zero".to_string(), at.to_string(), None, vec![]);
        assert_eq!(
            errors("var $x = 1;", "on key(F6) { $x = $x / 0; }"),
            [zero("0")]
        );
    }

    fn errors(items: &str, room: &str) -> Vec<(String, String, Option<String>, Vec<String>)> {
        let (text, result) = folded(items, room);
        result
            .unwrap_err()
            .into_iter()
            .map(|d| {
                let span = d.span.unwrap();
                let notes = d.notes.into_iter().map(|n| n.message).collect();
                (
                    d.message,
                    text[span.start..span.end].to_string(),
                    d.label,
                    notes,
                )
            })
            .collect()
    }

    #[test]
    fn on_draw_cannot_use_room_bindings_that_need_initializing() {
        let found = errors(
            "",
            "var $v = 1; let $k = 2; let $r = $v; \
             on draw { if $v == 1 {} if $k == 2 {} if $r == 0 {} $v = 3; } \
             on enter { $v = $r + $k; }",
        );
        let at: Vec<(&str, &str)> = found
            .iter()
            .map(|(message, at, _, _)| (message.as_str(), at.as_str()))
            .collect();
        assert_eq!(
            at,
            [
                ("`$v` cannot be used in `on draw`", "$v"),
                ("`$r` cannot be used in `on draw`", "$r"),
                ("`$v` cannot be used in `on draw`", "$v"),
            ]
        );
        assert_eq!(found[0].3[0], "it is a binding of the room, declared here");
        // Even where `&&` and `||` would skip them.
        let found = errors(
            "",
            "var $v = 1; let $k = true; \
             on draw { if false && $v == 1 {} if $k || $v == 2 {} }",
        );
        let at: Vec<&str> = found.iter().map(|(_, at, _, _)| at.as_str()).collect();
        assert_eq!(at, ["$v", "$v"]);
        // A skipped division by zero is still not an error.
        let (_, result) = folded("", "let $k = 0; on draw { if false && 1 / $k == 1 {} }");
        assert!(result.is_ok());
        // Area and global bindings, and the room's known `let`s, can be used.
        let (_, result) = folded(
            "var $g = 1; area a { var $n = 2; room s { on draw { $n = $g; } } }",
            "let $k = 2; on draw { var $x = $k; }",
        );
        assert!(result.is_ok());
    }

    #[test]
    fn areas() {
        let (text, result) = folded(
            "area island {\n\
                 let $k = 2 + 3;\n\
                 var $v = $k * 2;\n\
                 let $run = $v + $k;\n\
                 on enter { $v = $k + $run; }\n\
                 area caves {\n\
                     let $w = $k * 10;\n\
                     on exit { let $x = $w + 1; $v = $x; }\n\
                     room pool { on enter { $v = $w + $k; } }\n\
                 }\n\
             }",
            "",
        );
        let folded = result.unwrap();
        let bindings = |area: usize| -> Vec<String> {
            folded.areas[area]
                .bindings
                .iter()
                .map(|binding| describe(&text, &binding.value))
                .collect()
        };
        // `$run` is a `let` worked out as the game runs, so it is not known.
        assert_eq!(bindings(0), ["5 <- 2 + 3", "10 <- $k * 2", "? <- $v + $k"]);
        assert_eq!(bindings(1), ["50 <- $k * 10"]);
        let assigned = |stmts: &[Stmt]| -> String {
            let Some(Stmt::Assign { value, .. }) = stmts.last() else {
                panic!("unexpected statements: {stmts:?}");
            };
            describe(&text, value)
        };
        let [Stmt::Assign { value, .. }] = &folded.areas[0].on_enter[..] else {
            panic!("unexpected statements: {:?}", folded.areas[0].on_enter);
        };
        let Expr::Binary { lhs, .. } = value else {
            panic!("expected a sum: {value:?}");
        };
        assert_eq!(describe(&text, lhs), "5 <- $k");
        // A local `let` in an area handler is known too.
        assert_eq!(assigned(&folded.areas[1].on_exit), "51 <- $x");
        // Rooms use their areas' known values.
        assert_eq!(assigned(&folded.rooms[0].on_enter), "55 <- $w + $k");

        let errors = errors("area a { let $big = 200 * 2; room s {} }", "");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].1, "200 * 2");
    }

    #[test]
    fn first_values_of_objects_bindings() {
        let (text, result) = folded(
            "let $a = 2; object lamp { let $b = $a * 3; var $c = $b > 5; } let $d = lamp.$b + 1;",
            "on enter { lamp.$c = lamp.$b == 6; }",
        );
        let folded = result.unwrap();
        let values: Vec<String> = folded
            .globals
            .iter()
            .map(|b| describe(&text, &b.value))
            .collect();
        assert_eq!(
            values,
            [
                "2 <- 2",
                "6 <- $a * 3",
                "true <- $b > 5",
                "7 <- lamp.$b + 1"
            ]
        );
        let Stmt::Assign { value, .. } = &folded.rooms[0].on_enter[0] else {
            panic!("expected an assignment");
        };
        assert_eq!(describe(&text, value), "true <- lamp.$b == 6");

        let errors = |items: &str| -> Vec<(String, String)> {
            let (text, result) = folded_errors(items);
            result
                .into_iter()
                .map(|d| {
                    let span = d.span.expect("a span");
                    (d.message, text[span.start..span.end].to_string())
                })
                .collect()
        };
        let unknown = |name: &str, at: &str| {
            let message =
                format!("the first value of `{name}` must be known when the game is compiled");
            (message, at.to_string())
        };
        assert_eq!(
            errors("var $n = 1; object lamp { var $c = $n + 1; let $d = lamp.is_in(r); }"),
            [unknown("$c", "$n + 1"), unknown("$d", "lamp.is_in(r)")]
        );
        assert_eq!(
            errors(
                "unmanaged object crab { view = v; var $c = crab.x(); } view v { file = \"v\"; }"
            ),
            [unknown("$c", "crab.x()")]
        );
        // What several objects get from a trait is reported once, and a trait
        // that none has is checked too.
        let verb = "verb light { grammar = \"light <object>\"; default {} }";
        assert_eq!(
            errors(&format!(
                "{verb} trait T {{ var $n = 1; on light {{ $n = 1 / 0; }} }} \
                 object a : T {{ words = \"a1\"; }} object b : T {{ words = \"b1\"; }}"
            )),
            [("division by zero".to_string(), "0".to_string())]
        );
        assert_eq!(
            errors("var $g = 1; trait T { var $n = $g; }"),
            [unknown("$n", "$g")]
        );
        // So is what depends on where `self` is, which is not known.
        let zero = [("division by zero".to_string(), "0".to_string())];
        let guarded =
            format!("{verb} trait T {{ on light {{ if self.is_in(r) {{ let $n = 1 / 0; }} }} }}");
        assert_eq!(errors(&guarded), zero);
        let object = "object a : T { words = \"a1\"; }";
        assert_eq!(errors(&format!("{guarded} {object}")), zero);
        for items in [
            "trait T { var $n = self.is_in(r); }",
            "object a { words = \"a1\"; var $n = self.is_in(r); }",
        ] {
            assert_eq!(errors(items), [unknown("$n", "self.is_in(r)")]);
        }
        // An integer property is known, but not in the trait by itself.
        let counted = format!(
            "{verb} trait N {{ property n : integer; let $m = self.n + 250; var $k = !(self.n > 3); \
             on light {{ let $a = 6 / self.n; if self.n == 1 && 1 / 0 == 1 {{}} }} }}"
        );
        assert_eq!(errors(&counted), zero);
        let has =
            |name: &str, n: &str| format!("object {name} : N {{ words = \"{name}1\"; n = {n}; }}");
        let range = |at: &str| {
            let message = "integer out of range for AGI".to_string();
            (message, at.to_string())
        };
        assert_eq!(
            errors(&format!("{counted} {} {}", has("a", "2"), has("b", "6"))),
            [range("6"), zero[0].clone()]
        );
        // At the value that the object gives.
        let by_zero = ("division by zero".to_string(), "0".to_string());
        assert_eq!(
            errors(&format!("{counted} {}", has("a", "0"))),
            [by_zero, zero[0].clone()]
        );
        // One that is too large is reported where it is given, used or not.
        assert_eq!(
            errors(&format!("{counted} {}", has("a", "300"))),
            [zero[0].clone(), range("300")]
        );
        assert_eq!(
            errors("trait N { property n : integer = 256; }"),
            [range("256")]
        );
        // Nor are two first values compared before they are known.
        let either = "trait S { var $u = 1; } trait A : S { property n : integer; $u = self.n; } \
                      trait B : S { $u = 5; } trait C : A, B {} object a : C { n = 5; }";
        assert!(super::tests::folded(either, "").1.is_ok());
        assert_eq!(
            errors(&format!("{either} object b : C {{ n = 6; }}")),
            [(
                "the traits of `b` give `$u` different first values".to_string(),
                "b".to_string()
            )]
        );
        // Two that are known differ wherever one that is not is listed.
        let three = "trait S { var $u = 1; } trait A : S { property n : integer; $u = self.n; } \
                     trait B : S { $u = 5; } trait C : S { $u = 6; }";
        for list in [
            "A, B, C", "B, A, C", "B, C, A", "A, C, B", "C, A, B", "C, B, A",
        ] {
            let of_d = (
                "the traits of `D` give `$u` different first values".to_string(),
                "D".to_string(),
            );
            let trait_d = format!("{three} trait D : {list} {{}}");
            assert_eq!(errors(&trait_d), std::slice::from_ref(&of_d), "{list}");
            // Once, for whatever has `D`.
            let has = "trait E : D {} object a : E { n = 5; }";
            assert_eq!(errors(&format!("{trait_d} {has}")), [of_d], "{list}");
        }
        // Traits' first values are compared once they are known.
        let traits = "trait L { var $n = 1; } trait A : L { $n = 2; } trait B : L { $n = 1 + 2; }";
        let differ = |of: &str| {
            let message = format!("the traits of `{of}` give `$n` different first values");
            [(message, of.to_string())]
        };
        assert_eq!(
            errors(&format!("{traits} object a : A, B {{}}")),
            differ("a")
        );
        assert_eq!(
            errors(&format!("{traits} trait C : A, B {{}} object a : C {{}}")),
            differ("C")
        );
        for (items, first) in [
            ("object a : A, B { $n = 7; }", "7"),
            ("object a : A, L {}", "2"),
            ("trait C : L { $n = 4 - 2; } object a : A, C {}", "2"),
            ("trait C : L {} object a : C, A {}", "2"),
            ("object a : L {}", "1"),
        ] {
            let (_, result) = super::tests::folded(&format!("{traits} {items}"), "");
            let folded = result.unwrap();
            let owned = |b: &&Binding| b.owner.as_ref().is_some_and(|owner| owner.name == "a");
            let Expr::Int { digits, .. } = &folded.globals.iter().find(owned).unwrap().value else {
                panic!("expected an integer");
            };
            assert_eq!(digits, first, "{items}");
        }
        // A value that is known, but not one the target has, is one error.
        assert_eq!(errors("object lamp { var $c = 200 + 100; }").len(), 1);
    }

    #[test]
    fn known_values() {
        let (text, result) = folded(
            "let $a = 2 + 3 * 4;\n\
             var $b = $a * 2;\n\
             var $c = $b + 1;\n\
             let $t = !(1 < 2) || $a == 14;\n\
             let $u = true == ($a != 14);\n\
             var $v = (10 - 3) / 2 + 10 % 4;",
            "let $r = $a - 14; var $s = $r; on enter { $c = $c / ($r + 1); }",
        );
        let folded = result.unwrap();
        let globals: Vec<String> = folded
            .globals
            .iter()
            .map(|b| describe(&text, &b.value))
            .collect();
        assert_eq!(
            globals,
            [
                "14 <- 2 + 3 * 4",
                "28 <- $a * 2",
                "? <- $b + 1",
                "true <- !(1 < 2) || $a == 14",
                "false <- true == ($a != 14)",
                "5 <- (10 - 3) / 2 + 10 % 4",
            ]
        );
        let room = &folded.rooms[0];
        let bindings: Vec<String> = room
            .bindings
            .iter()
            .map(|b| describe(&text, &b.value))
            .collect();
        assert_eq!(bindings, ["0 <- $a - 14", "0 <- $r"]);
        // A `var` is never known, but a `let` is replaced by its value.
        let [Stmt::Assign { value, .. }] = &room.on_enter[..] else {
            panic!("{:?}", room.on_enter);
        };
        let Expr::Binary { lhs, rhs, .. } = value else {
            panic!("{value:?}");
        };
        assert_eq!(describe(&text, lhs), "? <- $c");
        assert_eq!(describe(&text, rhs), "1 <- $r + 1");
    }

    #[test]
    fn short_circuits() {
        let (text, result) = folded(
            "var $x = 1;\n\
             var $a = false && $x / 0 > 1;\n\
             var $b = true || 300 > $x / 0;\n\
             var $c = true && $x > 1;\n\
             var $d = false || $x > 1;\n\
             var $e = $x > 1 && false;",
            "",
        );
        let globals: Vec<String> = result
            .unwrap()
            .globals
            .iter()
            .map(|b| describe(&text, &b.value))
            .collect();
        assert_eq!(
            globals,
            [
                "1 <- 1",
                "false <- false && $x / 0 > 1",
                "true <- true || 300 > $x / 0",
                "? <- $x > 1",
                "? <- $x > 1",
                // The left operand is still evaluated.
                "? <- $x > 1 && false",
            ]
        );
        // The right operand is checked when it may be evaluated.
        let zero = |at: &str| ("division by zero".to_string(), at.to_string(), None, vec![]);
        assert_eq!(
            errors("var $x = 1; var $a = $x != 0 && $x / 0 > 1;", ""),
            [zero("0")]
        );
        assert_eq!(
            errors("var $x = 1; var $a = true && $x / 0 > 1;", ""),
            [zero("0")]
        );
        assert_eq!(
            errors("var $x = 1; var $a = $x == 0 || $x % 0 > 1;", ""),
            [zero("0")]
        );
    }

    #[test]
    fn division_by_zero() {
        let always = |at: &str| {
            (
                "division by zero".to_string(),
                at.to_string(),
                Some("this is always 0".to_string()),
                vec![],
            )
        };
        let literal = |at: &str| ("division by zero".to_string(), at.to_string(), None, vec![]);
        let handler = |body: &str| format!("on enter {{ {body} }}");
        let items = "var $x = 1; let $z = 0;";
        let cases = [
            ("$x = $x / 0;", vec![literal("0")]),
            ("$x = $x / (1 - 1);", vec![always("1 - 1")]),
            ("$x = $x % $z;", vec![always("$z")]),
            ("$x = 0 / 0;", vec![literal("0")]),
            ("$x /= 0;", vec![literal("0")]),
            ("$x %= $z * 5;", vec![always("$z * 5")]),
            // Statements are checked even where they cannot run.
            ("if false { $x = $x / 0; }", vec![literal("0")]),
            ("if true {} else { $x /= $z; }", vec![always("$z")]),
        ];
        for (body, expected) in cases {
            assert_eq!(errors(items, &handler(body)), expected, "{body}");
        }
        // Unknown and nonzero divisors, and multiplying by zero, are fine.
        let (_, result) = folded(
            items,
            &handler("$x = $x / $x; $x /= 2; $x = 5 % ($z + 1); $x *= 0; $x = $z / 3;"),
        );
        result.unwrap();
    }

    #[test]
    fn range() {
        let note = vec!["AGI integers are from 0 to 255".to_string()];
        let literal = |at: &str| {
            (
                "integer out of range for AGI".to_string(),
                at.to_string(),
                None,
                note.clone(),
            )
        };
        let works_out = |at: &str, value: i128| {
            (
                "integer out of range for AGI".to_string(),
                at.to_string(),
                Some(format!("this works out to {value}")),
                note.clone(),
            )
        };
        let cases = [
            ("var $a = 256;", vec![literal("256")]),
            (
                "var $a = 99999999999999999999999;",
                vec![literal("99999999999999999999999")],
            ),
            // The out-of-range literal is not known, so nothing else is
            // reported.
            ("var $a = 300 - 100;", vec![literal("300")]),
            ("var $a = 200 + 100;", vec![works_out("200 + 100", 300)]),
            ("var $a = 0 - 1;", vec![works_out("0 - 1", -1)]),
            ("var $a = (16 * 16) / 2;", vec![works_out("16 * 16", 256)]),
            (
                "let $a = 255; var $b = $a + 1;",
                vec![works_out("$a + 1", 256)],
            ),
            ("var $x = 1; var $a = $x + 256;", vec![literal("256")]),
            ("var $x = 1; var $b = $x < 1000;", vec![literal("1000")]),
            (
                "var $a = 256; var $b = 2 - 3;",
                vec![literal("256"), works_out("2 - 3", -1)],
            ),
        ];
        for (items, expected) in cases {
            assert_eq!(errors(items, ""), expected, "{items}");
        }
        // Values worked out at run time are not checked here: AGI wraps
        // them. An unevaluated operand is not checked either.
        let (_, result) = folded(
            "var $x = 255; var $y = $x + 255; var $z = 0 - $x; var $b = false && 300 > 1;",
            "",
        );
        result.unwrap();
    }

    #[test]
    fn blocks_and_local_declarations() {
        // Declarations and blocks are folded and checked like other
        // statements.
        let (text, result) = folded(
            "let $k = 2;",
            "on enter { var $a = $k * 3; { var $b = $a + $k; { } } }",
        );
        let room = &result.unwrap().rooms[0];
        let [Stmt::Declare { value, .. }, Stmt::Block { body }] = &room.on_enter[..] else {
            panic!("unexpected statements: {:?}", room.on_enter);
        };
        assert_eq!(describe(&text, value), "6 <- $k * 3");
        let [Stmt::Declare { value, .. }, Stmt::Block { body: empty }] = &body[..] else {
            panic!("unexpected block: {body:?}");
        };
        assert_eq!(describe(&text, value), "? <- $a + $k");
        assert!(empty.is_empty());
        assert_eq!(
            errors("", "on enter { { var $a = 200 + 100; } var $b = 1 / 0; }")
                .into_iter()
                .map(|(message, at, ..)| (message, at))
                .collect::<Vec<_>>(),
            [
                (
                    "integer out of range for AGI".to_string(),
                    "200 + 100".to_string()
                ),
                ("division by zero".to_string(), "0".to_string()),
            ]
        );
    }

    #[test]
    fn run_time_let_bindings() {
        // A `let` is known only if its initializer is, in any scope.
        let (text, result) = folded(
            "var $v = 1; let $k = 2; let $r = $v + $k;",
            "on enter { let $l = $k * 3; let $s = $r + $l; var $x = $l + $s; }",
        );
        let room = &result.unwrap().rooms[0];
        let values: Vec<String> = room
            .on_enter
            .iter()
            .map(|stmt| match stmt {
                Stmt::Declare { value, .. } => describe(&text, value),
                other => panic!("unexpected statement: {other:?}"),
            })
            .collect();
        assert_eq!(values, ["6 <- $k * 3", "? <- $r + $l", "? <- $l + $s"]);
        // So only a known `let` is checked against the range at compile
        // time; run-time arithmetic wraps.
        let (_, result) = folded("var $a = 255; let $b = $a + 1;", "");
        assert!(result.is_ok());
        let errors = |items: &str, room: &str| -> Vec<(String, String)> {
            errors(items, room)
                .into_iter()
                .map(|(_, at, label, _)| (at, label.unwrap_or_default()))
                .collect()
        };
        assert_eq!(
            errors("let $a = 255; let $b = $a + 1;", ""),
            [("$a + 1".to_string(), "this works out to 256".to_string())]
        );
        assert_eq!(
            errors("", "on enter { let $k = 250; var $x = $k + 10; }"),
            [("$k + 10".to_string(), "this works out to 260".to_string())]
        );
        // A local `var` is never known.
        let (_, result) = folded("", "on enter { var $k = 250; var $x = $k + 10; }");
        assert!(result.is_ok());
    }

    #[test]
    fn show_coordinates_must_be_known() {
        let objects = "view v { file = \"v.agv\"; } unmanaged object crab { view = v; }";
        let with_objects = |items: &str, room: &str| {
            let text =
                format!("{objects}\n{items}\nobject ego {{ location = r; }}\nroom r {{ {room} }}");
            let file = SourceFile::new("t.qv", &text);
            let program = parse_source(file).unwrap();
            let mut read = |_, _: &str| Ok(b"view data".to_vec());
            let (game, diagnostics) = crate::check::check(&program, &mut read);
            let game = game.unwrap_or_else(|| panic!("{diagnostics:?}"));
            (text, fold(&game, AGI))
        };
        // Literals, known `let`s, local ones too, and arithmetic on them.
        let (text, result) = with_objects(
            "let $pool_x = 100;",
            "on enter { let $dy = 3; crab.show($pool_x + 4, 125 + $dy); }",
        );
        let room = &result.unwrap().rooms[0];
        let Stmt::Show { x, y, .. } = &room.on_enter[1] else {
            panic!("unexpected statements: {:?}", room.on_enter);
        };
        assert_eq!(describe(&text, x), "104 <- $pool_x + 4");
        assert_eq!(describe(&text, y), "128 <- 125 + $dy");
        // A `var`, or a `let` from one, is not known.
        let errors = |items: &str, room: &str| -> Vec<(String, String)> {
            let (text, result) = with_objects(items, room);
            result
                .unwrap_err()
                .into_iter()
                .map(|d| {
                    let span = d.span.unwrap();
                    (d.message, text[span.start..span.end].to_string())
                })
                .collect()
        };
        let unknown = "the position given to `show` must be known when the game is compiled";
        assert_eq!(
            errors(
                "var $x = 1;",
                "on enter { let $y = $x; crab.show($x, $y + 1); }"
            ),
            [
                (unknown.to_string(), "$x".to_string()),
                (unknown.to_string(), "$y + 1".to_string()),
            ]
        );
        // A value out of range is reported once.
        assert_eq!(
            errors("", "on enter { crab.show(200 + 100, 1); }"),
            [(
                "integer out of range for AGI".to_string(),
                "200 + 100".to_string()
            )]
        );
    }

    #[test]
    fn parser_limits() {
        // 256 operators, and `!` and parentheses as deep as the parser
        // allows, folded and with errors at the bottom.
        let sum = format!("var $a = 0{};", " + 1".repeat(255));
        let (text, result) = folded(&sum, "");
        assert_eq!(
            describe(&text, &result.unwrap().globals[0].value),
            format!("255 <- 0{}", " + 1".repeat(255))
        );
        let nots = format!("var $b = {}true{};", "!(".repeat(32), ")".repeat(32));
        folded(&nots, "").1.unwrap();
        let over = format!("var $a = 0{};", " + 1".repeat(256));
        assert_eq!(errors(&over, "").len(), 1);
        let deep = format!(
            "var $x = 1; var $a = {}$x / 0{};",
            "(".repeat(64),
            ")".repeat(64)
        );
        assert_eq!(errors(&deep, "").len(), 1);
    }

    #[test]
    fn conditional_limits() {
        let items = "var $x = 1; var $y = 2; let $k = 3; let $z = $k - 3;";
        let handler = |body: &str| format!("on enter {{ {body} }}");
        // A handler's block and 63 `if` blocks are as deep as the parser
        // allows, with a 256-operator expression of mutable bindings, which
        // is not folded, at the bottom.
        let long = format!("$x{}", " + $y * $k".repeat(128));
        let nested = |innermost: &str| {
            handler(&format!(
                "{}{innermost}{}",
                "if $x < $y {".repeat(63),
                "}".repeat(63)
            ))
        };
        let (text, result) = folded(items, &nested(&format!("$x = {long};")));
        let mut stmts = &result.unwrap().rooms[0].on_enter;
        for _ in 0..63 {
            let [Stmt::If { branches, .. }] = &stmts[..] else {
                panic!("expected an `if`");
            };
            stmts = &branches[0].body;
        }
        let [Stmt::Assign { value, .. }] = &stmts[..] else {
            panic!("expected an assignment");
        };
        // `$k` is replaced by its value; the rest is left to run time.
        assert_eq!(describe(&text, value), format!("? <- {long}"));
        let Expr::Binary { rhs, .. } = value else {
            panic!("expected an operator");
        };
        assert!(matches!(**rhs, Expr::Binary { ref rhs, .. } if matches!(**rhs, Expr::Int { .. })));

        // An error at the bottom is reported once.
        assert_eq!(errors(items, &nested("$x = 300;")).len(), 1);
        assert_eq!(
            errors(
                items,
                &nested(&format!("$x = $x{} / $z;", " + $y * $k".repeat(127)))
            )
            .len(),
            1
        );

        // A flat chain of 10,000 branches, valid and with an error in each.
        let chain = |body: &str| {
            handler(&format!(
                "{}{{ {body} }}",
                format!("if $x == $y {{ {body} }} else ").repeat(10_000)
            ))
        };
        let (_, result) = folded(items, &chain("$x = $x / ($k - 1) + $y;"));
        let folded = result.unwrap();
        let [
            Stmt::If {
                branches,
                otherwise,
            },
        ] = &folded.rooms[0].on_enter[..]
        else {
            panic!("expected an `if`");
        };
        assert_eq!((branches.len(), otherwise.len()), (10_000, 1));
        assert_eq!(errors(items, &chain("$x %= $k - 3;")).len(), 10_001);
    }
}
