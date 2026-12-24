//! Walks of unmanaged objects: `OBJECT.walk_to` and how it ends.
//!
//! The interpreter's own `move.obj` moves the object, and turns it on the
//! way, as `ego.walk` cannot let it do for `ego` (see [`super::walk`]). It
//! never ends while something is in the way, so logic 0 also works out in
//! each cycle, before the room's logic runs, whether the object is getting
//! nearer to its target.
//!
//! Everything here is reserved and generated only for the objects that a
//! game walks, or asks how they walk (see [`EgoUses::walkers`]).

use super::code::{EgoUses, direction};
use super::logic::{Cond, Instr};
use super::lower::{EGO_X_VAR, EGO_Y_VAR, NEW_ROOM_FLAG};
use crate::game::Direction;

/// How many times an object is moved back, without having been nearer to its
/// target since than ever before, until its walk is blocked.
///
/// Beside a control line or an edge, cels of different sizes can move it to
/// and fro for ever. Between two such times it moves nearer, or its walk is
/// found to be stalled, so counting them always ends a walk.
const SETBACKS: u8 = 8;

/// The first four loops, with the way an object goes in each.
const LOOPS: [(Direction, u8); 4] = [
    (Direction::East, 0),
    (Direction::West, 1),
    (Direction::South, 2),
    (Direction::North, 3),
];

/// The variables and flags of an object that walks.
#[derive(Clone, Copy, Debug)]
pub struct Walker {
    /// The target of its last walk, and how many pixels it moves at a time.
    x: u8,
    y: u8,
    step: u8,
    /// How far it was from the target in the last cycle, along the axis on
    /// which it is farther, and the least that has been.
    left: u8,
    nearest: u8,
    /// How many times it has been moved back since it was last nearest.
    setbacks: u8,
    /// The way it last tried to walk, as one of the interpreter's directions,
    /// if the game asks for that.
    pub facing: Option<u8>,
    /// Set while a walk is under way.
    walking: u8,
    /// Set by `move.obj` when the object has arrived.
    arrived: u8,
    /// Set from when logic 0 finds that a walk has ended until the room's `on
    /// walk_end` handlers have run, or a statement discards the event.
    pub ended: u8,
    /// Set when the last walk ended blocked, until the next one starts.
    pub blocked: u8,
    /// Set when the object was no nearer and no farther in the last cycle.
    stalled: u8,
    /// Set once the object has been shown in the room.
    shown: u8,
}

/// An object that walks, for generating code.
#[derive(Clone, Copy, Debug)]
pub struct Patrol {
    pub walker: Walker,
    /// Its animated object.
    pub number: u8,
    /// Whether logic 0 turns it, because its view has five or more loops, for
    /// which only some interpreters do.
    pub turned: bool,
}

fn not(cond: Cond) -> Cond {
    Cond::Not(Box::new(cond))
}

impl Walker {
    /// Takes the storage of object `object` from what is free.
    pub fn new(
        uses: EgoUses,
        object: usize,
        mut var: impl FnMut() -> u8,
        mut flag: impl FnMut() -> u8,
    ) -> Self {
        Walker {
            x: var(),
            y: var(),
            step: var(),
            left: var(),
            nearest: var(),
            setbacks: var(),
            facing: uses.faces.has(object).then(&mut var),
            walking: flag(),
            arrived: flag(),
            ended: flag(),
            blocked: flag(),
            stalled: flag(),
            shown: flag(),
        }
    }
}

impl Patrol {
    /// `OBJECT.walk_to(X, Y, STEP)`. `scratch` is a variable that is free.
    pub fn start(&self, x: u8, y: u8, step: u8, scratch: u8) -> Vec<Instr> {
        let it = &self.walker;
        let mut out = vec![
            Instr::AssignN(it.x, x),
            Instr::AssignN(it.y, y),
            Instr::AssignN(it.step, step),
            Instr::Reset(it.arrived),
            Instr::Reset(it.ended),
            Instr::Reset(it.blocked),
            Instr::Set(it.walking),
        ];
        out.extend(self.measure_afresh());
        out.extend([
            Instr::If(Cond::IsSet(it.shown), self.go(scratch)),
            // `move.obj` would find an object that is not drawn to have
            // arrived, if it is near its target. Logic 0 finds this walk
            // blocked in the next cycle, as nothing is nearer than 0.
            Instr::If(
                not(Cond::IsSet(it.shown)),
                vec![
                    Instr::AssignN(it.setbacks, SETBACKS),
                    Instr::AssignN(it.nearest, 0),
                ],
            ),
        ]);
        out
    }

    /// Forgets how near the object has come. No target is 255 pixels away.
    fn measure_afresh(&self) -> [Instr; 4] {
        let it = &self.walker;
        [
            Instr::AssignN(it.left, 255),
            Instr::AssignN(it.nearest, 255),
            Instr::AssignN(it.setbacks, 0),
            Instr::Reset(it.stalled),
        ]
    }

    /// Sends the object toward its target. It has a direction at once, and
    /// moves after the logics have run.
    fn go(&self, scratch: u8) -> Vec<Instr> {
        let it = &self.walker;
        let mut out = vec![Instr::MoveObjV(
            self.number,
            it.x,
            it.y,
            it.step,
            it.arrived,
        )];
        out.extend(self.turn(scratch));
        out
    }

    /// Remembers the way the object is going, and turns it if the interpreter
    /// may not, unless it is not going anywhere.
    fn turn(&self, scratch: u8) -> Vec<Instr> {
        if self.walker.facing.is_none() && !self.turned {
            return Vec::new();
        }
        let mut out = vec![Instr::GetDir(self.number, scratch)];
        for (way, lp) in LOOPS {
            let number = direction(way);
            let mut body = Vec::new();
            if let Some(facing) = self.walker.facing {
                body.push(Instr::AssignN(facing, number));
            }
            if self.turned {
                body.push(Instr::SetLoop(self.number, lp));
            }
            let going = match way {
                Direction::North | Direction::South => Cond::EqualN(scratch, number),
                Direction::East => {
                    Cond::All(vec![Cond::GreaterN(scratch, 1), Cond::LessN(scratch, 5)])
                }
                Direction::West => Cond::GreaterN(scratch, 5),
            };
            out.push(Instr::If(going, body));
        }
        out
    }

    /// What follows showing the object: a walk under way goes on from there.
    /// `move.obj` starts again, as it may have found the object to have
    /// arrived where it was. A walk that began before the object was shown is
    /// still to be found blocked.
    pub fn shown(&self, scratch: u8) -> [Instr; 2] {
        let it = &self.walker;
        let mut body = self.measure_afresh().to_vec();
        body.extend(self.go(scratch));
        [
            Instr::Set(it.shown),
            Instr::If(
                Cond::All(vec![
                    Cond::IsSet(it.walking),
                    Cond::LessN(it.setbacks, SETBACKS),
                ]),
                body,
            ),
        ]
    }

    /// `OBJECT.stop()`.
    pub fn stop(&self) -> [Instr; 2] {
        let it = &self.walker;
        [
            Instr::Reset(it.ended),
            Instr::If(
                Cond::IsSet(it.walking),
                vec![Instr::Reset(it.walking), Instr::StopMotion(self.number)],
            ),
        ]
    }

    /// What a new room forgets: `new.room` has taken the object off the
    /// screen, and it starts facing right.
    fn enter(&self) -> Vec<Instr> {
        let it = &self.walker;
        let mut out = [it.walking, it.ended, it.shown].map(Instr::Reset).to_vec();
        if let Some(facing) = it.facing {
            out.push(Instr::AssignN(facing, direction(Direction::East)));
        }
        out
    }

    /// Finds out whether the walk under way has ended.
    fn each_cycle(&self) -> Instr {
        let it = &self.walker;
        // Free until the main logic looks at `ego`'s position, after the
        // room's logic.
        let (left, down) = (EGO_X_VAR, EGO_Y_VAR);
        let mut measure = vec![Instr::GetPosn(self.number, left, down)];
        for (at, target) in [(left, it.x), (down, it.y)] {
            // The distance is the target minus the position. If the object is
            // past the target, its mirror image is as far before it. 255 * N
            // is -N, as arithmetic wraps, and a distance never does.
            measure.extend([
                Instr::If(
                    Cond::GreaterV(at, target),
                    vec![
                        Instr::MulN(at, 255),
                        Instr::AddV(at, target),
                        Instr::AddV(at, target),
                    ],
                ),
                Instr::MulN(at, 255),
                Instr::AddV(at, target),
            ]);
        }
        measure.extend([
            Instr::If(Cond::GreaterV(down, left), vec![Instr::AssignV(left, down)]),
            // The interpreter does not take a step in a cycle in which it has
            // moved the object to fit a new cel, so once is no obstacle.
            Instr::If(
                Cond::EqualV(left, it.left),
                vec![
                    Instr::If(
                        Cond::IsSet(it.stalled),
                        vec![Instr::AssignN(it.setbacks, SETBACKS)],
                    ),
                    Instr::Set(it.stalled),
                ],
            ),
            Instr::If(
                not(Cond::EqualV(left, it.left)),
                vec![Instr::Reset(it.stalled)],
            ),
            Instr::If(
                Cond::GreaterV(left, it.left),
                vec![Instr::AddN(it.setbacks, 1)],
            ),
            Instr::If(
                Cond::LessV(left, it.nearest),
                vec![
                    Instr::AssignV(it.nearest, left),
                    Instr::AssignN(it.setbacks, 0),
                ],
            ),
            Instr::AssignV(it.left, left),
            Instr::If(
                not(Cond::LessN(it.setbacks, SETBACKS)),
                vec![
                    Instr::StopMotion(self.number),
                    Instr::Set(it.blocked),
                    Instr::Set(it.ended),
                ],
            ),
        ]);
        let mut body = vec![
            Instr::If(Cond::IsSet(it.arrived), vec![Instr::Set(it.ended)]),
            Instr::If(not(Cond::IsSet(it.arrived)), measure),
            Instr::If(Cond::IsSet(it.ended), vec![Instr::Reset(it.walking)]),
        ];
        let turn = self.turn(left);
        if !turn.is_empty() {
            body.push(Instr::If(Cond::IsSet(it.walking), turn));
        }
        Instr::If(Cond::IsSet(it.walking), body)
    }
}

/// What logic 0 runs in each cycle before the room's logic, so that every
/// walk that has ended has done so before any handler runs. Each object comes
/// with its index.
pub fn each_cycle(patrols: &[(usize, Patrol)]) -> Vec<Instr> {
    if patrols.is_empty() {
        return Vec::new();
    }
    let enter = patrols.iter().flat_map(|(_, it)| it.enter()).collect();
    let mut out = vec![Instr::If(Cond::IsSet(NEW_ROOM_FLAG), enter)];
    out.extend(patrols.iter().map(|(_, it)| it.each_cycle()));
    out
}
