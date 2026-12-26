//! Storage and code for bindings, statements and expressions.
//!
//! Integer bindings are AGI variables and boolean bindings are flags,
//! allocated in declaration order from the slots neither the interpreter
//! nor the backend's own bookkeeping uses (see [`VARS`] and [`FLAGS`]).
//! Global bindings have their own slots, and so does every area's bindings,
//! after them, for the whole game, except those of an area with no rooms,
//! which is never entered. Only one room's bindings are live at a
//! time, so every room's bindings start at the same slot, after the areas'.
//! A `let` binding whose value is known needs no storage: its uses have
//! been replaced by its value.
//!
//! A binding declared in a handler or a block, including an area's handler,
//! gets its slot when its declaration's code is generated, from the slots
//! the room's bindings leave free, and gives it back at the end of its block, so sibling blocks
//! reuse the same slots. Temporaries are allocated after the live local
//! bindings, so neither can overwrite the other. A handler runs within one
//! interpreter cycle, and the game is only saved between cycles, so no
//! local binding is live when it is saved or restored.
//!
//! Expressions are evaluated into temporary variables and flags, allocated
//! after the bindings of the logic they are in and released as soon as
//! they are no longer needed. The right operand of `&&` and `||` is only
//! evaluated when the left one does not decide the result:
//!
//! ```text
//! A && B                 A || B
//! (A into f_t)           (A into f_t)
//! if (isset(f_t)) {      if (!isset(f_t)) {
//!     (B into f_t)           (B into f_t)
//! }                      }
//! ```
//!
//! A condition made only of comparisons and flag tests, joined by `&&`, is
//! tested directly. AGI has no `%`, so `A % B` is `A - A / B * B`. Before
//! dividing by a variable, the code checks for zero, and shows the runtime
//! error and quits if it is. An `if` chain with more than one branch
//! records in a flag whether a branch has been taken, which keeps a long
//! chain flat:
//!
//! ```text
//! reset(f_done);
//! if (C1) { set(f_done); ... }
//! if (!isset(f_done)) {
//!     if (C2) { set(f_done); ... }
//! }
//! if (!isset(f_done)) { ... }    // else
//! ```

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use crate::diagnostic::{self, Diagnostic};
use crate::fold::Folded;
use crate::game::{
    BinaryOp, Binding, Branch, Direction, EgoQuery, Expr, Game, Local, Location, Segment, Stmt,
    Text, Type, Var,
};
use crate::source::Span;

use super::contact::{Body, Scratch, Toucher};
use super::logic::{Cond, Instr};
use super::lower::{
    EGO_DIR_VAR, EGO_X_VAR, EGO_Y_VAR, FORMAT_STRINGS, LAST_X_VAR, LAST_Y_VAR, Messages,
    NEW_ROOM_FLAG, PLACE_EGO_FLAG, Piece, STILL_FLAG, check_text, encode, escape, item_room,
};
use super::patrol::{Patrol, Walker};
use super::verbs::{self, Typed};
use super::{play, walk};

/// Why no code has a [`Expr::Given`].
const NO_TRAITS: &str = "a trait by itself has no code";

/// The variables Questive may use: all but v0 to v26, which the
/// interpreter uses, a margin above them, and v200 to v205, which the
/// backend uses. Some games reserve more (see [`reserved`]).
const VARS: &[RangeInclusive<u8>] = &[32..=199, 206..=255];

/// The flags Questive may use: all but f0 to f16, which the interpreter
/// uses, a margin above them, and f200 to f202, which the backend uses.
/// Some games reserve more (see [`reserved`]).
const FLAGS: &[RangeInclusive<u8>] = &[32..=199, 203..=255];

/// Where `ego.move_to(ROOM, X, Y)` puts `ego`, in a game that has one
/// (see [`places_ego`]), which is the only kind that reserves them: set
/// with [`ARRIVAL_FLAG`] before `new.room`, and used by the entry to the
/// room, which clears the flag.
pub const ARRIVAL_X_VAR: u8 = 207;
pub const ARRIVAL_Y_VAR: u8 = 208;
pub const ARRIVAL_FLAG: u8 = 203;

/// The logic number of the room an object's handler or a verb's `default` moves
/// `ego` to, in a game that has such a move (see [`commands_move_ego`]),
/// which is the only kind that reserves it. It is set just before logic 0
/// calls the room's logic again, which clears it at once and leaves for
/// that room; otherwise it is 0.
pub const DESTINATION_VAR: u8 = 209;

/// The edge `ego` touched last, set by the interpreter, which `new.room`
/// moves it away from.
pub const EGO_EDGE_VAR: u8 = 2;

/// The number of the room's picture: the one chosen so far while the room
/// is being prepared, and then the one on the screen. It is saved with the
/// game, like every variable.
pub const PICTURE_VAR: u8 = 200;

/// The number of the view `ego` has, in a game that changes it with
/// `ego.set_view` (see [`changes_ego_view`]), which is the only kind of
/// game that reserves it: set to `ego`'s declared view when a game starts or
/// restarts, and used to load and set it on entering each room. It is
/// saved with the game, like every variable.
pub const EGO_VIEW_VAR: u8 = 206;

/// The animated object showing `ego`.
pub const EGO: u8 = 0;

/// The cel of each loop that shows `ego` standing.
pub const STANDING_CEL: u8 = 0;

/// Set when `ego` is to start its walk again at the end of the cycle, for
/// the view it was given last: `ego.set_view` clears it first. Only a game
/// that needs it for a view with `walk_from = 1` reserves and uses it (see
/// [`restarts_walk`]).
pub const RESTART_WALK_FLAG: u8 = 204;

/// Set while a `with ego.suspend_control` block keeps control of `ego` from
/// the player, in a game that uses or tests that (see [`EgoUses`]), which
/// is the only kind that reserves it.
pub const HOLD_FLAG: u8 = 205;

/// The way the player last walked `ego`, as one of the interpreter's
/// directions (see [`direction`]), in a game that asks (see [`EgoUses`]),
/// which is the only kind that reserves it.
pub const FACING_VAR: u8 = 210;

/// The number the interpreter gives a direction, clockwise from 1, up.
pub fn direction(direction: Direction) -> u8 {
    match direction {
        Direction::North => 1,
        Direction::East => 3,
        Direction::South => 5,
        Direction::West => 7,
    }
}

/// A set of unmanaged objects, by index into the game's objects. There are
/// at most 15.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectSet(u16);

impl ObjectSet {
    fn insert(&mut self, object: usize) {
        self.0 |= 1 << object;
    }

    pub fn has(self, object: usize) -> bool {
        self.0 & (1 << object) != 0
    }
}

/// What a game does with `ego`, and with unmanaged objects that walk, that
/// needs bookkeeping, even in code that can never run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EgoUses {
    /// It suspends the player's control, or asks whether they have it.
    pub control: bool,
    /// It suspends the player's control.
    pub suspends: bool,
    /// It has anything to do with scripted walks.
    pub walks: bool,
    /// It has anything to do with playing loops.
    pub plays: bool,
    /// It plays loops slowly: with a `TIME` that is not written as 1.
    pub slow_plays: bool,
    /// It asks which way `ego` is facing, or plays loops, which end with the
    /// loop for that way.
    pub facing: bool,
    /// The objects it walks with `walk_to`.
    pub patrols: ObjectSet,
    /// Those, and the ones it otherwise asks or is told about the walks of.
    pub walkers: ObjectSet,
    /// The objects it asks the facing of.
    pub faces: ObjectSet,
    /// The objects it asks the position of.
    pub located: ObjectSet,
    /// The objects it is told about the contact of.
    pub touchers: ObjectSet,
}

impl EgoUses {
    pub fn new(game: &Game) -> Self {
        let mut uses = EgoUses::default();
        let areas = game.areas.iter().map(|area| &area.bindings);
        let rooms = game.rooms.iter().map(|room| &room.bindings);
        for bindings in std::iter::once(&game.globals).chain(areas).chain(rooms) {
            for binding in bindings {
                uses.expr(&binding.value);
            }
        }
        for area in &game.areas {
            uses.stmts(&area.on_enter);
            uses.stmts(&area.on_exit);
            uses.walks |= !area.on_walk_end.is_empty();
            for &(object, _) in &area.on_object_walk_end {
                uses.walkers.insert(object);
            }
            for &(object, _) in &area.on_touch {
                uses.touchers.insert(object);
            }
            uses.plays |= !area.on_play_end.is_empty();
            for stmts in area.repeated() {
                uses.stmts(stmts);
            }
        }
        for room in &game.rooms {
            uses.stmts(&room.on_draw);
            uses.stmts(&room.on_enter);
            uses.walks |= !room.on_walk_end.is_empty();
            for &(object, _) in &room.on_object_walk_end {
                uses.walkers.insert(object);
            }
            for &(object, _) in &room.on_touch {
                uses.touchers.insert(object);
            }
            uses.plays |= !room.on_play_end.is_empty();
            for stmts in room.repeated() {
                uses.stmts(stmts);
            }
        }
        for stmts in game.commanded() {
            uses.stmts(stmts);
        }
        uses.facing |= uses.plays;
        uses
    }

    fn stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::SuspendControl { body, .. } => {
                    self.control = true;
                    self.suspends = true;
                    self.stmts(body);
                }
                Stmt::Block { body } | Stmt::Call { body, .. } => self.stmts(body),
                Stmt::If {
                    branches,
                    otherwise,
                } => {
                    for branch in branches {
                        self.expr(&branch.condition);
                        self.stmts(&branch.body);
                    }
                    self.stmts(otherwise);
                }
                Stmt::Assign { value, .. } | Stmt::Declare { value, .. } => self.expr(value),
                Stmt::Walk { distance, .. } => {
                    self.walks = true;
                    self.expr(distance);
                }
                Stmt::WalkTo { object, .. } => {
                    self.patrols.insert(*object);
                    self.walkers.insert(*object);
                }
                Stmt::Play { time, .. } => {
                    self.plays = true;
                    self.slow_plays |= !matches!(time, Expr::Int { digits, .. } if digits == "1");
                }
                // This and `stop` do something only if something else
                // starts a play or a walk.
                // Positions are known, and only bindings are printed.
                Stmt::Print { .. }
                | Stmt::Quit { .. }
                | Stmt::Picture { .. }
                | Stmt::Show { .. }
                | Stmt::Default { .. }
                | Stmt::Move { .. }
                | Stmt::MoveEgo { .. }
                | Stmt::ReleaseLoop { .. }
                | Stmt::Stop { .. }
                | Stmt::StopObject { .. }
                | Stmt::EndHandler { .. }
                | Stmt::SetView { .. } => {}
            }
        }
    }

    fn expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Ego { query, .. } => match query {
                EgoQuery::HasControl => self.control = true,
                EgoQuery::IsFacing(_) => self.facing = true,
                EgoQuery::WalkBlocked => self.walks = true,
                EgoQuery::X | EgoQuery::Y => {}
            },
            Expr::Object { object, query, .. } => match query {
                EgoQuery::HasControl => unreachable!("only the player has control"),
                EgoQuery::IsFacing(_) => {
                    self.walkers.insert(*object);
                    self.faces.insert(*object);
                }
                EgoQuery::WalkBlocked => self.walkers.insert(*object),
                EgoQuery::X | EgoQuery::Y => self.located.insert(*object),
            },
            Expr::Not { operand, .. } => self.expr(operand),
            Expr::Binary { lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            Expr::Int { .. }
            | Expr::Bool { .. }
            | Expr::Given { .. }
            | Expr::Var { .. }
            | Expr::HasLoop { .. }
            | Expr::IsIn { .. } => {}
        }
    }

    /// What logic 0 runs in each cycle before the room's logic.
    ///
    /// `new.room` has given the player control, even if the handler that ran
    /// it had suspended it, so a hold ends first in a new room.
    ///
    /// While control is suspended, the arrow keys must not move `ego`, even
    /// if restoring a game gave the player control: `ego` moves only after
    /// the logics have run, in the direction they leave in `v6`.
    ///
    /// Otherwise a direction in `v6` is the player's, and `ego` faces that
    /// way: a diagonal is east or west, as when the interpreter chooses
    /// among four walking loops. This comes last, so that a suspended
    /// cycle changes nothing, and neither does one of a scripted walk, whose
    /// direction is not the player's.
    ///
    /// `restarts` is whether the game uses [`RESTART_WALK_FLAG`].
    pub fn each_cycle(self, restarts: bool) -> Vec<Instr> {
        let mut out = Vec::new();
        if self.control {
            out.push(Instr::If(
                Cond::IsSet(NEW_ROOM_FLAG),
                vec![Instr::Reset(HOLD_FLAG)],
            ));
        }
        if self.walks {
            out.extend(walk::each_cycle(self));
        }
        if self.plays {
            out.extend(play::each_cycle(self, restarts));
        }
        let walking = || Cond::IsSet(walk::WALK_FLAG);
        if self.control {
            let held = Cond::IsSet(HOLD_FLAG);
            out.push(Instr::If(
                if self.walks {
                    Cond::All(vec![held, Cond::Not(Box::new(walking()))])
                } else {
                    held
                },
                vec![Instr::ProgramControl, Instr::AssignN(EGO_DIR_VAR, 0)],
            ));
        }
        if self.facing {
            let face =
                |cond, way| Instr::If(cond, vec![Instr::AssignN(FACING_VAR, direction(way))]);
            let faces = [
                face(Cond::EqualN(EGO_DIR_VAR, 1), Direction::North),
                face(
                    Cond::All(vec![
                        Cond::GreaterN(EGO_DIR_VAR, 1),
                        Cond::LessN(EGO_DIR_VAR, 5),
                    ]),
                    Direction::East,
                ),
                face(Cond::EqualN(EGO_DIR_VAR, 5), Direction::South),
                face(Cond::GreaterN(EGO_DIR_VAR, 5), Direction::West),
            ];
            if self.walks {
                out.push(Instr::If(Cond::Not(Box::new(walking())), faces.to_vec()));
            } else {
                out.extend(faces);
            }
        }
        out
    }
}

/// Where `ego` is before a room has set it up, for [`Code::with_arrival`].
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    /// Its starting position.
    pub start: (u8, u8),
    /// Whether the game may start here.
    pub starts: bool,
    /// Whether `ego.move_to` may give a position (see [`places_ego`]).
    pub placed: bool,
}

/// Whether `game` can start `ego`'s walk again at a cel that is not its
/// standing cel: by giving it a view that keeps that out of the walk, with
/// `ego.set_view`, or by releasing a loop played while it has one.
pub fn restarts_walk(game: &Game) -> bool {
    let kept = |view: usize| game.views[view].walk_from == 1;
    game.ego_views.iter().any(|&(view, _)| kept(view))
        || (EgoUses::new(game).plays && game.ego_view.is_some_and(kept))
}

/// Shows a step of the walk rather than the standing cel, after `ego` has
/// been given a view with `walk_from = 1`, if it is walking.
///
/// `set.view` shows cel 0 if the new loop does not have `ego`'s cel, and
/// drawing or erasing any object, or showing the picture, then puts it on
/// the screen before the interpreter next advances it, for as long as a
/// message is open. So this shows cel 1, if the loop has it, and the walk
/// starts again there at the end of the cycle.
///
/// `scratch` is a variable that is free here. `ego` was not standing last
/// cycle, or in this one for a command's handler, if the still flag is not
/// set; at the start of a game, when it has not been, `ego` has no
/// direction.
pub fn show_step(scratch: u8) -> Instr {
    Instr::If(
        Cond::All(vec![
            Cond::Not(Box::new(Cond::IsSet(STILL_FLAG))),
            Cond::Not(Box::new(Cond::EqualN(EGO_DIR_VAR, 0))),
        ]),
        vec![
            Instr::CurrentCel(EGO, scratch),
            Instr::If(
                Cond::EqualN(scratch, STANDING_CEL),
                vec![
                    Instr::LastCel(EGO, scratch),
                    Instr::If(
                        Cond::GreaterN(scratch, STANDING_CEL),
                        vec![Instr::SetCel(EGO, 1), Instr::Set(RESTART_WALK_FLAG)],
                    ),
                ],
            ),
        ],
    )
}

/// Whether `game` changes `ego`'s view with `ego.set_view`, and so keeps
/// it in [`EGO_VIEW_VAR`].
pub fn changes_ego_view(game: &Game) -> bool {
    !game.ego_views.is_empty()
}

/// Whether `game` moves `ego` to a room with a position, and so keeps it
/// in [`ARRIVAL_X_VAR`] and [`ARRIVAL_Y_VAR`] until it arrives.
pub fn places_ego(game: &Game) -> bool {
    game.rooms
        .iter()
        .flat_map(|room| room.repeated())
        .chain(game.areas.iter().flat_map(|area| area.repeated()))
        .chain(game.commanded())
        .any(|stmts| {
            let mut found = false;
            ego_moves(stmts, &mut |_, placed| found |= placed);
            found
        })
}

/// Whether a typed command of `game` can move `ego` to a room, and
/// so keeps the room in [`DESTINATION_VAR`] until the room's logic leaves
/// for it.
pub fn commands_move_ego(game: &Game) -> bool {
    game.commanded().any(|stmts| {
        let mut found = false;
        ego_moves(stmts, &mut |_, _| found = true);
        found
    })
}

/// Calls `found` with the room and whether a position is given of every
/// `ego.move_to` in `stmts`, including those that can never run.
pub fn ego_moves(stmts: &[Stmt], found: &mut impl FnMut(usize, bool)) {
    for stmt in stmts {
        match stmt {
            Stmt::MoveEgo { room, position, .. } => found(*room, position.is_some()),
            Stmt::If {
                branches,
                otherwise,
            } => {
                for branch in branches {
                    ego_moves(&branch.body, found);
                }
                ego_moves(otherwise, found);
            }
            Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
                ego_moves(body, found)
            }
            Stmt::Print { .. }
            | Stmt::Quit { .. }
            | Stmt::Picture { .. }
            | Stmt::Assign { .. }
            | Stmt::Declare { .. }
            | Stmt::Show { .. }
            | Stmt::Default { .. }
            | Stmt::Move { .. }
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

/// The value of an argument that is known when the game is compiled.
fn known(expr: &Expr) -> u8 {
    let Expr::Int { digits, .. } = expr else {
        unreachable!("the argument is known");
    };
    digits.parse().expect("folded integers are in range")
}

/// The message shown when a program divides by zero.
pub const DIVISION_BY_ZERO: &str = "Questive runtime error: division by zero.";

/// Where a binding's value is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Var(u8),
    Flag(u8),
}

/// The slots of one kind still free, taken in order.
#[derive(Clone, Copy, Debug)]
struct Pool {
    /// The slots that may be used, one bit each.
    slots: [u128; 2],
    /// How many have been taken.
    used: usize,
}

impl Pool {
    /// The slots in `ranges` but not in `reserved`.
    fn new(ranges: &[RangeInclusive<u8>], reserved: &[u8]) -> Self {
        let mut slots = [0; 2];
        for slot in ranges.iter().flat_map(|range| range.clone()) {
            if !reserved.contains(&slot) {
                slots[usize::from(slot / 128)] |= 1 << (slot % 128);
            }
        }
        Pool { slots, used: 0 }
    }

    /// Every slot that may be used, in order.
    fn slots(&self) -> impl Iterator<Item = u8> + '_ {
        (0..=u8::MAX).filter(|&slot| self.slots[usize::from(slot / 128)] & (1 << (slot % 128)) != 0)
    }

    fn take(&mut self) -> Option<u8> {
        let slot = self.slots().nth(self.used)?;
        self.used += 1;
        Some(slot)
    }

    fn size(&self) -> usize {
        self.slots
            .iter()
            .map(|bits| bits.count_ones() as usize)
            .sum()
    }
}

/// Free variables and flags.
#[derive(Clone, Copy, Debug)]
struct Pools {
    vars: Pool,
    flags: Pool,
}

impl Pools {
    /// Every variable and flag the game's bindings may use.
    fn new(game: &Game) -> Self {
        let (vars, flags) = reserved(game);
        Pools {
            vars: Pool::new(VARS, &vars),
            flags: Pool::new(FLAGS, &flags),
        }
    }
}

/// The variables and flags `game` reserves besides those [`VARS`] and
/// [`FLAGS`] leave out, for what only some games need.
fn reserved(game: &Game) -> (Vec<u8>, Vec<u8>) {
    let (mut vars, mut flags) = (Vec::new(), Vec::new());
    if changes_ego_view(game) {
        vars.push(EGO_VIEW_VAR);
    }
    if places_ego(game) {
        vars.extend([ARRIVAL_X_VAR, ARRIVAL_Y_VAR]);
        flags.push(ARRIVAL_FLAG);
    }
    if commands_move_ego(game) {
        vars.push(DESTINATION_VAR);
    }
    if restarts_walk(game) {
        flags.push(RESTART_WALK_FLAG);
    }
    let uses = EgoUses::new(game);
    if uses.control {
        flags.push(HOLD_FLAG);
    }
    if uses.facing {
        vars.push(FACING_VAR);
    }
    if uses.walks {
        vars.extend(walk::VARS);
        flags.extend(walk::FLAGS);
    }
    if uses.plays {
        let (play_vars, play_flags) = play::reserved(uses);
        vars.extend(play_vars);
        flags.extend(play_flags);
    }
    (vars, flags)
}

/// The AGI animated objects other than `ego`, numbered from 1 in the order
/// of the objects' first declarations, unmanaged and managed together.
#[derive(Debug, Default)]
pub struct Animated {
    /// The number of each unmanaged object, by index into the game's
    /// objects.
    pub unmanaged: Vec<u8>,
    /// Whether each has a view of five or more loops, which logic 0 turns as
    /// it walks.
    pub turned: Vec<bool>,
    /// For each managed object, by index into the game's managed objects,
    /// how it is drawn, if it has a view.
    pub placed: Vec<Option<Placed>>,
}

/// How a managed object with a view is drawn.
#[derive(Debug)]
pub struct Placed {
    /// Its animated object.
    pub number: u8,
    /// The variables holding its column and row.
    pub x: u8,
    pub y: u8,
    /// Whether it can ever be in each room, by index into the game's rooms:
    /// the room it starts in, and those it is moved to, or every room if
    /// the player can drop it. A room sets up the objects that can be in it
    /// when it is entered, and only they are drawn or erased there.
    pub rooms: Vec<bool>,
}

/// No animated objects, for code that shows and places none.
static NO_ANIMATED: Animated = Animated {
    unmanaged: Vec::new(),
    turned: Vec::new(),
    placed: Vec::new(),
};

/// Where every binding is kept.
#[derive(Debug)]
pub struct Storage {
    /// The variables holding each managed object's position, if it has a
    /// view, by index into the game's managed objects. They come before
    /// every binding.
    pub positions: Vec<Option<(u8, u8)>>,
    /// What each unmanaged object that walks needs, by index into the game's
    /// objects. It comes next.
    walkers: Vec<Option<Walker>>,
    /// What each that can touch `ego` needs, likewise, which comes after that.
    touchers: Vec<Option<Toucher>>,
    /// For each global binding and each of an object's; `None` for a `let`
    /// with a known value, and for one of an object's that is never used.
    globals: Vec<Option<Slot>>,
    /// What is free after the global bindings, for temporaries in the main
    /// logic.
    after_globals: Pools,
    /// For each area, its bindings' slots, which follow the globals'. An
    /// area with no rooms has none.
    areas: Vec<Vec<Option<Slot>>>,
    /// For each area, its local bindings, which get their slots during
    /// code generation.
    area_locals: Vec<Vec<Local>>,
    /// For each room, its bindings' slots, which follow the areas', and
    /// what is free after them.
    rooms: Vec<(Vec<Option<Slot>>, Pools)>,
    /// For each room, its local bindings, which get their slots during
    /// code generation.
    locals: Vec<Vec<Local>>,
    /// What is free after the bindings of every area and of any one room,
    /// for the built-in commands and objects' handlers, which run after a
    /// room's logic, with its bindings and its areas' still live.
    after_rooms: Pools,
    /// For each managed object, the local bindings of its handlers.
    object_locals: Vec<Vec<Local>>,
    /// For each verb, those of its `default` block.
    verb_locals: Vec<Vec<Local>>,
    /// What the player typed, if it is found first (see
    /// [`verbs::finds_first`]). It comes before
    /// the bindings.
    pub typed: Option<Typed>,
    /// What the game does with `ego`.
    uses: EgoUses,
}

impl Storage {
    /// Unmanaged object `object`, if the game has anything to do with its
    /// walks.
    pub fn patrol(&self, animated: &Animated, object: usize) -> Option<Patrol> {
        Some(Patrol {
            walker: self.walkers[object]?,
            number: animated.unmanaged[object],
            turned: animated.turned[object],
        })
    }
}

/// Allocates storage for the bindings in `folded`, which is `game` folded.
pub fn allocate(game: &Game, folded: &Folded) -> Result<Storage, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut pools = Pools::new(game);
    let positions = game
        .managed
        .iter()
        .map(|object| {
            object.view.map(|_| {
                let mut take = || pools.vars.take().expect("15 objects' positions fit");
                (take(), take())
            })
        })
        .collect();
    let uses = EgoUses::new(game);
    let Pools { vars, flags } = &mut pools;
    let walkers = (0..game.objects.len())
        .map(|object| {
            uses.walkers.has(object).then(|| {
                // At most 7 variables and 6 flags for each of 15 objects.
                let var = || vars.take().expect("15 walking objects fit");
                let flag = || flags.take().expect("15 walking objects fit");
                Walker::new(uses, object, var, flag)
            })
        })
        .collect();
    let touchers = (0..game.objects.len())
        .map(|object| {
            uses.touchers.has(object).then(|| {
                let var = vars.take().expect("15 objects' contact fits");
                Toucher::new(var, flags.take().expect("15 objects' contact fits"))
            })
        })
        .collect();
    let typed = verbs::finds_first(game).then(|| {
        let own = game
            .rooms_respond()
            .then(|| pools.flags.take().expect("a flag fits"));
        let vars = &mut pools.vars;
        Typed::new(game, || vars.take().expect("12 variables fit"), own)
    });
    let globals = slots(&folded.globals, &mut pools, &mut diagnostics);
    let after_globals = pools;
    // An area with no rooms is never entered, so its bindings never live.
    let mut entered = vec![false; game.areas.len()];
    for room in &game.rooms {
        for area in game.chain(room.area) {
            entered[area] = true;
        }
    }
    let areas = folded
        .areas
        .iter()
        .zip(entered)
        .map(|(area, entered)| {
            if entered {
                slots(&area.bindings, &mut pools, &mut diagnostics)
            } else {
                vec![None; area.bindings.len()]
            }
        })
        .collect();
    let after_areas = pools;
    let rooms: Vec<(Vec<Option<Slot>>, Pools)> = folded
        .rooms
        .iter()
        .map(|room| {
            let mut pools = after_areas;
            let slots = slots(&room.bindings, &mut pools, &mut diagnostics);
            (slots, pools)
        })
        .collect();
    let mut after_rooms = after_areas;
    for (_, pools) in &rooms {
        after_rooms.vars.used = after_rooms.vars.used.max(pools.vars.used);
        after_rooms.flags.used = after_rooms.flags.used.max(pools.flags.used);
    }
    if diagnostics.is_empty() {
        Ok(Storage {
            positions,
            walkers,
            touchers,
            globals,
            after_globals,
            areas,
            area_locals: folded
                .areas
                .iter()
                .map(|area| area.locals.clone())
                .collect(),
            rooms,
            locals: folded
                .rooms
                .iter()
                .map(|room| room.locals.clone())
                .collect(),
            after_rooms,
            uses,
            object_locals: folded
                .managed
                .iter()
                .map(|object| object.locals.clone())
                .collect(),
            verb_locals: folded
                .verbs
                .iter()
                .map(|verb| verb.locals.clone())
                .collect(),
            typed,
        })
    } else {
        Err(diagnostics)
    }
}

/// Allocates slots for the bindings of one scope, reporting the first
/// binding of each type that does not fit.
fn slots(
    bindings: &[Binding],
    pools: &mut Pools,
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Option<Slot>> {
    let mut reported = [false; 2];
    bindings
        .iter()
        .map(|binding| {
            if !binding.used
                || !binding.mutable && matches!(binding.value, Expr::Int { .. } | Expr::Bool { .. })
            {
                return None;
            }
            let (pool, slot, kind): (&mut Pool, fn(u8) -> Slot, usize) = match binding.ty {
                Type::Int => (&mut pools.vars, Slot::Var, 0),
                Type::Bool => (&mut pools.flags, Slot::Flag, 1),
            };
            match pool.take() {
                Some(number) => Some(slot(number)),
                None => {
                    if !std::mem::replace(&mut reported[kind], true) {
                        diagnostics.push(out_of_storage(binding.span, binding.ty, pool.size()));
                    }
                    None
                }
            }
        })
        .collect()
}

#[cold]
#[inline(never)]
fn out_of_storage(span: Span, ty: Type, size: usize) -> Diagnostic {
    let (what, slots) = match ty {
        Type::Int => ("integer", "variables"),
        Type::Bool => ("boolean", "flags"),
    };
    Diagnostic::error(format!("not enough AGI {slots} for this {what}"))
        .with_span(span)
        .with_note(format!(
            "Questive can use {size} of AGI's 256 {slots}, for the global bindings, the \
             bindings of objects and of every area, the bindings of one room, the live \
             bindings of a handler and the values an expression works out on the way"
        ))
}

/// How many `default()` statements `stmts` contain, even ones that can
/// never run.
fn defaults(stmts: &[Stmt]) -> usize {
    stmts
        .iter()
        .map(|stmt| match stmt {
            Stmt::Default { .. } => 1,
            Stmt::If {
                branches,
                otherwise,
            } => {
                branches
                    .iter()
                    .map(|branch| defaults(&branch.body))
                    .sum::<usize>()
                    + defaults(otherwise)
            }
            Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
                defaults(body)
            }
            _ => 0,
        })
        .sum()
}

/// The first `default()` in `stmts`.
pub fn first_default(stmts: &[Stmt]) -> Option<Span> {
    stmts.iter().find_map(|stmt| match stmt {
        Stmt::Default { span } => Some(*span),
        Stmt::If {
            branches,
            otherwise,
        } => branches
            .iter()
            .find_map(|branch| first_default(&branch.body))
            .or_else(|| first_default(otherwise)),
        Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
            first_default(body)
        }
        _ => None,
    })
}

/// Makes an instruction with a variable and a value or another variable.
type Emit = fn(u8, u8) -> Instr;

/// An integer operand: a known value, or a variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operand {
    Const(u8),
    /// A binding's variable, which must not be changed.
    Var(u8),
    /// A temporary variable, which may be changed.
    Temp(u8),
}

/// Whose handler declares the local bindings being generated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Room(usize),
    Area(usize),
    /// A managed object, whose handlers run in the main logic.
    Object(usize),
    /// A verb, whose `default` block does too.
    Verb(usize),
}

/// What `default()` runs in a handler for a command.
struct DefaultAction<'a> {
    /// The command's default action.
    action: Action<'a>,
    /// The flag that records that it has run, if more than one `default()`
    /// could run.
    once: Option<u8>,
}

/// The default action of a command.
#[derive(Clone)]
pub enum Action<'a> {
    /// That of a built-in command.
    BuiltIn(Vec<Instr>),
    /// The `default` block of a verb, an index into the game's verbs, whose
    /// code is generated where it runs, among the handler's local bindings.
    Verb(usize, &'a [Stmt]),
}

/// Generates the code of one logic.
pub struct Code<'a> {
    storage: &'a Storage,
    /// The room whose logic this is, or `None` for the main logic.
    room: Option<usize>,
    /// What is free for local bindings and temporaries.
    pools: Pools,
    /// The room or area whose handler is being generated, if any.
    owner: Option<Owner>,
    /// The slot of each of the owner's local bindings that has one, set
    /// when its declaration is generated.
    locals: Vec<Option<Slot>>,
    /// The objects shown by this logic's code, by index into the game's
    /// objects, which its room sets up when it is entered.
    shown: BTreeSet<usize>,
    /// The number of each of the game's pictures that is used.
    pictures: &'a [Option<u8>],
    /// The number of each of the game's views that is used.
    views: &'a [Option<u8>],
    /// For each view that walks from cel 1, whether being given it restarts
    /// `ego`'s walk.
    walks: &'a [Option<bool>],
    /// Whether the game uses [`RESTART_WALK_FLAG`].
    restarts: bool,
    /// The number of each view `ego` can have, and how many loops it has.
    ego_loops: &'a [(u8, u8)],
    /// The logic number of each of the game's rooms.
    rooms: &'a [u8],
    /// The animated objects showing the game's objects.
    animated: &'a Animated,
    /// The game and its areas' folded handlers, for leaving the room.
    world: Option<(&'a Game, &'a Folded)>,
    /// Whether the code is a room's `on draw`, where assigning `picture`
    /// only chooses the picture the room will be shown with.
    drawing: bool,
    /// Whether the code is an `on key`, `on walk_end`, `on play_end` or `on
    /// touch` handler, or one of a room or an area for a command, which cannot
    /// change the picture.
    keying: bool,
    /// The calls of the methods whose code is being generated, outermost
    /// first.
    calls: Vec<Span>,
    /// Where `ego` is about to be put, for its position before the room has
    /// set it up.
    arrival: Option<Arrival>,
    /// Whether the code runs before a room has set `ego` up.
    arriving: bool,
    /// Whether the code is in a `with ego.suspend_control` block, or runs
    /// because of one, as an `on exit` does.
    suspended: bool,
    /// Whether the code is an `on walk_end` or `on play_end` handler, or
    /// runs because of one.
    /// The hold lasts at least until the last of them has run.
    ending: bool,
    /// Whether the code may run because of such a block in the main logic,
    /// which only the running game knows.
    commanded: bool,
    /// What `default()` runs, in a handler for a command.
    default: Option<DefaultAction<'a>>,
    /// Whether a local binding in scope did not fit. No code is output
    /// after an error, so the statements that could use it, up to the end
    /// of its block, are only checked, which avoids errors caused by the
    /// missing binding. Statements after the block cannot use it, so they
    /// are generated, and may report storage running out on their own.
    out_of_storage: bool,
    messages: &'a mut Messages,
    diagnostics: &'a mut Vec<Diagnostic>,
}

impl<'a> Code<'a> {
    /// Code for the main logic, or for the logic of room `room`.
    pub fn new(
        storage: &'a Storage,
        room: Option<usize>,
        messages: &'a mut Messages,
        diagnostics: &'a mut Vec<Diagnostic>,
    ) -> Self {
        let pools = match room {
            Some(room) => storage.rooms[room].1,
            None => storage.after_globals,
        };
        let locals = match room {
            Some(room) => vec![None; storage.locals[room].len()],
            None => Vec::new(),
        };
        Code {
            storage,
            room,
            pools,
            owner: room.map(Owner::Room),
            locals,
            shown: BTreeSet::new(),
            pictures: &[],
            views: &[],
            walks: &[],
            restarts: false,
            ego_loops: &[],
            rooms: &[],
            animated: &NO_ANIMATED,
            world: None,
            drawing: false,
            keying: false,
            calls: Vec::new(),
            arrival: None,
            arriving: false,
            suspended: false,
            ending: false,
            commanded: false,
            default: None,
            out_of_storage: false,
            messages,
            diagnostics,
        }
    }

    /// Gives the numbers of the game's pictures, for picture assignments.
    pub fn with_pictures(mut self, pictures: &'a [Option<u8>]) -> Self {
        self.pictures = pictures;
        self
    }

    /// Gives the numbers of the game's views, for `ego.set_view`.
    pub fn with_views(mut self, views: &'a [Option<u8>]) -> Self {
        self.views = views;
        self
    }

    /// Gives, for each of the game's views with `walk_from = 1`, whether
    /// being given it restarts `ego`'s walk (see [`super::lower`]'s
    /// `Walks`), and whether the game gives `ego` any of them (see
    /// [`restarts_walk`]).
    pub fn with_walks(mut self, walks: &'a [Option<bool>], given: bool) -> Self {
        self.walks = walks;
        self.restarts = given;
        self
    }

    /// Gives the number of each view `ego` can have, and how many loops it
    /// has.
    pub fn with_ego_loops(mut self, loops: &'a [(u8, u8)]) -> Self {
        self.ego_loops = loops;
        self
    }

    /// Gives the logic numbers of the game's rooms, for moving objects and
    /// testing where they are.
    pub fn with_rooms(mut self, rooms: &'a [u8]) -> Self {
        self.rooms = rooms;
        self
    }

    /// Gives the animated objects showing the game's objects.
    pub fn with_animated(mut self, animated: &'a Animated) -> Self {
        self.animated = animated;
        self
    }

    /// Gives where `ego` is before the room has set it up.
    pub fn with_arrival(mut self, arrival: Arrival) -> Self {
        self.arrival = Some(arrival);
        self
    }

    /// Gives the game and its folded handlers, for leaving the room.
    pub fn with_world(mut self, game: &'a Game, folded: &'a Folded) -> Self {
        self.world = Some((game, folded));
        self
    }

    /// Generates what a room's logic runs before going to room `target`:
    /// the `on exit` of each area `target` is not in, innermost first,
    /// while this room is still shown. `new.room` follows.
    pub fn leave(&mut self, target: usize, out: &mut Vec<Instr>) {
        let (game, folded) = self.world.expect("leaving needs the world");
        let room = self.room.expect("only a room's logic leaves it");
        let chain = game.chain(game.rooms[room].area);
        let common = chain
            .iter()
            .zip(game.chain(game.rooms[target].area))
            .take_while(|(a, b)| **a == *b)
            .count();
        // `on exit` is not a key handler, and may change the picture.
        let keying = std::mem::replace(&mut self.keying, false);
        for &area in chain[common..].iter().rev() {
            self.area_handler(area, &folded.areas[area].on_exit, out);
        }
        self.keying = keying;
        // `ego` keeps the loop it shows in the next room.
        self.release_loop(out);
    }

    /// [`Code::leave`], for an object's handler, which may be suspending
    /// the player's control.
    pub fn leave_for_command(&mut self, target: usize, out: &mut Vec<Instr>) {
        self.commanded = true;
        self.leave(target, out);
        self.commanded = false;
    }

    /// Releases `ego`'s loop if a play has locked it.
    fn release_loop(&self, out: &mut Vec<Instr>) {
        let uses = self.storage.uses;
        if !uses.plays {
            return;
        }
        let scratch = self.scratch();
        let walking: Vec<u8> = self
            .views
            .iter()
            .zip(self.walks)
            .filter(|(_, walks)| walks.is_some())
            .filter_map(|(number, _)| *number)
            .collect();
        let step = if walking.len() == self.ego_loops.len() {
            vec![show_step(scratch.0)]
        } else {
            walking
                .into_iter()
                .map(|view| Instr::If(Cond::EqualN(EGO_VIEW_VAR, view), vec![show_step(scratch.0)]))
                .collect()
        };
        out.push(play::release(uses, scratch, step));
    }

    /// Two variables that are free between statements. The main logic's
    /// handlers run between finding whether `ego` is still, which needs the
    /// position it had, and remembering the one it has; a room's run before
    /// both.
    fn scratch(&self) -> (u8, u8) {
        match self.room {
            Some(_) => (EGO_X_VAR, EGO_Y_VAR),
            None => (LAST_X_VAR, LAST_Y_VAR),
        }
    }

    /// Sets `flag` if `ego`'s view has loop `number`, and clears it
    /// otherwise.
    fn has_loop(&self, number: u8, flag: u8, out: &mut Vec<Instr>) {
        if self.always_has_loop(number) {
            out.push(Instr::Set(flag));
            return;
        }
        out.push(Instr::Reset(flag));
        for &(view, loops) in self.ego_loops {
            if loops > number {
                let shown = Cond::EqualN(EGO_VIEW_VAR, view);
                out.push(Instr::If(shown, vec![Instr::Set(flag)]));
            }
        }
    }

    /// Whether every view `ego` can have has loop `number`.
    fn always_has_loop(&self, number: u8) -> bool {
        self.ego_loops.iter().all(|&(_, loops)| loops > number)
    }

    /// `ego.play(NUMBER, TIME)`.
    fn play(&mut self, number: &Expr, time: &Expr, span: Span, out: &mut Vec<Instr>) -> Option<()> {
        if !self.always_has_loop(known(number)) {
            let flag = self.temp_flag(span)?;
            self.has_loop(known(number), flag, out);
            let error = format!(
                "Questive runtime error: ego's view has no loop {}.",
                known(number)
            );
            let message = self.message(escape(&error), span)?;
            out.push(Instr::If(
                Cond::Not(Box::new(Cond::IsSet(flag))),
                vec![Instr::Print(message), Instr::Quit(1)],
            ));
        }
        let uses = self.storage.uses;
        out.extend(play::start(uses, known(number), known(time), self.restarts));
        Some(())
    }

    /// `with ego.suspend_control { BODY }`.
    ///
    /// Stopping `ego` and taking control are enough: the interpreter goes
    /// on animating objects and reading other keys.
    fn suspend_control(&mut self, body: &[Stmt], span: Span, out: &mut Vec<Instr>) {
        // A block that runs because of another joins its hold, which ends
        // with the outer one.
        if self.suspended {
            self.stmts(body, out);
            return;
        }
        let pools = self.pools;
        let mut joined = None;
        // With scripted walks or plays, any handler can run during a hold an
        // earlier block began. A block that joins it does not end it, even if
        // it stops them: the handler's end does.
        let uses = self.storage.uses;
        if self.commanded || ((uses.walks || uses.plays) && !self.ending) {
            let Some(flag) = self.temp_flag(span) else {
                self.check_messages(body);
                return;
            };
            out.extend([
                Instr::Reset(flag),
                Instr::If(Cond::IsSet(HOLD_FLAG), vec![Instr::Set(flag)]),
            ]);
            joined = Some(flag);
        }
        out.extend([Instr::Set(HOLD_FLAG), Instr::ProgramControl]);
        let stand = Instr::AssignN(EGO_DIR_VAR, 0);
        out.push(if self.storage.uses.walks {
            // A scripted walk goes on.
            Instr::If(
                Cond::Not(Box::new(Cond::IsSet(walk::WALK_FLAG))),
                vec![stand],
            )
        } else {
            stand
        });
        self.suspended = true;
        self.stmts(body, out);
        self.suspended = false;
        match joined {
            Some(flag) => {
                let mut settle = Vec::new();
                self.settle(&mut settle);
                if !settle.is_empty() {
                    out.push(Instr::If(Cond::Not(Box::new(Cond::IsSet(flag))), settle));
                }
            }
            None => self.settle(out),
        }
        self.pools = pools;
    }

    /// Ends the hold a `with` block began, if there is one and nothing it
    /// waits for is left: no scripted walk or play, and no handler of their
    /// ends running or still to run. That releases a locked loop, before the
    /// player gets control.
    fn settle(&self, out: &mut Vec<Instr>) {
        let uses = self.storage.uses;
        if self.ending || !uses.suspends {
            return;
        }
        let mut end = vec![Instr::Reset(HOLD_FLAG)];
        self.release_loop(&mut end);
        end.push(Instr::PlayerControl);
        if uses.walks || uses.plays {
            let mut done = vec![Cond::IsSet(HOLD_FLAG)];
            if uses.walks {
                done.extend(walk::idle());
            }
            if uses.plays {
                done.extend(play::idle());
            }
            out.push(Instr::If(Cond::All(done), end));
        } else {
            // Only the end of a block comes here, and nothing outlasts one.
            out.extend(end);
        }
    }

    /// Generates what a room's logic runs when a scripted walk has ended:
    /// each `on walk_end` handler in `handlers`, of an area or, for `None`,
    /// the room, unless one before it has discarded the event.
    pub fn walk_end(&mut self, handlers: &[(Option<usize>, &[Stmt])], out: &mut Vec<Instr>) {
        if self.storage.uses.walks {
            self.end(walk::WALK_END_FLAG, handlers, out);
        }
    }

    /// [`Code::walk_end`], for a play and `on play_end`, which comes after
    /// it.
    pub fn play_end(&mut self, handlers: &[(Option<usize>, &[Stmt])], out: &mut Vec<Instr>) {
        if self.storage.uses.plays {
            self.end(play::PLAY_END_FLAG, handlers, out);
        }
    }

    /// Runs `handlers` for the event `flag` stands for. If the other event is
    /// still to be handled, the hold does not end here.
    fn end(&mut self, flag: u8, handlers: &[(Option<usize>, &[Stmt])], out: &mut Vec<Instr>) {
        let pending = || Cond::IsSet(flag);
        let mut body = Vec::new();
        self.ending = true;
        for &(area, stmts) in handlers {
            let mut code = Vec::new();
            self.key_handler(area, stmts, &mut code);
            if body.is_empty() {
                body = code;
            } else if !code.is_empty() {
                body.push(Instr::If(pending(), code));
            }
        }
        self.ending = false;
        body.push(Instr::Reset(flag));
        self.settle(&mut body);
        out.push(Instr::If(pending(), body));
    }

    /// As [`Storage::patrol`].
    fn patrol(&self, object: usize) -> Option<Patrol> {
        self.storage.patrol(self.animated, object)
    }

    /// Generates what a room's logic runs when a walk of unmanaged object
    /// `object` has ended, as [`Code::walk_end`] does for `ego`, which comes
    /// first. The player's control has nothing to do with it.
    pub fn object_walk_end(
        &mut self,
        object: usize,
        handlers: &[(Option<usize>, &[Stmt])],
        out: &mut Vec<Instr>,
    ) {
        let ended = self.patrol(object).expect("a walking object").walker.ended;
        let mut body = Vec::new();
        for &(area, stmts) in handlers {
            let mut code = Vec::new();
            self.key_handler(area, stmts, &mut code);
            if body.is_empty() {
                body = code;
            } else if !code.is_empty() {
                body.push(Instr::If(Cond::IsSet(ended), code));
            }
        }
        if !body.is_empty() {
            body.push(Instr::Reset(ended));
            out.push(Instr::If(Cond::IsSet(ended), body));
        }
    }

    /// Generates `handlers` of `on touch(OBJECT)`, for the areas' and the
    /// room's fragments. They all run, whatever one of them does.
    pub fn touch(&mut self, handlers: &[(Option<usize>, &[Stmt])], out: &mut Vec<Instr>) {
        for &(area, stmts) in handlers {
            self.key_handler(area, stmts, out);
        }
    }

    /// Generates what finds out in each cycle whether `ego` and unmanaged
    /// object `object` begin to touch, given their bodies, and returns it with
    /// its storage. `span` is where to report that no variables are free.
    pub fn contact(
        &mut self,
        object: usize,
        body: Body,
        egos: &[(u8, Body)],
        span: Span,
    ) -> Option<(Toucher, Vec<Instr>)> {
        let toucher = self.storage.touchers[object].expect("an object that can touch");
        let pools = self.pools;
        let mut pair = || Some((self.pools.vars.take()?, self.pools.vars.take()?));
        let scratch = (|| {
            Some(Scratch {
                ego: pair()?,
                object: pair()?,
                past: pair()?,
            })
        })();
        self.pools = pools;
        let Some(scratch) = scratch else {
            self.diagnostics.push(
                Diagnostic::error("not enough AGI variables for `on touch` in this room")
                    .with_span(span)
                    .with_note(
                        "finding out whether two touch takes 6 variables that the global \
                         bindings, the bindings of every area and the bindings of this room \
                         leave free",
                    ),
            );
            return None;
        };
        let number = self.animated.unmanaged[object];
        Some((toucher, toucher.each_cycle(number, body, egos, scratch)))
    }

    /// Evaluates an unmanaged object's column if `column`, or its row. The
    /// room sets it up, at 0, 0, until it is shown.
    fn object_position(
        &mut self,
        object: usize,
        column: bool,
        span: Span,
        out: &mut Vec<Instr>,
    ) -> Option<Operand> {
        self.shown.insert(object);
        let at = self.temp_var(span)?;
        let pools = self.pools;
        let other = self.temp_var(span)?;
        self.pools = pools;
        let (x, y) = if column { (at, other) } else { (other, at) };
        out.push(Instr::GetPosn(self.animated.unmanaged[object], x, y));
        Some(Operand::Temp(at))
    }

    /// Evaluates `ego.x()` or `ego.y()`: `ego`'s column if `column`, or its
    /// row. Before `ego` is set up for a room, it is where it will be put:
    /// `new.room` has already moved it to the edge it enters at, but a
    /// starting position, or one given to `ego.move_to`, comes later.
    fn position(&mut self, column: bool, span: Span, out: &mut Vec<Instr>) -> Option<Operand> {
        let at = self.temp_var(span)?;
        let arrival = self
            .arriving
            .then(|| self.arrival.expect("where `ego` arrives is given"));
        let start = |arrival: Arrival| {
            let (x, y) = arrival.start;
            Instr::AssignN(at, if column { x } else { y })
        };
        if let (Some(arrival), None) = (arrival, self.room) {
            // A global binding: the game is starting.
            out.push(start(arrival));
            return Some(Operand::Temp(at));
        }
        let pools = self.pools;
        let other = self.temp_var(span)?;
        self.pools = pools;
        let (x, y) = if column { (at, other) } else { (other, at) };
        out.push(Instr::GetPosn(EGO, x, y));
        if let Some(arrival) = arrival {
            if arrival.starts {
                out.push(Instr::If(Cond::IsSet(PLACE_EGO_FLAG), vec![start(arrival)]));
            }
            if arrival.placed {
                let from = if column { ARRIVAL_X_VAR } else { ARRIVAL_Y_VAR };
                out.push(Instr::If(
                    Cond::IsSet(ARRIVAL_FLAG),
                    vec![Instr::AssignV(at, from)],
                ));
            }
        }
        Some(Operand::Temp(at))
    }

    /// Code for the built-in commands and the objects' handlers, in the main
    /// logic. They run after the room's logic, so their local bindings and
    /// temporaries come after every room's bindings.
    pub fn for_commands(mut self) -> Self {
        self.pools = self.storage.after_rooms;
        self
    }

    /// Generates the code of the handlers of managed object `object` for
    /// one command, `stmts`, in which `default()` runs `action`, once.
    pub fn object_handler(
        &mut self,
        object: usize,
        stmts: &[Stmt],
        action: Action<'a>,
        out: &mut Vec<Instr>,
    ) {
        let locals = std::mem::replace(
            &mut self.locals,
            vec![None; self.storage.object_locals[object].len()],
        );
        let owner = self.owner.replace(Owner::Object(object));
        self.responding(stmts, action, out);
        self.locals = locals;
        self.owner = owner;
    }

    /// Generates the code of `stmts`, the handlers for a command of area
    /// `area` or, for `None`, the room, in which `default()` runs `action`,
    /// once.
    pub fn command_handler(
        &mut self,
        area: Option<usize>,
        stmts: &[Stmt],
        action: Action<'a>,
        out: &mut Vec<Instr>,
    ) {
        self.keying = true;
        let around = area.map(|area| {
            let locals = vec![None; self.storage.area_locals[area].len()];
            (
                std::mem::replace(&mut self.locals, locals),
                self.owner.replace(Owner::Area(area)),
            )
        });
        self.responding(stmts, action, out);
        if let Some((locals, owner)) = around {
            (self.locals, self.owner) = (locals, owner);
        }
        self.keying = false;
    }

    /// Generates `stmts`, in which `default()` runs `action`, once.
    fn responding(&mut self, stmts: &[Stmt], action: Action<'a>, out: &mut Vec<Instr>) {
        let pools = self.pools;
        let mut once = None;
        if defaults(stmts) > 1 {
            match self.pools.flags.take() {
                Some(flag) => {
                    out.push(Instr::Reset(flag));
                    once = Some(flag);
                }
                None => {
                    let span = first_default(stmts).expect("a `default()`");
                    self.diagnostics.push(
                        Diagnostic::error("not enough AGI flags to run `default()` only once")
                            .with_span(span)
                            .with_note(
                                "a flag records whether one of the command's `default()` \
                                 statements has run, and the global bindings, the bindings of \
                                 every area and of the largest room leave none free",
                            ),
                    );
                }
            }
        }
        self.default = Some(DefaultAction { action, once });
        self.stmts(stmts, out);
        self.default = None;
        self.pools = pools;
    }

    /// The number of the message `text`, one of the built-in commands'
    /// responses, for a `default()` at `span`.
    pub fn response(&mut self, text: &str, span: Span) -> u8 {
        // No code is output after an error.
        self.message(text.as_bytes().to_vec(), span).unwrap_or(0)
    }

    /// Generates the code of verb `verb`'s `default` block, `stmts`.
    pub fn verb_default(&mut self, verb: usize, stmts: &[Stmt], out: &mut Vec<Instr>) {
        let locals = vec![None; self.storage.verb_locals[verb].len()];
        let locals = std::mem::replace(&mut self.locals, locals);
        let owner = self.owner.replace(Owner::Verb(verb));
        let pools = self.pools;
        self.stmts(stmts, out);
        self.pools = pools;
        self.locals = locals;
        self.owner = owner;
    }

    /// The room number the interpreter records for an item at `location`.
    fn item_room(&self, location: Location) -> u8 {
        item_room(location, self.rooms)
    }

    /// Generates a room's `on draw`, in which picture assignments only
    /// choose the picture the room is shown with.
    pub fn draw(&mut self, stmts: &[Stmt], out: &mut Vec<Instr>) {
        (self.drawing, self.arriving) = (true, true);
        self.stmts(stmts, out);
        (self.drawing, self.arriving) = (false, false);
    }

    /// Initializes `bindings`, which are the global bindings in the main
    /// logic, or the room's bindings in a room's logic, in order.
    pub fn initialize(&mut self, bindings: &[Binding], out: &mut Vec<Instr>) {
        let slots = match self.room {
            Some(room) => &self.storage.rooms[room].0,
            None => &self.storage.globals,
        };
        self.arriving = self.room.is_none();
        for (binding, slot) in bindings.iter().zip(slots) {
            if let Some(slot) = *slot {
                self.statement(
                    |code, out| code.assign(slot, None, &binding.value, out),
                    out,
                );
            }
        }
        self.arriving = false;
    }

    /// Initializes the bindings of area `area`, `bindings`, in order, before
    /// the room is set up.
    pub fn initialize_area(&mut self, area: usize, bindings: &[Binding], out: &mut Vec<Instr>) {
        self.arriving = true;
        for (binding, slot) in bindings.iter().zip(&self.storage.areas[area]) {
            if let Some(slot) = *slot {
                self.statement(
                    |code, out| code.assign(slot, None, &binding.value, out),
                    out,
                );
            }
        }
        self.arriving = false;
    }

    /// Generates the code of an `on key` handler of area `area`, or of the
    /// room if `area` is `None`.
    pub fn key_handler(&mut self, area: Option<usize>, stmts: &[Stmt], out: &mut Vec<Instr>) {
        self.keying = true;
        match area {
            Some(area) => self.area_handler(area, stmts, out),
            None => self.stmts(stmts, out),
        }
        self.keying = false;
    }

    /// Generates the code of a handler of area `area`, whose local bindings
    /// are the area's.
    pub fn area_handler(&mut self, area: usize, stmts: &[Stmt], out: &mut Vec<Instr>) {
        let locals = std::mem::replace(
            &mut self.locals,
            vec![None; self.storage.area_locals[area].len()],
        );
        let owner = self.owner.replace(Owner::Area(area));
        self.stmts(stmts, out);
        self.locals = locals;
        self.owner = owner;
    }

    /// Generates `body` to run only if variable `var` is outside `range`.
    /// AGI has no `||`, but its arithmetic wraps, so `var - start` is
    /// greater than `end - start` exactly when `var` is outside the range.
    /// If `body` generates no code, nothing is generated, not even the
    /// test, so it needs no temporary.
    pub fn unless_in(
        &mut self,
        var: u8,
        range: RangeInclusive<u8>,
        body: impl FnOnce(&mut Self, &mut Vec<Instr>),
        span: Span,
        out: &mut Vec<Instr>,
    ) {
        let (start, end) = range.into_inner();
        let mut inner = Vec::new();
        body(self, &mut inner);
        if inner.is_empty() {
            return;
        }
        // The condition is tested before the body runs, so the temporary
        // may be one the body uses too.
        let pools = self.pools;
        let Some(temp) = self.temp_var(span) else {
            return;
        };
        self.pools = pools;
        out.extend([
            Instr::AssignV(temp, var),
            Instr::SubN(temp, start),
            Instr::If(Cond::GreaterN(temp, end - start), inner),
        ]);
    }

    /// Generates the code of a handler or a block. The slots of the local
    /// bindings it declares are free again after it, and a local of its
    /// that did not fit is out of scope.
    pub fn stmts(&mut self, stmts: &[Stmt], out: &mut Vec<Instr>) {
        let pools = self.pools;
        let out_of_storage = self.out_of_storage;
        for stmt in stmts {
            if self.out_of_storage {
                self.check_messages(std::slice::from_ref(stmt));
            } else {
                self.stmt(stmt, out);
            }
        }
        self.pools = pools;
        self.out_of_storage = out_of_storage;
    }

    /// Generates code with `generate`, then releases the temporaries it
    /// used. Code generation stops at the first error in a statement.
    fn statement(
        &mut self,
        generate: impl FnOnce(&mut Self, &mut Vec<Instr>) -> Option<()>,
        out: &mut Vec<Instr>,
    ) {
        let pools = self.pools;
        let _ = generate(self, out);
        self.pools = pools;
    }

    fn stmt(&mut self, stmt: &Stmt, out: &mut Vec<Instr>) {
        match stmt {
            Stmt::Print { text } => self.print(text, out),
            Stmt::Move {
                object,
                to,
                position,
                span,
            } => self.move_object(*object, *to, position.as_ref(), *span, out),
            Stmt::Quit { .. } => out.push(Instr::Quit(1)),
            Stmt::MoveEgo { room, position, .. } => {
                // In a room's logic, the areas left run their `on exit`
                // first. `new.room` would put `ego` at the edge opposite
                // one it touched, even one without an exit.
                if self.room.is_some() {
                    self.leave(*room, out);
                    out.push(Instr::AssignN(EGO_EDGE_VAR, 0));
                }
                if let Some((x, y)) = position {
                    let value = |expr: &Expr| match expr {
                        Expr::Int { digits, .. } => digits.parse().expect("a checked position"),
                        _ => unreachable!("a position is known"),
                    };
                    out.extend([
                        Instr::AssignN(ARRIVAL_X_VAR, value(x)),
                        Instr::AssignN(ARRIVAL_Y_VAR, value(y)),
                        Instr::Set(ARRIVAL_FLAG),
                    ]);
                }
                match self.room {
                    Some(_) => out.push(Instr::NewRoom(self.rooms[*room])),
                    // In an object's handler, in logic 0, the room the
                    // player is in leaves for the destination, with its
                    // own code for its areas' `on exit`.
                    None => out.extend([
                        Instr::AssignN(DESTINATION_VAR, self.rooms[*room]),
                        Instr::CallV(0),
                    ]),
                }
            }
            Stmt::Default { .. } => {
                let default = self.default.as_ref().expect("`default()` is in a handler");
                let once = default.once;
                let mut code: Vec<Instr> = once.map(Instr::Set).into_iter().collect();
                match default.action.clone() {
                    Action::BuiltIn(action) => code.extend(action),
                    Action::Verb(verb, stmts) => {
                        // The handler goes on, and ends what this may have
                        // to at its own end.
                        let stmts = match stmts {
                            [stmts @ .., Stmt::EndHandler { .. }] => stmts,
                            stmts => stmts,
                        };
                        // Its picture changes are reported where it runs on
                        // its own.
                        let keying = std::mem::replace(&mut self.keying, true);
                        self.verb_default(verb, stmts, &mut code);
                        self.keying = keying;
                    }
                }
                match once {
                    Some(flag) => {
                        out.push(Instr::If(Cond::Not(Box::new(Cond::IsSet(flag))), code));
                    }
                    None => out.extend(code),
                }
            }
            // Reported once, before any code is generated, as an area's
            // handlers are generated in each of its rooms.
            Stmt::Picture { .. } if self.keying => {}
            Stmt::Picture { span, .. } if self.room.is_none() => {
                let what = match self.owner {
                    Some(Owner::Verb(_)) => "a verb's `default`",
                    _ => "an object's handler for a command",
                };
                let error = command_picture(what, *span);
                self.diagnostics.push(called(error, &self.calls));
            }
            Stmt::Picture { picture, .. } => {
                let number = self.pictures[*picture].expect("an assigned picture is used");
                if self.drawing {
                    out.push(Instr::AssignN(PICTURE_VAR, number));
                } else {
                    // Drawing a picture takes the objects out of the
                    // picture buffer and puts them back over the new
                    // picture, and `show.pic` shows the whole scene at
                    // once (`Picture` and `ShowPic` in Sierra's
                    // `PICTURE.C`).
                    out.push(Instr::If(
                        Cond::Not(Box::new(Cond::EqualN(PICTURE_VAR, number))),
                        vec![
                            Instr::AssignN(PICTURE_VAR, number),
                            Instr::LoadPic(PICTURE_VAR),
                            Instr::DrawPic(PICTURE_VAR),
                            Instr::DiscardPic(PICTURE_VAR),
                            Instr::ShowPic,
                        ],
                    ));
                }
            }
            Stmt::Assign { var, op, value, .. } => {
                let slot = self.slot(*var);
                self.statement(|code, out| code.assign(slot, *op, value, out), out);
            }
            Stmt::If {
                branches,
                otherwise,
            } => self.statement(|code, out| code.if_chain(branches, otherwise, out), out),
            Stmt::Block { body } => self.stmts(body, out),
            Stmt::Call { body, span } => {
                self.calls.push(*span);
                self.stmts(body, out);
                self.calls.pop();
            }
            Stmt::SuspendControl { body, span } => self.suspend_control(body, *span, out),
            Stmt::Declare { local, value } => self.declare(*local, value, out),
            Stmt::Walk {
                direction,
                distance,
                step,
                ..
            } => self.statement(
                |code, out| {
                    let distance = code.int(distance, out)?;
                    let (uses, main) = (code.storage.uses, code.room.is_none());
                    out.extend(walk::start(uses, *direction, distance, known(step), main));
                    Some(())
                },
                out,
            ),
            Stmt::Play { number, time, span } => {
                self.statement(|code, out| code.play(number, time, *span, out), out);
            }
            Stmt::ReleaseLoop { .. } => self.release_loop(out),
            Stmt::Stop { .. } => {
                let uses = self.storage.uses;
                if uses.walks {
                    out.extend(walk::stop(uses));
                }
                if uses.plays {
                    out.extend(play::stop());
                }
            }
            // An `on exit` that a block's `ego.move_to` runs, or may be run by,
            // is not the end of that block's handler.
            Stmt::EndHandler { stops } => {
                let uses = self.storage.uses;
                let ends = uses.plays || (*stops && uses.walks);
                if ends && !self.suspended && !self.commanded {
                    self.settle(out);
                }
            }
            // `ego` is given the view from now on. Outside `on draw` it is
            // shown at once; `on draw` runs before `ego` is set up for the
            // room, which then uses the view chosen.
            Stmt::SetView { view, .. } => {
                let number = self.views[*view].expect("a view `ego` is given is used");
                if !self.drawing {
                    self.release_loop(out);
                }
                out.push(Instr::AssignN(EGO_VIEW_VAR, number));
                // A restart the last view asked for, in this cycle or
                // before leaving the last room, is not this view's.
                if self.restarts {
                    out.push(Instr::Reset(RESTART_WALK_FLAG));
                }
                if !self.drawing {
                    out.extend([Instr::LoadView(number), Instr::SetView(EGO, number)]);
                    if let Some(restarts) = self.walks[*view] {
                        out.push(show_step(self.scratch().0));
                        if restarts {
                            out.push(Instr::Set(RESTART_WALK_FLAG));
                        }
                    }
                }
            }
            Stmt::Show { object, x, y, .. } => {
                // `position` needs the object not to be drawn, and `erase`
                // and `draw` leave its cel alone, so it keeps its phase.
                let number = self.animated.unmanaged[*object];
                self.shown.insert(*object);
                out.extend([
                    Instr::Erase(number),
                    Instr::Position(number, coordinate(x), coordinate(y)),
                    Instr::Draw(number),
                ]);
                if let Some(patrol) = self.patrol(*object) {
                    out.extend(patrol.shown(self.scratch().0));
                }
            }
            Stmt::WalkTo {
                object, x, y, step, ..
            } => {
                self.shown.insert(*object);
                let patrol = self.patrol(*object).expect("a walking object");
                let (x, y) = (coordinate(x), coordinate(y));
                out.extend(patrol.start(x, y, known(step), self.scratch().0));
            }
            // An object that never walks has nothing to stop.
            Stmt::StopObject { object, .. } => {
                if let Some(patrol) = self.patrol(*object) {
                    out.extend(patrol.stop());
                }
            }
        }
    }

    /// Moves a managed object, and gives it `position`, if any. Outside
    /// `on draw`, an object that can be in this logic's room is drawn at
    /// once if it moves into it or within it, and erased if it moves out:
    /// the room is the one the player is in whenever its logic runs. `on
    /// draw` only changes where the object is, as the room is drawn after it.
    fn move_object(
        &mut self,
        object: usize,
        to: Location,
        position: Option<&(Expr, Expr)>,
        span: Span,
        out: &mut Vec<Instr>,
    ) {
        let item = item(object);
        match to {
            Location::Ego => out.push(Instr::Get(item)),
            Location::Nowhere => out.push(Instr::Drop(item)),
            Location::Room(_) => {
                let room = self.item_room(to);
                self.statement(
                    |code, out| {
                        let temp = code.temp_var(span)?;
                        out.extend([Instr::AssignN(temp, room), Instr::Put(item, temp)]);
                        Some(())
                    },
                    out,
                );
            }
        }
        let Some(placed) = self.animated.placed.get(object).and_then(Option::as_ref) else {
            return;
        };
        if let Some((x, y)) = position {
            out.extend([
                Instr::AssignN(placed.x, coordinate(x)),
                Instr::AssignN(placed.y, coordinate(y)),
            ]);
        }
        let Some(here) = self.room else {
            // In an object's handler, which runs in whichever room the
            // player is in, `v0`. An object that is not set up in it is not
            // drawn, so erasing it does nothing (`Erase` in Sierra's
            // `DRAW.C`).
            out.push(Instr::Erase(placed.number));
            if let Location::Room(room) = to
                && placed.rooms[room]
            {
                out.push(Instr::If(
                    Cond::EqualN(0, self.item_room(to)),
                    draw_placed(placed).to_vec(),
                ));
            }
            return;
        };
        if self.drawing || !placed.rooms[here] {
            return;
        }
        // `position.v` needs the object not to be drawn; `get.posn` records
        // where the interpreter drew it, which may be nearby.
        out.push(Instr::Erase(placed.number));
        if to == Location::Room(here) {
            out.extend(draw_placed(placed));
        }
    }

    /// The objects this logic's code shows, by index into the game's
    /// objects, in order.
    pub fn shown(&self) -> &BTreeSet<usize> {
        &self.shown
    }

    /// Takes a slot for a local binding, which keeps it until the end of
    /// its block, and initializes it.
    fn declare(&mut self, index: usize, value: &Expr, out: &mut Vec<Instr>) {
        let local = match self.owner.expect("local bindings are declared in handlers") {
            Owner::Room(room) => &self.storage.locals[room][index],
            Owner::Area(area) => &self.storage.area_locals[area][index],
            Owner::Object(object) => &self.storage.object_locals[object][index],
            Owner::Verb(verb) => &self.storage.verb_locals[verb][index],
        };
        if !local.mutable && matches!(value, Expr::Int { .. } | Expr::Bool { .. }) {
            // Known: its uses have been replaced by its value.
            return;
        }
        let (pool, slot): (&mut Pool, fn(u8) -> Slot) = match local.ty {
            Type::Int => (&mut self.pools.vars, Slot::Var),
            Type::Bool => (&mut self.pools.flags, Slot::Flag),
        };
        let Some(number) = pool.take() else {
            let size = pool.size();
            self.diagnostics
                .push(out_of_storage(local.span, local.ty, size));
            self.out_of_storage = true;
            return;
        };
        let slot = slot(number);
        self.locals[index] = Some(slot);
        self.statement(|code, out| code.assign(slot, None, value, out), out);
    }

    fn slot(&self, var: Var) -> Slot {
        let slot = match var {
            Var::Global(index) => self.storage.globals[index],
            Var::Room(index) => {
                self.storage.rooms[self.room.expect("room bindings are used in rooms")].0[index]
            }
            Var::Local(index) => self.locals[index],
            Var::Area(area, index) => self.storage.areas[area][index],
        };
        slot.expect("a binding whose value is not known has storage")
    }

    /// Numbers a message, reporting an error at `span` if there are too
    /// many.
    fn message(&mut self, text: Vec<u8>, span: Span) -> Option<u8> {
        let number = self.messages.number(text);
        if number.is_none() {
            let error = if self.room.is_some() {
                Diagnostic::error("too many different messages in one room for AGI")
            } else {
                Diagnostic::error("too many different messages in what commands run for AGI")
                    .with_note(
                        "the messages of every object's handlers for commands, and of every \
                         verb's `default`, are in the main logic, with the built-in commands' \
                         responses",
                    )
            };
            self.diagnostics.push(
                error
                    .with_span(span)
                    .with_note("an AGI logic holds at most 255 messages"),
            );
        }
        number
    }

    /// `SLOT = VALUE`, or `SLOT OP= VALUE`.
    fn assign(
        &mut self,
        slot: Slot,
        op: Option<BinaryOp>,
        value: &Expr,
        out: &mut Vec<Instr>,
    ) -> Option<()> {
        match (slot, op) {
            (Slot::Var(var), None) => match self.int(value, out)? {
                Operand::Const(n) => out.push(Instr::AssignN(var, n)),
                Operand::Var(other) | Operand::Temp(other) => {
                    if other != var {
                        out.push(Instr::AssignV(var, other));
                    }
                }
            },
            (Slot::Var(var), Some(op)) => {
                let operand = self.int(value, out)?;
                self.arithmetic(op, var, operand, value.span(), out)?;
            }
            (Slot::Flag(flag), _) => match value {
                Expr::Bool { value, .. } => {
                    out.push(if *value {
                        Instr::Set(flag)
                    } else {
                        Instr::Reset(flag)
                    });
                }
                _ => {
                    // Evaluated elsewhere first, since the value may use
                    // the flag.
                    let temp = self.temp_flag(value.span())?;
                    self.flag(value, temp, out)?;
                    out.extend([
                        Instr::Reset(flag),
                        Instr::If(Cond::IsSet(temp), vec![Instr::Set(flag)]),
                    ]);
                }
            },
        }
        Some(())
    }

    fn if_chain(
        &mut self,
        branches: &[Branch],
        otherwise: &[Stmt],
        out: &mut Vec<Instr>,
    ) -> Option<()> {
        // A branch whose condition is known false is never taken, and
        // neither are the branches after one known true, nor the `else`.
        // They generate no code, but their messages are still checked.
        let mut live = Vec::new();
        let mut live_otherwise = Some(otherwise);
        let mut dead: Vec<&[Stmt]> = Vec::new();
        let mut decided = false;
        for branch in branches {
            match branch.condition {
                _ if decided => dead.push(&branch.body),
                Expr::Bool { value: false, .. } => dead.push(&branch.body),
                Expr::Bool { value: true, .. } => {
                    decided = true;
                    live_otherwise = Some(&branch.body);
                }
                _ => live.push(branch),
            }
        }
        if decided {
            dead.push(otherwise);
        }
        for body in dead {
            self.check_messages(body);
        }
        let otherwise = live_otherwise.filter(|body| !body.is_empty());
        // If generating a condition fails, the branches from there on are
        // not lowered, but their messages are still checked.
        let rest = |code: &mut Self, from: usize| {
            for branch in &live[from..] {
                code.check_messages(&branch.body);
            }
            code.check_messages(otherwise.unwrap_or_default());
        };
        match (&live[..], otherwise) {
            ([], None) => {}
            ([], Some(body)) => self.stmts(body, out),
            ([branch], None) => {
                let pools = self.pools;
                let Some(cond) = self.cond(&branch.condition, out) else {
                    rest(self, 0);
                    return None;
                };
                // The temporaries for the condition are free once it has
                // been tested.
                self.pools = pools;
                let mut body = Vec::new();
                self.stmts(&branch.body, &mut body);
                out.push(Instr::If(cond, body));
            }
            _ => {
                let Some(done) = self.temp_flag(live[0].condition.span()) else {
                    rest(self, 0);
                    return None;
                };
                out.push(Instr::Reset(done));
                for (index, branch) in live.iter().enumerate() {
                    let mut code = Vec::new();
                    let pools = self.pools;
                    let Some(cond) = self.cond(&branch.condition, &mut code) else {
                        rest(self, index);
                        return None;
                    };
                    self.pools = pools;
                    let mut body = vec![Instr::Set(done)];
                    self.stmts(&branch.body, &mut body);
                    code.push(Instr::If(cond, body));
                    if index == 0 {
                        out.extend(code);
                    } else {
                        out.push(Instr::If(Cond::Not(Box::new(Cond::IsSet(done))), code));
                    }
                }
                if let Some(body) = otherwise {
                    let mut code = Vec::new();
                    self.stmts(body, &mut code);
                    out.push(Instr::If(Cond::Not(Box::new(Cond::IsSet(done))), code));
                }
            }
        }
        Some(())
    }

    /// `print(text)`. A boolean whose value is not known is copied into one
    /// of the [`FORMAT_STRINGS`] first, as `true` or `false`, once however
    /// often the message shows it.
    fn print(&mut self, text: &Text, out: &mut Vec<Instr>) {
        let errors = check_text(text);
        if !errors.is_empty() {
            // Several places may have a copy of it.
            diagnostic::add_new(self.diagnostics, errors);
            return;
        }
        let mut strings: Vec<(Var, u8)> = Vec::new();
        let mut setup = Vec::new();
        let mut pieces = Vec::new();
        for segment in &text.segments {
            let piece = match segment {
                Segment::Written(written) => Piece::Text(written.text.clone()),
                Segment::Value { value, .. } => match value {
                    Expr::Int { digits, .. } => Piece::Text(digits.clone()),
                    Expr::Bool { value, .. } => Piece::Text(value.to_string()),
                    Expr::Var { var, .. } => match self.slot(*var) {
                        Slot::Var(n) => Piece::Var(n),
                        Slot::Flag(flag) => {
                            if let Some(&(_, string)) = strings.iter().find(|(v, _)| v == var) {
                                Piece::Str(string)
                            } else {
                                let string = FORMAT_STRINGS
                                    .clone()
                                    .nth(strings.len())
                                    .expect("check_text limits the booleans");
                                strings.push((*var, string));
                                let Some(yes) = self.message(b"true".to_vec(), text.span) else {
                                    return;
                                };
                                let Some(no) = self.message(b"false".to_vec(), text.span) else {
                                    return;
                                };
                                setup.extend([
                                    Instr::SetString(string, no),
                                    Instr::If(
                                        Cond::IsSet(flag),
                                        vec![Instr::SetString(string, yes)],
                                    ),
                                ]);
                                Piece::Str(string)
                            }
                        }
                    },
                    Expr::Not { .. }
                    | Expr::Binary { .. }
                    | Expr::Given { .. }
                    | Expr::IsIn { .. }
                    | Expr::HasLoop { .. }
                    | Expr::Ego { .. }
                    | Expr::Object { .. } => {
                        unreachable!("an interpolation is a binding")
                    }
                },
            };
            pieces.push(piece);
        }
        if let Some(number) = self.message(encode(&pieces), text.span) {
            out.extend(setup);
            out.push(Instr::Print(number));
        }
    }

    /// Checks the messages of statements that generate no code.
    fn check_messages(&mut self, stmts: &[Stmt]) {
        check_messages(stmts, self.diagnostics);
    }

    /// Generates the code to evaluate a boolean expression, and returns the
    /// condition that tests it.
    fn cond(&mut self, expr: &Expr, out: &mut Vec<Instr>) -> Option<Cond> {
        if let Some(cond) = self.test(expr) {
            return Some(cond);
        }
        if let Expr::IsIn {
            object,
            location,
            span,
        } = expr
        {
            let temp = self.temp_var(*span)?;
            out.push(Instr::AssignN(temp, self.item_room(*location)));
            return Some(Cond::ObjInRoom(item(*object), temp));
        }
        let temp = self.temp_flag(expr.span())?;
        self.flag(expr, temp, out)?;
        Some(Cond::IsSet(temp))
    }

    /// A condition that tests `expr` directly, without evaluating anything
    /// first, if it is only comparisons of variables and known values, and
    /// flag tests, joined by `&&`. These cannot fail, so they may all be
    /// evaluated.
    fn test(&self, expr: &Expr) -> Option<Cond> {
        let operand = |expr: &Expr| match expr {
            Expr::Int { digits, .. } => Some(Operand::Const(digits.parse().ok()?)),
            Expr::Var { var, .. } => match self.slot(*var) {
                Slot::Var(var) => Some(Operand::Var(var)),
                Slot::Flag(_) => None,
            },
            _ => None,
        };
        match expr {
            Expr::Var { var, .. } => match self.slot(*var) {
                Slot::Flag(flag) => Some(Cond::IsSet(flag)),
                Slot::Var(_) => None,
            },
            Expr::Not { operand, .. } => match self.test(operand)? {
                Cond::All(_) => None,
                // `!!A` is `A`, so a run of `!` leaves at most one.
                Cond::Not(inner) => Some(*inner),
                cond => Some(Cond::Not(Box::new(cond))),
            },
            Expr::Binary {
                op: BinaryOp::And,
                lhs,
                rhs,
                ..
            } => {
                let mut tests = Vec::new();
                for side in [lhs, rhs] {
                    match self.test(side)? {
                        Cond::All(more) => tests.extend(more),
                        cond => tests.push(cond),
                    }
                }
                Some(Cond::All(tests))
            }
            Expr::Binary { op, lhs, rhs, .. } if is_ordering(*op) => {
                compare(*op, operand(lhs)?, operand(rhs)?)
            }
            Expr::IsIn {
                object,
                location: Location::Ego,
                ..
            } => Some(Cond::Has(item(*object))),
            Expr::Ego { query, .. } => match query {
                EgoQuery::HasControl => {
                    let free = Cond::Not(Box::new(Cond::IsSet(HOLD_FLAG)));
                    Some(if self.storage.uses.walks {
                        let walking = Cond::IsSet(walk::WALK_FLAG);
                        Cond::All(vec![free, Cond::Not(Box::new(walking))])
                    } else {
                        free
                    })
                }
                EgoQuery::WalkBlocked => Some(Cond::IsSet(walk::BLOCKED_FLAG)),
                EgoQuery::IsFacing(way) => Some(Cond::EqualN(FACING_VAR, direction(*way))),
                EgoQuery::X | EgoQuery::Y => None,
            },
            Expr::Object { object, query, .. } => {
                let walker = || self.storage.walkers[*object].expect("a walking object");
                match query {
                    EgoQuery::HasControl => unreachable!("only the player has control"),
                    EgoQuery::WalkBlocked => Some(Cond::IsSet(walker().blocked)),
                    EgoQuery::IsFacing(way) => {
                        let facing = walker().facing.expect("its facing is kept");
                        Some(Cond::EqualN(facing, direction(*way)))
                    }
                    EgoQuery::X | EgoQuery::Y => None,
                }
            }
            _ => None,
        }
    }

    /// Evaluates a boolean expression into `flag`.
    fn flag(&mut self, expr: &Expr, flag: u8, out: &mut Vec<Instr>) -> Option<()> {
        if let Some(cond) = self.test(expr) {
            out.extend([Instr::Reset(flag), Instr::If(cond, vec![Instr::Set(flag)])]);
            return Some(());
        }
        match expr {
            Expr::Given { .. } => unreachable!("{NO_TRAITS}"),
            Expr::Bool { value, .. } => out.push(if *value {
                Instr::Set(flag)
            } else {
                Instr::Reset(flag)
            }),
            Expr::Not { operand, .. } => {
                self.flag(operand, flag, out)?;
                out.push(Instr::Toggle(flag));
            }
            Expr::Binary {
                op: op @ (BinaryOp::And | BinaryOp::Or),
                lhs,
                rhs,
                ..
            } => {
                self.flag(lhs, flag, out)?;
                let mut rest = Vec::new();
                self.flag(rhs, flag, &mut rest)?;
                let decided = if *op == BinaryOp::And {
                    Cond::IsSet(flag)
                } else {
                    Cond::Not(Box::new(Cond::IsSet(flag)))
                };
                out.push(Instr::If(decided, rest));
            }
            Expr::Binary {
                op: op @ (BinaryOp::Eq | BinaryOp::Ne),
                lhs,
                rhs,
                ..
            } if self.is_bool(lhs) => {
                // FLAG = LHS, toggled if RHS: LHS != RHS. Toggled again
                // for ==.
                self.flag(lhs, flag, out)?;
                let pools = self.pools;
                let other = self.temp_flag(rhs.span())?;
                self.flag(rhs, other, out)?;
                self.pools = pools;
                out.push(Instr::If(Cond::IsSet(other), vec![Instr::Toggle(flag)]));
                if *op == BinaryOp::Eq {
                    out.push(Instr::Toggle(flag));
                }
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                let pools = self.pools;
                let left = self.int(lhs, out)?;
                let right = self.int(rhs, out)?;
                let left = match (left, right) {
                    // Both known only when folding has been left to the
                    // interpreter, which never happens; kept for safety.
                    (Operand::Const(n), Operand::Const(_)) => {
                        let temp = self.temp_var(lhs.span())?;
                        out.push(Instr::AssignN(temp, n));
                        Operand::Temp(temp)
                    }
                    _ => left,
                };
                let cond = compare(*op, left, right).expect("a comparison of a variable");
                self.pools = pools;
                out.extend([Instr::Reset(flag), Instr::If(cond, vec![Instr::Set(flag)])]);
            }
            Expr::IsIn {
                object,
                location,
                span,
            } => {
                let pools = self.pools;
                let temp = self.temp_var(*span)?;
                self.pools = pools;
                out.extend([
                    Instr::AssignN(temp, self.item_room(*location)),
                    Instr::Reset(flag),
                    Instr::If(Cond::ObjInRoom(item(*object), temp), vec![Instr::Set(flag)]),
                ]);
            }
            Expr::HasLoop { number, .. } => {
                self.has_loop(known(number), flag, out);
            }
            // Those that are booleans are tested directly.
            Expr::Var { .. } | Expr::Int { .. } | Expr::Ego { .. } | Expr::Object { .. } => {
                unreachable!("not a boolean expression")
            }
        }
        Some(())
    }

    /// Whether a well-typed expression is a boolean.
    fn is_bool(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Given { .. } => unreachable!("{NO_TRAITS}"),
            Expr::Int { .. } => false,
            Expr::Bool { .. } | Expr::Not { .. } | Expr::IsIn { .. } | Expr::HasLoop { .. } => true,
            Expr::Ego { query, .. } | Expr::Object { query, .. } => query.ty() == Type::Bool,
            Expr::Var { var, .. } => matches!(self.slot(*var), Slot::Flag(_)),
            Expr::Binary { op, .. } => !matches!(
                op,
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
            ),
        }
    }

    /// Evaluates an integer expression, returning where its value is.
    fn int(&mut self, expr: &Expr, out: &mut Vec<Instr>) -> Option<Operand> {
        match expr {
            Expr::Given { .. } => unreachable!("{NO_TRAITS}"),
            Expr::Int { digits, .. } => Some(Operand::Const(
                digits.parse().expect("folded integers are in range"),
            )),
            Expr::Var { var, .. } => match self.slot(*var) {
                Slot::Var(var) => Some(Operand::Var(var)),
                Slot::Flag(_) => unreachable!("not an integer"),
            },
            Expr::Binary { op, lhs, rhs, .. } => {
                let acc = match self.int(lhs, out)? {
                    Operand::Temp(temp) => temp,
                    left => {
                        // Copying the left operand first is safe: evaluating
                        // the right one changes no binding.
                        let temp = self.temp_var(lhs.span())?;
                        out.push(match left {
                            Operand::Const(n) => Instr::AssignN(temp, n),
                            Operand::Var(var) | Operand::Temp(var) => Instr::AssignV(temp, var),
                        });
                        temp
                    }
                };
                let pools = self.pools;
                let right = self.int(rhs, out)?;
                self.arithmetic(*op, acc, right, rhs.span(), out)?;
                self.pools = pools;
                Some(Operand::Temp(acc))
            }
            Expr::Ego {
                query: query @ (EgoQuery::X | EgoQuery::Y),
                span,
            } => self.position(*query == EgoQuery::X, *span, out),
            Expr::Object {
                object,
                query: query @ (EgoQuery::X | EgoQuery::Y),
                span,
            } => self.object_position(*object, *query == EgoQuery::X, *span, out),
            Expr::Bool { .. }
            | Expr::Not { .. }
            | Expr::IsIn { .. }
            | Expr::HasLoop { .. }
            | Expr::Ego { .. }
            | Expr::Object { .. } => {
                unreachable!("not an integer")
            }
        }
    }

    /// `VAR OP= OPERAND`, where `span` is the operand's expression.
    fn arithmetic(
        &mut self,
        op: BinaryOp,
        var: u8,
        operand: Operand,
        span: Span,
        out: &mut Vec<Instr>,
    ) -> Option<()> {
        let (by_value, by_var): (Emit, Emit) = match op {
            BinaryOp::Add => (Instr::AddN, Instr::AddV),
            BinaryOp::Sub => (Instr::SubN, Instr::SubV),
            BinaryOp::Mul => (Instr::MulN, Instr::MulV),
            BinaryOp::Div => (Instr::DivN, Instr::DivV),
            BinaryOp::Rem => {
                // VAR - VAR / OPERAND * OPERAND
                let quotient = self.temp_var(span)?;
                out.push(Instr::AssignV(quotient, var));
                self.arithmetic(BinaryOp::Div, quotient, operand, span, out)?;
                self.arithmetic(BinaryOp::Mul, quotient, operand, span, out)?;
                out.push(Instr::SubV(var, quotient));
                return Some(());
            }
            _ => unreachable!("not an arithmetic operator"),
        };
        let instr = match operand {
            Operand::Const(n) => by_value(var, n),
            Operand::Var(other) | Operand::Temp(other) => {
                if op == BinaryOp::Div {
                    let message = self.message(escape(DIVISION_BY_ZERO), span)?;
                    out.push(Instr::If(
                        Cond::EqualN(other, 0),
                        vec![Instr::Print(message), Instr::Quit(1)],
                    ));
                }
                by_var(var, other)
            }
        };
        out.push(instr);
        Some(())
    }

    fn temp_var(&mut self, span: Span) -> Option<u8> {
        let var = self.pools.vars.take();
        if var.is_none() {
            self.diagnostics.push(too_complex(span, "variables"));
        }
        var
    }

    fn temp_flag(&mut self, span: Span) -> Option<u8> {
        let flag = self.pools.flags.take();
        if flag.is_none() {
            self.diagnostics.push(too_complex(span, "flags"));
        }
        flag
    }
}

/// The inventory item of the game's managed object `index`: they follow
/// the placeholder item 0 in declaration order.
pub fn item(index: usize) -> u8 {
    u8::try_from(index + 1).expect("item count checked")
}

/// Draws a managed object at the position in its variables, which must
/// not be drawn, and records where the interpreter drew it.
pub fn draw_placed(placed: &Placed) -> [Instr; 3] {
    [
        Instr::PositionV(placed.number, placed.x, placed.y),
        Instr::Draw(placed.number),
        Instr::GetPosn(placed.number, placed.x, placed.y),
    ]
}

/// Checks that the messages of `stmts` could be displayed, as for statements
/// that generate code, without numbering them.
pub fn check_messages(stmts: &[Stmt], diagnostics: &mut Vec<Diagnostic>) {
    for stmt in stmts {
        match stmt {
            Stmt::Print { text } => diagnostics.extend(check_text(text)),
            Stmt::If {
                branches,
                otherwise,
            } => {
                for branch in branches {
                    check_messages(&branch.body, diagnostics);
                }
                check_messages(otherwise, diagnostics);
            }
            Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
                check_messages(body, diagnostics)
            }
            Stmt::Quit { .. }
            | Stmt::Assign { .. }
            | Stmt::Declare { .. }
            | Stmt::Show { .. }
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

/// Says where the methods that `error` is in are called, given the calls,
/// outermost first.
pub fn called(error: Diagnostic, calls: &[Span]) -> Diagnostic {
    calls
        .iter()
        .rev()
        .fold(error, |error, &call| diagnostic::called(error, call))
}

/// An error for a picture change at `span` in `what`, which a command runs.
pub fn command_picture(what: &str, span: Span) -> Diagnostic {
    Diagnostic::error(format!("{what} cannot change the picture on AGI"))
        .with_span(span)
        .with_note(
            "the interpreter records every picture change in a buffer of 50 entries until the \
             player leaves the room, and stops the game when it is full; a command can be typed \
             any number of times in one visit",
        )
        .with_note("this is a limit of the AGI backend, not of the language")
}

/// A coordinate given to `show`, which folding has made a literal, and
/// lowering has checked.
fn coordinate(expr: &Expr) -> u8 {
    match expr {
        Expr::Int { digits, .. } => digits.parse().expect("coordinates are checked"),
        _ => unreachable!("coordinates are known"),
    }
}

#[cold]
#[inline(never)]
fn too_complex(span: Span, slots: &str) -> Diagnostic {
    Diagnostic::error(format!("not enough AGI {slots} to work out this value"))
        .with_span(span)
        .with_note(format!(
            "the values an expression works out on the way are kept in the AGI {slots} \
             that the global bindings, the bindings of every area, the bindings of this \
             room and the live bindings of its handler leave free"
        ))
}

fn is_ordering(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

/// The condition `LEFT OP RIGHT`, if one operand is a variable.
fn compare(op: BinaryOp, left: Operand, right: Operand) -> Option<Cond> {
    let var = |operand| match operand {
        Operand::Var(var) | Operand::Temp(var) => Some(var),
        Operand::Const(_) => None,
    };
    // Put the variable on the left: `N < V` is `V > N`.
    let (op, left, right) = match var(left) {
        Some(_) => (op, left, right),
        None => (flip(op), right, left),
    };
    let left = var(left)?;
    let (equal, less, greater) = match right {
        Operand::Const(n) => (
            Cond::EqualN(left, n),
            Cond::LessN(left, n),
            Cond::GreaterN(left, n),
        ),
        Operand::Var(v) | Operand::Temp(v) => (
            Cond::EqualV(left, v),
            Cond::LessV(left, v),
            Cond::GreaterV(left, v),
        ),
    };
    let not = |cond| Cond::Not(Box::new(cond));
    Some(match op {
        BinaryOp::Eq => equal,
        BinaryOp::Ne => not(equal),
        BinaryOp::Lt => less,
        BinaryOp::Ge => not(less),
        BinaryOp::Gt => greater,
        BinaryOp::Le => not(greater),
        _ => unreachable!("not a comparison"),
    })
}

/// The operator that gives the same result with its operands swapped.
fn flip(op: BinaryOp) -> BinaryOp {
    match op {
        BinaryOp::Lt => BinaryOp::Gt,
        BinaryOp::Gt => BinaryOp::Lt,
        BinaryOp::Le => BinaryOp::Ge,
        BinaryOp::Ge => BinaryOp::Le,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_source;
    use crate::source::SourceFile;

    const AGI: crate::fold::Limits = crate::fold::Limits {
        max: 255,
        target: "AGI",
        ego_loops: None,
        unattached_ego_loops: None,
    };

    /// Lowers the code of a game with `items` at the top level and `room`
    /// in its only room: the main logic's initialization, and the room's
    /// initialization and `on enter` statements.
    fn lower(items: &str, room: &str) -> Result<(Vec<Instr>, Vec<Instr>), Vec<Diagnostic>> {
        let text = format!("{items}\nobject ego {{ location = r; }}\nroom r {{ {room} }}");
        let file = SourceFile::new("t.qv", &text);
        let program = parse_source(file).unwrap();
        let mut read = |_, _: &str| Err(std::io::Error::other("no files"));
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        let game = game.unwrap_or_else(|| panic!("{diagnostics:?}"));
        let folded = crate::fold::fold(&game, AGI)?;
        let storage = allocate(&game, &folded)?;
        let mut diagnostics = Vec::new();
        let mut messages = Messages::default();
        let mut main = Vec::new();
        Code::new(&storage, None, &mut messages, &mut diagnostics)
            .initialize(&folded.globals, &mut main);
        let mut room = Vec::new();
        let mut code = Code::new(&storage, Some(0), &mut messages, &mut diagnostics);
        code.initialize(&folded.rooms[0].bindings, &mut room);
        code.stmts(&folded.rooms[0].on_enter, &mut room);
        if diagnostics.is_empty() {
            Ok((main, room))
        } else {
            Err(diagnostics)
        }
    }

    /// The room's code for `body`, in a handler, with global integers `$x`
    /// (v32), `$y` (v33) and `$z` (v34), and booleans `$b` (f32) and `$c`
    /// (f33).
    fn handler(body: &str) -> Vec<Instr> {
        lower(
            "var $x = 0; var $y = 0; var $z = 0; var $b = false; var $c = false;",
            &format!("on enter {{ {body} }}"),
        )
        .unwrap()
        .1
    }

    fn not(cond: Cond) -> Cond {
        Cond::Not(Box::new(cond))
    }

    #[test]
    fn allocation() {
        let (main, room) = lower(
            "let $k = 5; var $a = 1; var $f = true; let $m = $k * 2; var $g = $a > $m;",
            "var $r = $a; let $n = 3; var $s = false; on enter { $r = $n; }",
        )
        .unwrap();
        // `let` bindings with known values have no storage.
        assert_eq!(
            main,
            [
                Instr::AssignN(32, 1),
                Instr::Set(32),
                // $a > 10, tested directly.
                Instr::Reset(34),
                Instr::If(Cond::GreaterN(32, 10), vec![Instr::Set(34)]),
                Instr::Reset(33),
                Instr::If(Cond::IsSet(34), vec![Instr::Set(33)]),
            ]
        );
        // Room bindings follow the globals.
        assert_eq!(
            room,
            [
                Instr::AssignV(33, 32),
                Instr::Reset(34),
                Instr::AssignN(33, 3),
            ]
        );
    }

    #[test]
    fn rooms_share_storage() {
        let text = "var $g = 1;\nobject ego { location = r; }\n\
                    room r { var $a = 2; }\nroom s { var $b = true; var $c = 3; }";
        let file = SourceFile::new("t.qv", text);
        let program = parse_source(file).unwrap();
        let mut read = |_, _: &str| Err(std::io::Error::other("no files"));
        let game = crate::check::check(&program, &mut read).0.unwrap();
        let storage = allocate(&game, &crate::fold::fold(&game, AGI).unwrap()).unwrap();
        assert_eq!(storage.globals, [Some(Slot::Var(32))]);
        assert_eq!(storage.rooms[0].0, [Some(Slot::Var(33))]);
        assert_eq!(
            storage.rooms[1].0,
            [Some(Slot::Flag(32)), Some(Slot::Var(33))]
        );
    }

    /// The game `text` declares, in which every file is a one-pixel view.
    fn game(text: &str) -> Game {
        let file = SourceFile::new("t.qv", text);
        let program = parse_source(file).unwrap();
        let mut read = |_, _: &str| Ok(vec![1, 1, 1, 0, 0, 7, 0, 1, 3, 0, 1, 1, 0, 0x41, 0]);
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        game.unwrap_or_else(|| panic!("{diagnostics:?}"))
    }

    fn allocated(text: &str) -> Result<Storage, Vec<Diagnostic>> {
        let file = SourceFile::new("t.qv", text);
        let program = parse_source(file).unwrap();
        let mut read = |_, _: &str| Err(std::io::Error::other("no files"));
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        let game = game.unwrap_or_else(|| panic!("{diagnostics:?}"));
        allocate(&game, &crate::fold::fold(&game, AGI)?)
    }

    #[test]
    fn areas_have_their_own_storage() {
        // Every area's bindings have slots of their own after the globals,
        // even sibling areas', and the rooms' bindings follow them all.
        let storage = allocated(
            "var $g = 1;\nobject ego { location = r; }\n\
             area a { var $x = 2; let $k = 3; var $b = true; \
                      area n { var $y = $k; room r { var $r = 4; } } }\n\
             area s { var $z = false; room q { var $q = true; } }",
        )
        .unwrap();
        assert_eq!(storage.globals, [Some(Slot::Var(32))]);
        assert_eq!(
            storage.areas,
            [
                vec![Some(Slot::Var(33)), None, Some(Slot::Flag(32))],
                vec![Some(Slot::Var(34))],
                vec![Some(Slot::Flag(33))],
            ]
        );
        assert_eq!(storage.rooms[0].0, [Some(Slot::Var(35))]);
        assert_eq!(storage.rooms[1].0, [Some(Slot::Flag(34))]);

        // Running out in an area is reported at the binding that does not
        // fit, with the others' errors.
        let vars: String = (0..219).map(|i| format!("var $v{i} = 0;")).collect();
        let errors = allocated(&format!(
            "object ego {{ location = r; }}\narea a {{ {vars} room r {{}} }}"
        ))
        .unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "not enough AGI variables for this integer"
        );
        let errors = allocated(&format!(
            "var $g = 0;\nobject ego {{ location = r; }}\n\
             area a {{ {vars} room r {{}} }} room s {{ var $s = 0; }}"
        ))
        .unwrap_err();
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    #[test]
    fn areas_without_rooms_have_no_storage() {
        // An area with no rooms is never entered, so its bindings need no
        // slots, however many there are, and the rooms' bindings start
        // right after the globals.
        let vars: String = (0..219).map(|i| format!("var $v{i} = 0;")).collect();
        let storage = allocated(&format!(
            "var $g = 0;\nobject ego {{ location = r; }}\n\
             area empty {{ {vars} area nested {{ var $n = true; }} }}\n\
             room r {{ var $r = 1; }}"
        ))
        .unwrap();
        assert_eq!(storage.areas[0], vec![None; 219]);
        assert_eq!(storage.areas[1], [None]);
        assert_eq!(storage.rooms[0].0, [Some(Slot::Var(33))]);
        // Its bindings are still checked and folded.
        let file = SourceFile::new(
            "t.qv",
            "object ego { location = r; } area empty { let $x = 200 + 100; } room r {}",
        );
        let program = parse_source(file).unwrap();
        let mut read = |_, _: &str| Err(std::io::Error::other("no files"));
        let game = crate::check::check(&program, &mut read).0.unwrap();
        assert_eq!(crate::fold::fold(&game, AGI).unwrap_err().len(), 1);
    }

    #[test]
    fn run_time_let_bindings() {
        // A `let` with a run-time value has storage, and keeps the value it
        // was initialized with when the bindings it used change. A `let`
        // with a known value has none.
        let items = "var $a = 10; let $b = $a + 1; let $k = 2; let $m = $k + 1;";
        let room = "var $c = 3; let $d = $c * $b + $m; \
                    on enter { $a = 20; $c = 0; if $b == 11 && $d == 36 { quit(); } }";
        let text = format!("{items}\nobject ego {{ location = r; }}\nroom r {{ {room} }}");
        let file = SourceFile::new("t.qv", &text);
        let program = parse_source(file).unwrap();
        let mut read = |_, _: &str| Err(std::io::Error::other("no files"));
        let game = crate::check::check(&program, &mut read).0.unwrap();
        let storage = allocate(&game, &crate::fold::fold(&game, AGI).unwrap()).unwrap();
        assert_eq!(
            storage.globals,
            [Some(Slot::Var(32)), Some(Slot::Var(33)), None, None]
        );
        assert_eq!(
            storage.rooms[0].0,
            [Some(Slot::Var(34)), Some(Slot::Var(35))]
        );
        let (main, code) = lower(items, room).unwrap();
        let mut vars = [0; 256];
        let mut flags = [false; 256];
        let (printed, quit) = run(&[main, code].concat(), &mut vars, &mut flags);
        assert!(printed.is_empty());
        assert!(quit);
        assert_eq!(vars[32..36], [20, 11, 0, 36]);
    }

    #[test]
    fn local_bindings() {
        // Globals are v32 to v34 and f32 to f33, so locals start at v35 and
        // f34. A block's locals are freed at its end, so its sibling reuses
        // their slots, and temporaries come after the live locals.
        assert_eq!(
            handler(
                "var $a = $x + 1; { var $p = 5; $x = $p; } \
                 { var $q = $a * 2; let $r = $b; $y = $q; $c = $r; } $z = $a;"
            ),
            [
                Instr::AssignV(36, 32),
                Instr::AddN(36, 1),
                Instr::AssignV(35, 36),
                Instr::AssignN(36, 5),
                Instr::AssignV(32, 36),
                Instr::AssignV(37, 35),
                Instr::MulN(37, 2),
                Instr::AssignV(36, 37),
                // A flag is assigned through a temporary.
                Instr::Reset(35),
                Instr::If(Cond::IsSet(32), vec![Instr::Set(35)]),
                Instr::Reset(34),
                Instr::If(Cond::IsSet(35), vec![Instr::Set(34)]),
                Instr::AssignV(33, 36),
                Instr::Reset(35),
                Instr::If(Cond::IsSet(34), vec![Instr::Set(35)]),
                Instr::Reset(33),
                Instr::If(Cond::IsSet(35), vec![Instr::Set(33)]),
                Instr::AssignV(34, 35),
            ]
        );
        // A declaration after a block reuses the slot of the block's local,
        // while the enclosing block's local stays live.
        assert_eq!(
            handler("var $a = 10; { var $b = 20; $a += $b; } var $c = 40; $a += $c; $x = $a;"),
            [
                Instr::AssignN(35, 10),
                Instr::AssignN(36, 20),
                Instr::AddV(35, 36),
                Instr::AssignN(36, 40),
                Instr::AddV(35, 36),
                Instr::AssignV(32, 35),
            ]
        );
        assert_eq!(
            evaluate(
                "var $a = 10; { var $b = 20; $a += $b; } var $c = 40; $a += $c; $x = $a;",
                [0; 3],
                [false; 2]
            )
            .0,
            70
        );
        // A known `let` has no slot.
        assert_eq!(
            handler("let $k = 3; var $a = $k; $x = $a;"),
            [Instr::AssignN(35, 3), Instr::AssignV(32, 35)]
        );
        // A branch's locals come after the flag an `if` chain keeps, and
        // reuse the slots of its condition's temporaries, which are free
        // once it has been tested.
        assert_eq!(
            handler(
                "if $x + 1 == 2 { var $a = true; $c = $a; } \
                 else if $b { var $n = 7; $x = $n; }"
            ),
            [
                Instr::Reset(34),
                Instr::AssignV(35, 32),
                Instr::AddN(35, 1),
                Instr::Reset(35),
                Instr::If(Cond::EqualN(35, 2), vec![Instr::Set(35)]),
                Instr::If(
                    Cond::IsSet(35),
                    vec![
                        Instr::Set(34),
                        Instr::Set(35),
                        Instr::Reset(36),
                        Instr::If(Cond::IsSet(35), vec![Instr::Set(36)]),
                        Instr::Reset(33),
                        Instr::If(Cond::IsSet(36), vec![Instr::Set(33)]),
                    ]
                ),
                Instr::If(
                    not(Cond::IsSet(34)),
                    vec![Instr::If(
                        Cond::IsSet(32),
                        vec![
                            Instr::Set(34),
                            Instr::AssignN(35, 7),
                            Instr::AssignV(32, 35)
                        ]
                    )]
                ),
            ]
        );
    }

    #[test]
    fn local_binding_semantics() {
        let x = |body: &str, values: [u8; 3]| evaluate(body, values, [false; 2]).0;
        // Initialized from the outer binding it shadows, which is unchanged
        // after the block.
        assert_eq!(
            x(
                "{ var $x = $x + 5; $x *= 2; $y = $x; } $x = $x + $y;",
                [1, 0, 0]
            ),
            13
        );
        // A `let` keeps the value it was initialized with.
        assert_eq!(x("let $s = $y; $y = 9; $x = $s * 10 + $y;", [0, 4, 0]), 49);
        // Evaluating an expression does not overwrite a live local.
        assert_eq!(
            x(
                "var $a = $y * 2; var $b = ($y + $a) * ($z - $a); $x = $b / $a + $a;",
                [0, 3, 10]
            ),
            ((3 + 6) * (10 - 6)) / 6 + 6
        );
        // Each declaration that runs initializes its binding: a sibling
        // block's local starts from its own initializer, not from what an
        // earlier block left in the same slot.
        assert_eq!(
            x(
                "{ var $a = 7; $a += 1; } { var $b = 0; $x = $b; }",
                [5, 0, 0]
            ),
            0
        );
        assert_eq!(
            x(
                "if $y == 1 { var $a = 2; $x = $a; } else { var $c = $z; $x = $c + 1; }",
                [0, 0, 4]
            ),
            5
        );
        // Booleans.
        let (_, b, _) = evaluate(
            "var $f = !$b && $c; { var $f = !$f; $c = $f; } $b = $f || $c;",
            [0; 3],
            [false, true],
        );
        assert!(b);
    }

    #[test]
    fn local_bindings_at_the_limits() {
        // 213 variables are left after the globals, enough for 213 locals at
        // once, however many blocks there are.
        let locals = |count: usize, ty: &str| -> String {
            (0..count).map(|i| format!("var $l{i} = {ty};")).collect()
        };
        let siblings = format!("{{ {} }}", locals(213, "$x")).repeat(3);
        assert!(lower("var $x = 1;", &format!("on enter {{ {siblings} }}")).is_ok());
        let errors = lower(
            "var $x = 1;",
            &format!("on enter {{ {} }}", locals(218, "$x")),
        )
        .unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "not enough AGI variables for this integer"
        );
        let errors = lower(
            "",
            &format!("on enter {{ {{ var $n = 1; }} {} }}", locals(222, "true")),
        )
        .unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "not enough AGI flags for this boolean");
        // The rest of the handler is still checked, without errors caused
        // by the missing binding.
        let errors = lower(
            "",
            &format!(
                "on enter {{ {} $l221 = !$l221; print(\"100%\"); }}",
                locals(222, "true")
            ),
        )
        .unwrap_err();
        assert_eq!(
            errors
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>(),
            [
                "not enough AGI flags for this boolean",
                "`%` cannot be used in an AGI 2 message"
            ]
        );
        // A local that did not fit is out of scope after its block, so a
        // sibling block that runs out of another kind of slot is reported.
        let errors = lower(
            "",
            &format!(
                "on enter {{ {{ {} $l0 = 1; }} {{ {} }} }}",
                locals(219, "1"),
                locals(222, "true")
            ),
        )
        .unwrap_err();
        assert_eq!(
            errors
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>(),
            [
                "not enough AGI variables for this integer",
                "not enough AGI flags for this boolean"
            ]
        );
        // A branch that cannot run needs no storage, but its values are
        // still checked.
        let dead = format!(
            "on enter {{ if false {{ {} $x = $l0; }} }}",
            locals(219, "$x")
        );
        assert!(lower("var $x = 1;", &dead).is_ok());
        let dead = format!(
            "on enter {{ if false {{ {} let $n = 250 + 10; }} }}",
            locals(219, "$x")
        );
        let errors = lower("var $x = 1;", &dead).unwrap_err();
        assert_eq!(
            errors
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>(),
            ["integer out of range for AGI"]
        );
        // A temporary that does not fit beside the live locals.
        let errors = lower(
            "var $x = 1;",
            &format!(
                "on enter {{ {} $x = ($x + 1) * ($x + 2); }}",
                locals(216, "$x")
            ),
        )
        .unwrap_err();
        assert_eq!(
            errors[0].message,
            "not enough AGI variables to work out this value"
        );
    }

    #[test]
    fn pools_avoid_reserved_slots() {
        let pools = |text: &str| {
            let pools = Pools::new(&game(text));
            let vars: Vec<u8> = pools.vars.slots().collect();
            let flags: Vec<u8> = pools.flags.slots().collect();
            assert_eq!(
                (vars.len(), flags.len()),
                (pools.vars.size(), pools.flags.size())
            );
            (vars, flags)
        };
        let ego = "object ego { location = r; view = v; x = 1; y = 50; } view v { file = \"v\"; }";
        let (vars, flags) = pools(&format!("{ego} room r {{}}"));
        assert!(vars.iter().all(|&v| v > 26 && !(200..=205).contains(&v)));
        assert_eq!(vars.len(), 218);
        assert!(flags.iter().all(|&f| f > 16 && !(200..=202).contains(&f)));
        assert_eq!(flags.len(), 221);
        // Each of these reserves more, alone or together.
        let changing = "ego.set_view(v);";
        let placing = "ego.move_to(r, 1, 50);";
        let moving = "object o { name = \"o\"; words = \"o\"; on take { ego.move_to(r); } }";
        let (vars, flags) = pools(&format!("{ego} room r {{ on key(F2) {{ {changing} }} }}"));
        assert_eq!((vars.len(), flags.len()), (217, 221));
        assert!(!vars.contains(&EGO_VIEW_VAR));
        let (vars, flags) = pools(&format!("{ego} room r {{ on key(F2) {{ {placing} }} }}"));
        assert_eq!((vars.len(), flags.len()), (216, 220));
        assert!(!vars.contains(&ARRIVAL_X_VAR) && !vars.contains(&ARRIVAL_Y_VAR));
        assert!(!flags.contains(&ARRIVAL_FLAG));
        let (vars, flags) = pools(&format!("{ego} {moving} room r {{}}"));
        assert_eq!((vars.len(), flags.len()), (217, 221));
        assert!(!vars.contains(&DESTINATION_VAR));
        let (vars, flags) = pools(&format!(
            "{ego} {moving} room r {{ on key(F2) {{ {changing} {placing} }} }}"
        ));
        assert_eq!((vars.len(), flags.len()), (214, 220));
        assert!(vars.iter().all(|&v| v > 26 && !(200..=209).contains(&v)));
    }

    #[test]
    fn out_of_storage() {
        let vars: String = (0..219)
            .map(|i| format!("var $v{i} = {};", i % 256))
            .collect();
        let errors = lower(&vars, "").unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "not enough AGI variables for this integer"
        );
        assert_eq!(
            errors[0].notes[0].message,
            "Questive can use 218 of AGI's 256 variables, for the global bindings, the \
             bindings of objects and of every area, the bindings of one room, the live \
             bindings of a handler and the values an expression works out on the way"
        );
        let flags: String = (0..222).map(|i| format!("var $f{i} = true;")).collect();
        let errors = lower(&flags, "").unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "not enough AGI flags for this boolean");
        // The room's bindings count too.
        let globals: String = (0..218).map(|i| format!("var $v{i} = 1;")).collect();
        let errors = lower(&globals, "var $r = 1;").unwrap_err();
        assert_eq!(
            errors[0].message,
            "not enough AGI variables for this integer"
        );
        // An object's bindings do if they are used, and can be the first
        // that does not fit.
        let lamp = "object lamp { var $n = 1; let $m = 2; }";
        lower(&format!("{globals} {lamp}"), "on enter { $v0 = lamp.$m; }").unwrap();
        let errors = lower(&format!("{globals} {lamp}"), "on enter { lamp.$n = 1; }").unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "not enough AGI variables for this integer"
        );
        // So do temporaries.
        let errors = lower(&globals, "on enter { $v0 = $v1 + 1; }").unwrap_err();
        assert_eq!(
            errors[0].message,
            "not enough AGI variables to work out this value"
        );
    }

    #[test]
    fn assignments() {
        let cases: [(&str, Vec<Instr>); 9] = [
            ("$x = 5;", vec![Instr::AssignN(32, 5)]),
            ("$x = $y;", vec![Instr::AssignV(32, 33)]),
            ("$x = $x;", vec![]),
            (
                "$x = $y + 1;",
                vec![
                    Instr::AssignV(35, 33),
                    Instr::AddN(35, 1),
                    Instr::AssignV(32, 35),
                ],
            ),
            ("$x += $y;", vec![Instr::AddV(32, 33)]),
            ("$x -= 2;", vec![Instr::SubN(32, 2)]),
            ("$x *= $y;", vec![Instr::MulV(32, 33)]),
            ("$x /= 4;", vec![Instr::DivN(32, 4)]),
            (
                "$x %= 3;",
                vec![
                    Instr::AssignV(35, 32),
                    Instr::DivN(35, 3),
                    Instr::MulN(35, 3),
                    Instr::SubV(32, 35),
                ],
            ),
        ];
        for (body, expected) in cases {
            assert_eq!(handler(body), expected, "{body}");
        }
        let guard = |var| Instr::If(Cond::EqualN(var, 0), vec![Instr::Print(1), Instr::Quit(1)]);
        assert_eq!(handler("$x /= $y;"), [guard(33), Instr::DivV(32, 33)]);
        assert_eq!(
            handler("$x = 10 % ($y - $z);"),
            [
                Instr::AssignN(35, 10),
                Instr::AssignV(36, 33),
                Instr::SubV(36, 34),
                Instr::AssignV(37, 35),
                guard(36),
                Instr::DivV(37, 36),
                Instr::MulV(37, 36),
                Instr::SubV(35, 37),
                Instr::AssignV(32, 35),
            ]
        );
        assert_eq!(
            handler("$b = !$b;"),
            [
                Instr::Reset(34),
                Instr::If(not(Cond::IsSet(32)), vec![Instr::Set(34)]),
                Instr::Reset(32),
                Instr::If(Cond::IsSet(34), vec![Instr::Set(32)]),
            ]
        );
    }

    #[test]
    fn conditions() {
        let body = |cond| vec![Instr::If(cond, vec![Instr::Quit(1)])];
        assert_eq!(
            handler("if $x < 3 && $b && $y != $z { quit(); }"),
            body(Cond::All(vec![
                Cond::LessN(32, 3),
                Cond::IsSet(32),
                not(Cond::EqualV(33, 34)),
            ]))
        );
        assert_eq!(
            handler("if 5 < $x { quit(); }"),
            body(Cond::GreaterN(32, 5))
        );
        assert_eq!(
            handler("if 5 <= $x { quit(); }"),
            body(not(Cond::LessN(32, 5)))
        );
        assert_eq!(
            handler("if $x >= $y { quit(); }"),
            body(not(Cond::LessV(32, 33)))
        );
        assert_eq!(
            handler("if $b || $x == 1 { quit(); }"),
            [
                Instr::Reset(34),
                Instr::If(Cond::IsSet(32), vec![Instr::Set(34)]),
                Instr::If(
                    not(Cond::IsSet(34)),
                    vec![
                        Instr::Reset(34),
                        Instr::If(Cond::EqualN(32, 1), vec![Instr::Set(34)]),
                    ]
                ),
                Instr::If(Cond::IsSet(34), vec![Instr::Quit(1)]),
            ]
        );
        // Known conditions choose the branch.
        assert_eq!(
            handler("if false { print(\"a\"); } else if true { quit(); } else { print(\"b\"); }"),
            [Instr::Quit(1)]
        );
        assert_eq!(handler("if false { quit(); }"), []);
    }

    #[test]
    fn if_chains() {
        assert_eq!(
            handler("if $x == 1 { quit(); } else if $b { $x = 2; } else { $x = 3; }"),
            [
                Instr::Reset(34),
                Instr::If(Cond::EqualN(32, 1), vec![Instr::Set(34), Instr::Quit(1)]),
                Instr::If(
                    not(Cond::IsSet(34)),
                    vec![Instr::If(
                        Cond::IsSet(32),
                        vec![Instr::Set(34), Instr::AssignN(32, 2)]
                    )]
                ),
                Instr::If(not(Cond::IsSet(34)), vec![Instr::AssignN(32, 3)]),
            ]
        );
    }

    #[test]
    fn negation_runs() {
        let body = |cond| vec![Instr::If(cond, vec![Instr::Quit(1)])];
        let cases = [
            ("!$b", body(not(Cond::IsSet(32)))),
            ("!!$b", body(Cond::IsSet(32))),
            ("!!!$b", body(not(Cond::IsSet(32)))),
            ("!!!!$b", body(Cond::IsSet(32))),
            ("!($x >= 3)", body(Cond::LessN(32, 3))),
            ("!!($x >= 3)", body(not(Cond::LessN(32, 3)))),
            (
                "!!$b && !!!($y != $z)",
                body(Cond::All(vec![Cond::IsSet(32), Cond::EqualV(33, 34)])),
            ),
        ];
        for (cond, expected) in cases {
            let code = handler(&format!("if {cond} {{ quit(); }}"));
            assert_eq!(code, expected, "{cond}");
            // At most one `!` marker (0xFD) in a row.
            let bytes = crate::agi::logic::encode(&code).unwrap();
            assert!(!bytes.windows(2).any(|w| w == [0xFD, 0xFD]), "{cond}");
        }
        assert_eq!(
            crate::agi::logic::encode(&handler("if !!!$b { quit(); }")).unwrap(),
            [0xFF, 0xFD, 0x07, 32, 0xFF, 2, 0, 0x86, 1]
        );
        // Each run gives the right value.
        for b in [false, true] {
            for (cond, value) in [("!!$b", b), ("!!!$b", !b), ("!!!!!$b", !b)] {
                let (x, _, _) = evaluate(&format!("if {cond} {{ $x = 1; }}"), [0; 3], [b, false]);
                assert_eq!(x == 1, value, "{cond} with {b}");
            }
        }
    }

    #[test]
    fn standalone_blocks() {
        assert_eq!(
            handler("{ $x = 1; { } { print(\"a\"); } } quit();"),
            [Instr::AssignN(32, 1), Instr::Print(1), Instr::Quit(1)]
        );
        // A message in a block that cannot run is still checked.
        assert_eq!(
            lower("", "on enter { if false { { print(\"100%\"); } } }")
                .unwrap_err()
                .into_iter()
                .map(|d| d.message)
                .collect::<Vec<_>>(),
            ["`%` cannot be used in an AGI 2 message"]
        );
    }

    #[test]
    fn unreachable_messages_are_checked() {
        let errors = |body: &str| -> Vec<String> {
            lower(
                "var $x = 0; var $b = false;",
                &format!("on enter {{ {body} }}"),
            )
            .unwrap_err()
            .into_iter()
            .map(|d| d.message)
            .collect()
        };
        let percent = "`%` cannot be used in an AGI 2 message";
        let accent = "character U+00E9 cannot be used in a message";
        assert_eq!(errors("if false { print(\"100%\"); }"), [percent]);
        assert_eq!(
            errors("if true {} else { print(\"caf\u{e9}\"); }"),
            [accent]
        );
        assert_eq!(
            errors(
                "if $x == 1 {} else if true { quit(); } else if $b { print(\"50%\"); } \
                 else { print(\"\u{e9}\"); }"
            ),
            [percent, accent]
        );
        assert_eq!(
            errors("if false { if $b { print(\"%\"); } else { print(\"\u{e9}\"); } }"),
            [percent, accent]
        );
        // A live message is reported once.
        assert_eq!(errors("if $b { print(\"%\"); }"), [percent]);
        assert_eq!(
            errors("if $b { print(\"%\"); } else { print(\"%\"); }"),
            [percent, percent]
        );
        // Unreachable messages take no message numbers.
        assert_eq!(
            handler("if false { print(\"a\"); } print(\"b\");"),
            [Instr::Print(1)]
        );
    }

    #[test]
    fn single_branch_conditions_release_their_temporaries() {
        // Every flag but two is a binding. Each `||` condition needs one
        // temporary flag, which is free again once it has been tested, so
        // ten nested conditions fit in the two left.
        let mut items: String = (0..219).map(|i| format!("var $f{i} = false;")).collect();
        items += "var $x = 0;";
        let body = format!(
            "on enter {{ {}$x = 1;{} }}",
            "if $f0 || $f1 {".repeat(10),
            "}".repeat(10)
        );
        let (_, room) = lower(&items, &body).unwrap();
        let mut code = &room;
        for _ in 0..10 {
            let [.., Instr::If(Cond::IsSet(temp), body)] = &code[..] else {
                panic!("expected a condition: {code:?}");
            };
            assert_eq!(*temp, 254);
            code = body;
        }
    }

    /// Runs code in a model of the interpreter, from the given variables
    /// and flags, until it ends or quits. Returns the messages printed and
    /// whether it quit.
    fn run(code: &[Instr], vars: &mut [u8; 256], flags: &mut [bool; 256]) -> (Vec<u8>, bool) {
        fn test(cond: &Cond, vars: &[u8; 256], flags: &[bool; 256]) -> bool {
            let v = |n: &u8| vars[usize::from(*n)];
            match cond {
                Cond::EqualN(a, n) => v(a) == *n,
                Cond::EqualV(a, b) => v(a) == v(b),
                Cond::LessN(a, n) => v(a) < *n,
                Cond::LessV(a, b) => v(a) < v(b),
                Cond::GreaterN(a, n) => v(a) > *n,
                Cond::GreaterV(a, b) => v(a) > v(b),
                Cond::IsSet(f) => flags[usize::from(*f)],
                Cond::Not(cond) => !test(cond, vars, flags),
                Cond::All(conds) => conds.iter().all(|c| test(c, vars, flags)),
                Cond::Controller(_) | Cond::Has(_) | Cond::ObjInRoom(..) | Cond::Said(_) => {
                    unreachable!()
                }
            }
        }
        fn go(
            code: &[Instr],
            vars: &mut [u8; 256],
            flags: &mut [bool; 256],
            printed: &mut Vec<u8>,
        ) -> bool {
            for instr in code {
                let v = |n: &u8| usize::from(*n);
                match instr {
                    Instr::AssignN(a, n) => vars[v(a)] = *n,
                    Instr::AssignV(a, b) => vars[v(a)] = vars[v(b)],
                    Instr::AddN(a, n) => vars[v(a)] = vars[v(a)].wrapping_add(*n),
                    Instr::AddV(a, b) => vars[v(a)] = vars[v(a)].wrapping_add(vars[v(b)]),
                    Instr::SubN(a, n) => vars[v(a)] = vars[v(a)].wrapping_sub(*n),
                    Instr::SubV(a, b) => vars[v(a)] = vars[v(a)].wrapping_sub(vars[v(b)]),
                    Instr::MulN(a, n) => vars[v(a)] = vars[v(a)].wrapping_mul(*n),
                    Instr::MulV(a, b) => vars[v(a)] = vars[v(a)].wrapping_mul(vars[v(b)]),
                    Instr::DivN(a, n) => vars[v(a)] /= *n,
                    Instr::DivV(a, b) => vars[v(a)] /= vars[v(b)],
                    Instr::Set(f) => flags[v(f)] = true,
                    Instr::Reset(f) => flags[v(f)] = false,
                    Instr::Toggle(f) => flags[v(f)] = !flags[v(f)],
                    Instr::Print(m) => printed.push(*m),
                    Instr::Quit(_) => return true,
                    Instr::If(cond, body) => {
                        if test(cond, vars, flags) && go(body, vars, flags, printed) {
                            return true;
                        }
                    }
                    other => unreachable!("{other:?}"),
                }
            }
            false
        }
        let mut printed = Vec::new();
        let quit = go(code, vars, flags, &mut printed);
        (printed, quit)
    }

    /// The values of `$x`, `$b` and whether the code quit after
    /// running `body` with `$x`, `$y` and `$z` set to `values`, and `$b`
    /// and `$c` to `bools`.
    fn evaluate(body: &str, values: [u8; 3], bools: [bool; 2]) -> (u8, bool, bool) {
        let code = handler(body);
        let mut vars = [0; 256];
        let mut flags = [false; 256];
        vars[32..35].copy_from_slice(&values);
        flags[32..34].copy_from_slice(&bools);
        // Leftovers in temporaries must not matter.
        vars[35..].fill(0xA5);
        flags[34..].fill(true);
        let (printed, quit) = run(&code, &mut vars, &mut flags);
        assert_eq!(printed.is_empty(), !quit, "{body}");
        (vars[32], flags[32], quit)
    }

    #[test]
    fn integer_semantics() {
        let samples = [0u8, 1, 2, 3, 7, 100, 128, 200, 254, 255];
        for &y in &samples {
            for &z in &samples {
                let at = |body| evaluate(body, [0, y, z], [false; 2]);
                assert_eq!(at("$x = $y + $z;").0, y.wrapping_add(z));
                assert_eq!(at("$x = $y - $z;").0, y.wrapping_sub(z));
                assert_eq!(at("$x = $y * $z + 1;").0, y.wrapping_mul(z).wrapping_add(1));
                assert_eq!(
                    at("$x = ($y + 3) * ($z - 1);").0,
                    y.wrapping_add(3).wrapping_mul(z.wrapping_sub(1))
                );
                let quotient = at("$x = $y / $z;");
                let remainder = at("$x = $y % $z;");
                match (y.checked_div(z), y.checked_rem(z)) {
                    (Some(q), Some(r)) => {
                        assert_eq!(quotient, (q, false, false));
                        assert_eq!(remainder, (r, false, false));
                    }
                    _ => assert!(quotient.2 && remainder.2),
                }
                // `$z + 1` wraps to 0 when `$z` is 255.
                let wrapped = at("$x = 200 - $y % ($z + 1);");
                match z.wrapping_add(1) {
                    0 => assert!(wrapped.2),
                    d => assert_eq!(wrapped, (200u8.wrapping_sub(y % d), false, false)),
                }
            }
        }
    }

    #[test]
    fn boolean_semantics() {
        let samples = [0u8, 1, 5, 255];
        for &y in &samples {
            for &z in &samples {
                for b in [false, true] {
                    for c in [false, true] {
                        let at = |body| evaluate(body, [0, y, z], [b, c]);
                        assert_eq!(at("$b = $y < $z || $c;").1, y < z || c);
                        assert_eq!(at("$b = !($y >= $z) && !$b;").1, y < z && !b);
                        assert_eq!(at("$b = $b == $c;").1, b == c);
                        assert_eq!(
                            at("$b = ($y + 1 > $z) != $c;").1,
                            (y.wrapping_add(1) > z) != c
                        );
                        assert_eq!(
                            at("$b = !(!$b || $y * 2 <= $z);").1,
                            !(!b || y.wrapping_mul(2) <= z)
                        );
                        // Short-circuits keep the division from running.
                        let safe = at("$b = $z != 0 && $y / $z > 1;");
                        assert_eq!(safe, (0, z != 0 && y / z.max(1) > 1, false));
                        let safe = at("$b = $z == 0 || $y % $z == 0;");
                        assert_eq!(safe.1, z == 0 || y % z.max(1) == 0);
                        assert!(!safe.2);
                        let chain = at(
                            "if $y < $z { $x = 1; } else if $b { $x = 2; } else if $y / $z == 0 { $x = 3; } else { $x = 4; }",
                        );
                        let expected = if y < z {
                            (1, false)
                        } else if b {
                            (2, false)
                        } else if z == 0 {
                            (0, true)
                        } else if y / z == 0 {
                            (3, false)
                        } else {
                            (4, false)
                        };
                        assert_eq!((chain.0, chain.2), expected, "{y} {z} {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn parser_limits() {
        // 256 operators, nesting as deep as the parser allows, and a long
        // chain, lowered and encoded.
        let bodies = [
            format!("$x = $y{};", " + $z".repeat(256)),
            format!("$x = {}$y{};", "(".repeat(63), " + $z)".repeat(63)),
            format!("$x = $y{};", " - ($z".repeat(63) + &")".repeat(63)),
            format!("$b = {}$c;", "!".repeat(63)),
            format!("$b = $c{};", " || ($y < $z".repeat(63) + &")".repeat(63)),
            format!("{}$x = 1;{}", "if $b || $c {".repeat(63), "}".repeat(63)),
            format!(
                "{}{{ $x = 2; }}",
                "if $x == 1 || $b { $x = $y / $z; } else ".repeat(2_000)
            ),
            // 63 nested blocks, each shadowing `$x` with a local.
            format!(
                "{}$y = $x;{}",
                "{ var $x = $x + 1; ".repeat(63),
                "}".repeat(63)
            ),
        ];
        for body in &bodies {
            let code = handler(body);
            crate::agi::logic::encode(&code).unwrap();
        }
        let (x, _, quit) = evaluate(&bodies[0], [0, 1, 1], [false; 2]);
        assert_eq!((x, quit), (1, false));
        let (x, _, _) = evaluate(&bodies[2], [0, 10, 1], [false; 2]);
        // 10 - (1 - (1 - ... (1 - 1))) with 63 subtractions in the
        // parentheses: the innermost is 1, then 0, 1, ... so 10 - 1.
        assert_eq!(x, 9);
        let (x, _, _) = evaluate(&format!("{} $x = $y;", bodies[7]), [1, 0, 0], [false; 2]);
        assert_eq!(x, 64);
    }

    #[test]
    fn division_by_zero_message() {
        let (main, room) = lower("var $d = 0; var $a = 9 / $d;", "on enter { $a %= $d; }").unwrap();
        assert!(matches!(
            &main[..],
            [
                Instr::AssignN(32, 0),
                Instr::AssignN(34, 9),
                Instr::If(..),
                ..
            ]
        ));
        assert!(room.iter().any(|i| matches!(i, Instr::If(Cond::EqualN(32, 0), body) if body == &[Instr::Print(1), Instr::Quit(1)])));
    }
}
