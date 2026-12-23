//! Scripted walks of `ego`: `ego.walk` and how it ends.
//!
//! The interpreter's own `move.obj` is not used: it never ends when `ego`
//! is blocked, gives the player control when it ends, and cannot run
//! together with `end.of.loop`. Instead, logic 0 steers `ego` with `v6`,
//! its direction, under program control, and works out in each cycle, before
//! the room's logic runs, how far `ego` still has to go.
//!
//! Everything here is reserved and generated only in a game that uses
//! scripted walks (see [`EgoUses::walks`]).

use super::code::{EGO, EGO_EDGE_VAR, EgoUses, HOLD_FLAG, Operand, direction};
use super::logic::{Cond, Instr};
use super::lower::{EGO_DIR_VAR, EGO_X_VAR, EGO_Y_VAR, NEW_ROOM_FLAG, STILL_FLAG};
use super::play;
use crate::game::Direction;

/// Set while a scripted walk is under way. The player cannot move `ego`.
pub const WALK_FLAG: u8 = 206;
/// Set from when logic 0 finds that a walk has reached its target or is
/// blocked until the room's `on walk_end` handlers have run, in the same
/// cycle, or until a statement discards the event.
pub const WALK_END_FLAG: u8 = 207;
/// Set when the last walk ended blocked, until the next one starts.
pub const BLOCKED_FLAG: u8 = 208;
/// Set when `ego` did not move at all in the last cycle of a walk.
const STALLED_FLAG: u8 = 209;

/// The walk's direction, as in `v6`.
const DIRECTION_VAR: u8 = 211;
/// How many pixels `ego` moves at a time.
const STEP_VAR: u8 = 212;
/// How far `ego` still has to go, and the least that has been.
const LEFT_VAR: u8 = 213;
const NEAREST_VAR: u8 = 214;
/// Where `ego` was in the last cycle: along the walk, counted so that it
/// grows as `ego` walks forward, and across it.
const ALONG_VAR: u8 = 215;
const ACROSS_VAR: u8 = 216;
/// How many times `ego` has been moved back or aside since it was last
/// nearer to its target than ever before.
const SETBACKS_VAR: u8 = 217;

pub const VARS: [u8; 7] = [
    DIRECTION_VAR,
    STEP_VAR,
    LEFT_VAR,
    NEAREST_VAR,
    ALONG_VAR,
    ACROSS_VAR,
    SETBACKS_VAR,
];
pub const FLAGS: [u8; 4] = [WALK_FLAG, WALK_END_FLAG, BLOCKED_FLAG, STALLED_FLAG];

/// The setbacks after which a walk is blocked.
///
/// A cel that is wider or taller than the last can move `ego` back from an
/// edge, again and again as its loop repeats, and a new view can move it
/// once, by any distance. Between two setbacks `ego` moves nearer or is
/// stalled, so counting them always ends a walk, however far one moved it,
/// while counting cycles would end a slow walk that was moved a long way.
const SETBACKS: u8 = 8;

fn not(cond: Cond) -> Cond {
    Cond::Not(Box::new(cond))
}

/// Whether no walk is under way or has an event still to handle.
pub fn idle() -> [Cond; 2] {
    [not(Cond::IsSet(WALK_FLAG)), not(Cond::IsSet(WALK_END_FLAG))]
}

/// Turns a coordinate N into 255 - N, which grows as `ego` walks north or
/// west. Arithmetic wraps, so 255 * N is -N.
fn reverse(var: u8) -> [Instr; 2] {
    [Instr::MulN(var, 255), Instr::AddN(var, 255)]
}

/// Starts a walk of `distance` pixels, `step` at a time. In logic 0, where
/// objects' handlers run, `commanded` is set.
pub fn start(
    uses: EgoUses,
    way: Direction,
    distance: Operand,
    step: u8,
    commanded: bool,
) -> Vec<Instr> {
    let number = direction(way);
    let mut out = vec![
        match distance {
            Operand::Const(n) => Instr::AssignN(LEFT_VAR, n),
            Operand::Var(var) | Operand::Temp(var) => Instr::AssignV(LEFT_VAR, var),
        },
        Instr::AssignV(NEAREST_VAR, LEFT_VAR),
        Instr::AssignN(DIRECTION_VAR, number),
        Instr::AssignN(STEP_VAR, step),
        Instr::AssignN(SETBACKS_VAR, 0),
        match way {
            Direction::East | Direction::West => Instr::GetPosn(EGO, ALONG_VAR, ACROSS_VAR),
            Direction::North | Direction::South => Instr::GetPosn(EGO, ACROSS_VAR, ALONG_VAR),
        },
    ];
    if matches!(way, Direction::North | Direction::West) {
        out.extend(reverse(ALONG_VAR));
    }
    out.extend([
        Instr::Reset(STALLED_FLAG),
        Instr::Reset(BLOCKED_FLAG),
        Instr::Reset(WALK_END_FLAG),
        Instr::Set(WALK_FLAG),
        Instr::ProgramControl,
        Instr::StepSize(EGO, STEP_VAR),
        Instr::FixLoop(EGO),
        // A walk shorter than a step ends where it starts, so `ego` must not
        // take one before that is noticed.
        Instr::AssignN(EGO_DIR_VAR, 0),
    ]);
    let mut moving = vec![Instr::AssignN(EGO_DIR_VAR, number)];
    if commanded {
        // Logic 0 has already found `ego` standing, and stopped its cels.
        moving.push(Instr::Reset(STILL_FLAG));
        let cycle = Instr::StartCycling(EGO);
        moving.push(if uses.plays {
            Instr::If(not(play::locked()), vec![cycle])
        } else {
            cycle
        });
    }
    out.push(Instr::If(not(Cond::LessV(LEFT_VAR, STEP_VAR)), moving));
    out
}

/// Ends a walk under way: `ego` stops, with its normal speed and loops, and
/// the player gets control unless a `with` block holds it.
fn end(uses: EgoUses) -> Vec<Instr> {
    let mut out = vec![
        Instr::Reset(WALK_FLAG),
        Instr::AssignN(EGO_DIR_VAR, 0),
        Instr::AssignN(STEP_VAR, 1),
        Instr::StepSize(EGO, STEP_VAR),
        // A loop being played, or held after it, stays.
        if uses.plays {
            Instr::If(not(play::locked()), vec![Instr::ReleaseLoop(EGO)])
        } else {
            Instr::ReleaseLoop(EGO)
        },
    ];
    out.push(if uses.suspends {
        Instr::If(not(Cond::IsSet(HOLD_FLAG)), vec![Instr::PlayerControl])
    } else {
        Instr::PlayerControl
    });
    out
}

/// `ego.stop()`, for walks.
pub fn stop(uses: EgoUses) -> [Instr; 2] {
    [
        Instr::Reset(WALK_END_FLAG),
        Instr::If(Cond::IsSet(WALK_FLAG), end(uses)),
    ]
}

/// What logic 0 runs in each cycle before the room's logic: it ends a walk
/// that has reached its target or is blocked, and steers any other.
///
/// The interpreter moves `ego` after the logics have run, so this sees where
/// the last cycle's step took it.
pub fn each_cycle(uses: EgoUses) -> Vec<Instr> {
    // Free until the main logic looks at `ego`'s position again, after the
    // room's logic.
    let (along, across) = (EGO_X_VAR, EGO_Y_VAR);
    let mut walk = vec![Instr::GetPosn(EGO, along, across)];
    for way in [Direction::North, Direction::South] {
        walk.push(Instr::If(
            Cond::EqualN(DIRECTION_VAR, direction(way)),
            vec![Instr::GetPosn(EGO, across, along)],
        ));
    }
    for way in [Direction::North, Direction::West] {
        walk.push(Instr::If(
            Cond::EqualN(DIRECTION_VAR, direction(way)),
            reverse(along).to_vec(),
        ));
    }
    let (same_along, same_across) = (
        Cond::EqualV(along, ALONG_VAR),
        Cond::EqualV(across, ACROSS_VAR),
    );
    let setback = Instr::AddN(SETBACKS_VAR, 1);
    let mut stalled = vec![same_along.clone(), same_across.clone()];
    if uses.plays {
        // The interpreter does not move `ego` in the cycle its loop ends in,
        // so that says nothing about an obstacle, and a stall before it still
        // counts.
        stalled.push(not(play::ended()));
    }
    walk.extend([
        // Not having moved for one cycle is no obstacle: the interpreter does
        // not take a step in a cycle in which it has moved `ego` to fit a new
        // cel. Two are.
        Instr::If(
            Cond::All(stalled),
            vec![
                Instr::If(
                    Cond::IsSet(STALLED_FLAG),
                    vec![Instr::AssignN(SETBACKS_VAR, SETBACKS)],
                ),
                Instr::Set(STALLED_FLAG),
            ],
        ),
        Instr::If(
            not(same_across.clone()),
            vec![
                Instr::Reset(STALLED_FLAG),
                Instr::AssignV(ACROSS_VAR, across),
            ],
        ),
    ]);
    // Moved aside only. This is tested before the line above forgets it.
    let aside = Instr::If(
        Cond::All(vec![same_along, not(same_across)]),
        vec![setback.clone()],
    );
    walk.insert(walk.len() - 1, aside);
    walk.extend([
        // Forward: `ego` has that much less to go, but not less than nothing,
        // if it was moved past its target. The distance moved is worked out
        // in the variable holding the last position.
        Instr::If(
            Cond::GreaterV(along, ALONG_VAR),
            vec![
                Instr::Reset(STALLED_FLAG),
                Instr::MulN(ALONG_VAR, 255),
                Instr::AddV(ALONG_VAR, along),
                Instr::If(
                    Cond::LessV(LEFT_VAR, ALONG_VAR),
                    vec![Instr::AssignV(ALONG_VAR, LEFT_VAR)],
                ),
                Instr::SubV(LEFT_VAR, ALONG_VAR),
                Instr::AssignV(ALONG_VAR, along),
            ],
        ),
        // Back: it has more to go, but 255 is longer than any journey on the
        // screen, so stopping there loses nothing.
        Instr::If(
            Cond::LessV(along, ALONG_VAR),
            vec![
                Instr::Reset(STALLED_FLAG),
                setback,
                Instr::SubV(ALONG_VAR, along),
                Instr::AddV(LEFT_VAR, ALONG_VAR),
                Instr::If(
                    Cond::LessV(LEFT_VAR, ALONG_VAR),
                    vec![Instr::AssignN(LEFT_VAR, 255)],
                ),
                Instr::AssignV(ALONG_VAR, along),
            ],
        ),
        Instr::If(
            Cond::LessV(LEFT_VAR, NEAREST_VAR),
            vec![
                Instr::AssignV(NEAREST_VAR, LEFT_VAR),
                Instr::AssignN(SETBACKS_VAR, 0),
            ],
        ),
        // An edge or the horizon cut the last step short. This comes first: it
        // is blocked even if it is near enough to its target. Clearing the
        // edge keeps the room's exits from being taken.
        Instr::If(
            not(Cond::EqualN(EGO_EDGE_VAR, 0)),
            vec![
                Instr::AssignN(EGO_EDGE_VAR, 0),
                Instr::Set(BLOCKED_FLAG),
                Instr::Set(WALK_END_FLAG),
            ],
        ),
        Instr::If(
            Cond::LessV(LEFT_VAR, STEP_VAR),
            vec![Instr::Set(WALK_END_FLAG)],
        ),
        Instr::If(
            Cond::All(vec![
                not(Cond::IsSet(WALK_END_FLAG)),
                not(Cond::LessN(SETBACKS_VAR, SETBACKS)),
            ]),
            vec![Instr::Set(BLOCKED_FLAG), Instr::Set(WALK_END_FLAG)],
        ),
        Instr::If(Cond::IsSet(WALK_END_FLAG), end(uses)),
        // Program control is taken again in case restoring a game lost it, and
        // an arrow key pressed then must not turn `ego`.
        Instr::If(
            Cond::IsSet(WALK_FLAG),
            vec![
                Instr::ProgramControl,
                Instr::AssignV(EGO_DIR_VAR, DIRECTION_VAR),
            ],
        ),
    ]);
    vec![
        // `new.room` has cancelled a walk, and undone what it changed, except
        // that `ego` would walk on.
        Instr::If(
            Cond::IsSet(NEW_ROOM_FLAG),
            vec![
                Instr::If(Cond::IsSet(WALK_FLAG), vec![Instr::AssignN(EGO_DIR_VAR, 0)]),
                Instr::Reset(WALK_FLAG),
                Instr::Reset(WALK_END_FLAG),
            ],
        ),
        Instr::If(Cond::IsSet(WALK_FLAG), walk),
    ]
}
