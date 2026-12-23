//! One-shot animations of `ego`: `ego.play`, the loop it locks, and how both
//! end.
//!
//! The interpreter's `end.of.loop` plays the loop, with a flag of its own:
//! logic 0 turns that into the event the room's `on play_end` handlers run
//! for. From the start of a play until its loop is released, the loop is
//! locked: the interpreter does not turn `ego`, and the code that shows it
//! standing or walking leaves its cels alone (see [`locked`]).
//!
//! Everything here is reserved and generated only in a game that plays loops
//! (see [`EgoUses::plays`]).

use super::code::{EGO, EgoUses, FACING_VAR, RESTART_WALK_FLAG, STANDING_CEL, direction};
use super::logic::{Cond, Instr};
use super::lower::{EGO_DIR_VAR, LAST_DIR_VAR, NEW_ROOM_FLAG, STILL_FLAG};
use super::walk::WALK_FLAG;
use crate::game::Direction;

/// Set from when a loop is played until it is released.
const LOCKED_FLAG: u8 = 210;
/// Set while a play is under way.
const PLAYING_FLAG: u8 = 211;
/// Set from when logic 0 finds that a play has ended until the room's `on
/// play_end` handlers have run, in the same cycle, or until a statement
/// discards the event.
pub const PLAY_END_FLAG: u8 = 212;
/// Set by the interpreter when it shows the loop's last cel, until logic 0
/// notices in the next cycle.
const DONE_FLAG: u8 = 213;
/// Set in the cycle a play starts in, in a game with slow plays.
const STARTING_FLAG: u8 = 214;

/// The loop `ego` showed before the loop was locked.
const BEFORE_VAR: u8 = 218;
/// How long each cel is shown, in a game with slow plays. The interpreter
/// takes it from a variable.
const TIME_VAR: u8 = 219;

/// A direction `ego` never has.
const NO_DIRECTION: u8 = 255;

/// The variables and flags a game with these `uses` reserves.
pub fn reserved(uses: EgoUses) -> (Vec<u8>, Vec<u8>) {
    let mut vars = vec![BEFORE_VAR];
    let mut flags = vec![LOCKED_FLAG, PLAYING_FLAG, PLAY_END_FLAG, DONE_FLAG];
    if uses.slow_plays {
        vars.push(TIME_VAR);
        flags.push(STARTING_FLAG);
    }
    (vars, flags)
}

fn not(cond: Cond) -> Cond {
    Cond::Not(Box::new(cond))
}

/// Whether `ego`'s loop is locked, so that nothing but a play changes the
/// cel it shows.
pub fn locked() -> Cond {
    Cond::IsSet(LOCKED_FLAG)
}

/// `cond`, and in a game that plays loops, that `ego`'s loop is not locked.
pub fn unless_locked(uses: EgoUses, cond: Cond) -> Cond {
    if uses.plays {
        Cond::All(vec![cond, not(locked())])
    } else {
        cond
    }
}

/// Whether no play is under way or has an event still to handle.
pub fn idle() -> [Cond; 2] {
    [
        not(Cond::IsSet(PLAYING_FLAG)),
        not(Cond::IsSet(PLAY_END_FLAG)),
    ]
}

/// Whether a play ended in the last cycle, before [`each_cycle`] has noticed
/// it.
pub fn ended() -> Cond {
    Cond::IsSet(DONE_FLAG)
}

/// Makes `ego`'s cels advance in every cycle, as they do unless a slow play
/// has locked its loop. After a play that has ended or been stopped, no cel
/// advances until the next play or the loop's release, so only those do this.
fn normal_time(uses: EgoUses) -> Vec<Instr> {
    if !uses.slow_plays {
        return Vec::new();
    }
    vec![
        Instr::Reset(STARTING_FLAG),
        Instr::AssignN(TIME_VAR, 1),
        Instr::CycleTime(EGO, TIME_VAR),
    ]
}

/// Plays loop `number`, which `ego`'s view has, showing each cel for `time`
/// cycles. `restarts` is whether the game uses [`RESTART_WALK_FLAG`].
///
/// `end.of.loop` keeps the first cel for a cycle of its own before it
/// starts counting, or the first advance would come before the cel was ever
/// drawn. With a cycle time of T, that would show it for 2T - 1 cycles, so a
/// slow play starts with a time of 1, and logic 0 sets T in the next cycle.
pub fn start(uses: EgoUses, number: u8, time: u8, restarts: bool) -> Vec<Instr> {
    let mut out = vec![
        Instr::If(not(locked()), vec![Instr::CurrentLoop(EGO, BEFORE_VAR)]),
        Instr::Set(LOCKED_FLAG),
        Instr::Set(PLAYING_FLAG),
        Instr::Reset(PLAY_END_FLAG),
    ];
    if restarts {
        // An `ego.set_view` before this one asked for it.
        out.push(Instr::Reset(RESTART_WALK_FLAG));
    }
    out.extend(normal_time(uses));
    if time > 1 {
        out.extend([Instr::AssignN(TIME_VAR, time), Instr::Set(STARTING_FLAG)]);
    }
    out.extend([
        Instr::FixLoop(EGO),
        Instr::SetLoop(EGO, number),
        Instr::SetCel(EGO, 0),
        // Last, as `set.cel` would make the first cel advance at once.
        Instr::EndOfLoop(EGO, DONE_FLAG),
    ]);
    out
}

/// `ego.stop()`, for plays: the loop stays locked, at the cel it shows.
/// Its cels do not advance until it is released or played again, so the
/// interpreter does not set the flag.
pub fn stop() -> [Instr; 2] {
    [
        Instr::Reset(PLAY_END_FLAG),
        Instr::If(
            Cond::IsSet(PLAYING_FLAG),
            vec![Instr::Reset(PLAYING_FLAG), Instr::StopCycling(EGO)],
        ),
    ]
}

/// `ego.release_loop()`: if the loop is locked, ends any play under way
/// without its event, and shows the walking loop for the way `ego` faces,
/// which the interpreter chooses again unless a scripted walk keeps it.
///
/// `ego` stands in the loop's first cel. If it is walking, `step` shows it
/// taking a step instead, if its view keeps that cel out of the walk.
/// `scratch` are two variables that are free here.
pub fn release(uses: EgoUses, scratch: (u8, u8), step: Vec<Instr>) -> Instr {
    let (chosen, loops) = scratch;
    let faces = |way| Cond::EqualN(FACING_VAR, direction(way));
    let choose = |conds, number| Instr::If(Cond::All(conds), vec![Instr::AssignN(chosen, number)]);
    let several = || Cond::GreaterN(loops, 1);
    let four = || Cond::GreaterN(loops, 3);
    let mut out = vec![Instr::Reset(LOCKED_FLAG), Instr::Reset(PLAYING_FLAG)];
    out.extend(normal_time(uses));
    out.extend([
        Instr::NormalCycle(EGO),
        // Loop 0, unless the view has one for the way `ego` faces.
        Instr::NumberOfLoops(EGO, loops),
        Instr::AssignN(chosen, 0),
        choose(vec![several(), faces(Direction::West)], 1),
        choose(vec![four(), faces(Direction::South)], 2),
        choose(vec![four(), faces(Direction::North)], 3),
        // Up and down have no loops of their own among two or three, so
        // walking that way kept the last one.
        Instr::If(
            Cond::All(vec![
                several(),
                not(four()),
                not(faces(Direction::East)),
                not(faces(Direction::West)),
            ]),
            vec![Instr::AssignV(chosen, BEFORE_VAR)],
        ),
        Instr::SetLoopV(EGO, chosen),
        Instr::SetCel(EGO, STANDING_CEL),
        if uses.walks {
            Instr::If(not(Cond::IsSet(WALK_FLAG)), vec![Instr::ReleaseLoop(EGO)])
        } else {
            Instr::ReleaseLoop(EGO)
        },
        // In a room's logic, the still flag is the last cycle's, but if `ego`
        // has turned since, it is about to walk.
        Instr::If(
            Cond::All(vec![
                not(Cond::EqualN(EGO_DIR_VAR, 0)),
                not(Cond::EqualV(EGO_DIR_VAR, LAST_DIR_VAR)),
            ]),
            vec![Instr::Reset(STILL_FLAG)],
        ),
        // `normal.cycle` has started the cels. In a room's logic, logic 0
        // still has to work out whether `ego` stands, but in a command's
        // handler it has done so already.
        Instr::If(Cond::IsSet(STILL_FLAG), vec![Instr::StopCycling(EGO)]),
        Instr::If(Cond::EqualN(EGO_DIR_VAR, 0), vec![Instr::StopCycling(EGO)]),
    ]);
    out.extend(step);
    Instr::If(locked(), out)
}

/// What logic 0 runs in each cycle before the room's logic: it notices that
/// a play has ended.
///
/// `restarts` is whether the game uses [`RESTART_WALK_FLAG`].
pub fn each_cycle(uses: EgoUses, restarts: bool) -> Vec<Instr> {
    // Leaving a room releases the loop, which ends a play under way. Its
    // event, and a walk the release started again, belong to that room.
    let mut entered = vec![Instr::Reset(PLAY_END_FLAG)];
    if restarts {
        entered.push(Instr::Reset(RESTART_WALK_FLAG));
    }
    let mut out = vec![Instr::If(Cond::IsSet(NEW_ROOM_FLAG), entered)];
    if uses.slow_plays {
        out.push(Instr::If(
            Cond::IsSet(STARTING_FLAG),
            vec![Instr::Reset(STARTING_FLAG), Instr::CycleTime(EGO, TIME_VAR)],
        ));
    }
    out.push(Instr::If(
        ended(),
        vec![
            Instr::Reset(DONE_FLAG),
            Instr::Reset(PLAYING_FLAG),
            Instr::Set(PLAY_END_FLAG),
            // The interpreter does not move `ego` in the cycle its loop ends
            // in. A walking `ego` is not still because of that, and must not
            // be shown standing if the loop is released now, so it seems to
            // have turned.
            Instr::If(
                not(Cond::IsSet(STILL_FLAG)),
                vec![Instr::AssignN(LAST_DIR_VAR, NO_DIRECTION)],
            ),
        ],
    ));
    out
}
