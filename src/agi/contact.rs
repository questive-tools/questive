//! Contact of `ego` and unmanaged objects: `on touch(OBJECT)`.
//!
//! A room's logic works out in each cycle which objects have begun to touch
//! `ego`, before it runs any of the cycle's handlers. AGI's `distance` rounds,
//! so it only tells quickly that the two are far apart: the overlap comes
//! from their positions and the widths of their bodies, which are known.
//!
//! Everything here is reserved only for the objects that a game has an `on
//! touch` handler for, and generated only in the rooms that have one and may
//! show the object.

use super::code::{EGO, EGO_VIEW_VAR};
use super::logic::{Cond, Instr};

/// How far apart the bottom rows of two that touch can be.
const REACH: u8 = 4;

/// For how many cycles two must have been apart before they can begin to
/// touch again.
const APART: u8 = 10;

/// What `distance` gives if either of the two is not drawn. Otherwise it is
/// less.
const NOT_DRAWN: u8 = 255;

/// The last column of the screen, and so the last a body can start at.
const LAST_COLUMN: u8 = 159;

/// The variable and flag of an object that can touch `ego`.
#[derive(Clone, Copy, Debug)]
pub struct Toucher {
    /// How many cycles the two must still be apart before they can begin to
    /// touch. 0 if they can now.
    wait: u8,
    /// Whether they have begun to touch in this cycle.
    pub begun: u8,
}

/// How wide something is in one of its views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Body {
    /// The width of its body: of the view's first cel.
    pub width: u8,
    /// The width of the view's widest cel.
    pub widest: u8,
}

/// Variables that are free while contact is worked out.
#[derive(Clone, Copy, Debug)]
pub struct Scratch {
    pub ego: (u8, u8),
    pub object: (u8, u8),
    /// What is just past each of them.
    pub past: (u8, u8),
}

/// Sets `past` to `from` plus `width`, or to 255 if it would be more. Every
/// column is less than that.
fn go_past(past: u8, from: u8, width: u8) -> Vec<Instr> {
    let mut out = vec![Instr::AssignV(past, from), Instr::AddN(past, width)];
    let most = 255 - width;
    if most < LAST_COLUMN {
        out.push(Instr::If(
            Cond::GreaterN(from, most),
            vec![Instr::AssignN(past, 255)],
        ));
    }
    out
}

impl Toucher {
    /// Takes the storage of an object from what is free.
    pub fn new(var: u8, flag: u8) -> Self {
        Toucher {
            wait: var,
            begun: flag,
        }
    }

    /// What a new room does: whatever touches there begins to.
    pub fn enter(&self) -> Instr {
        Instr::AssignN(self.wait, 0)
    }

    /// Finds out whether animated object `number`, whose body is `object`,
    /// begins to touch `ego` in this cycle. `egos` has the number of each view
    /// `ego` can have, at least one, and its body in it.
    pub fn each_cycle(
        &self,
        number: u8,
        object: Body,
        egos: &[(u8, Body)],
        scratch: Scratch,
    ) -> Vec<Instr> {
        let ((ego_x, ego_y), (x, y)) = (scratch.ego, scratch.object);
        let (past_ego, past_object) = scratch.past;
        let mut near = vec![
            Instr::GetPosn(EGO, ego_x, ego_y),
            Instr::GetPosn(number, x, y),
        ];
        near.extend(go_past(past_object, x, object.width));
        let (_, first) = egos[0];
        if egos.iter().all(|(_, ego)| ego.width == first.width) {
            near.extend(go_past(past_ego, ego_x, first.width));
        } else {
            near.extend(egos.iter().map(|&(view, ego)| {
                Instr::If(
                    Cond::EqualN(EGO_VIEW_VAR, view),
                    go_past(past_ego, ego_x, ego.width),
                )
            }));
        }
        let touching = vec![
            Instr::If(Cond::EqualN(self.wait, 0), vec![Instr::Set(self.begun)]),
            // One of them is taken off again at once.
            Instr::AssignN(self.wait, APART + 1),
        ];
        // Rows are at most 167, so what is past them is less than 255.
        near.push(Instr::If(
            Cond::All(vec![
                Cond::GreaterV(past_object, ego_x),
                Cond::GreaterV(past_ego, x),
            ]),
            vec![
                Instr::AssignV(past_object, y),
                Instr::AddN(past_object, REACH + 1),
                Instr::AssignV(past_ego, ego_y),
                Instr::AddN(past_ego, REACH + 1),
                Instr::If(
                    Cond::All(vec![
                        Cond::GreaterV(past_object, ego_y),
                        Cond::GreaterV(past_ego, y),
                    ]),
                    touching,
                ),
            ],
        ));
        let distance = past_ego;
        vec![
            Instr::Reset(self.begun),
            Instr::Distance(EGO, number, distance),
            Instr::If(Cond::LessN(distance, beyond(object, egos)), near),
            Instr::If(
                Cond::GreaterN(self.wait, 0),
                vec![Instr::SubN(self.wait, 1)],
            ),
        ]
    }
}

/// A number that `distance` is always less than when the two touch.
///
/// It measures between the middles of the cels being shown, along both axes.
/// If one body starts left of the other, it is less than its width away, and
/// the other's middle is at most half its widest cel farther.
fn beyond(object: Body, egos: &[(u8, Body)]) -> u8 {
    let most = egos
        .iter()
        .flat_map(|(_, ego)| {
            [(object, ego), (*ego, &object)]
                .map(|(l, r)| u16::from(l.width) + u16::from(r.widest / 2))
        })
        .max()
        .expect("a view of `ego`");
    // The two start at most one column less than the width apart.
    let most = most - 1 + u16::from(REACH);
    u8::try_from(most + 1).unwrap_or(NOT_DRAWN)
}
