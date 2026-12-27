//! Lowers a checked [`Game`] to AGI resources.
//!
//! Each room, including those in areas, becomes a logic, numbered from 1 in
//! the order of the area tree (see `room_numbers`), which is declaration
//! order unless an area is reopened. Each picture that a room uses is
//! numbered from 0 in declaration order, and so is each view used by `ego`
//! or another object; unused pictures and views are left out. `ego` is
//! animated object 0, and the other objects follow in declaration order.
//! Logic 0 is the main logic, which the interpreter runs every cycle:
//!
//! ```text
//! if (!isset(f_started)) {       // first cycle of a new game
//!     set(f_started);
//!     assignn(v10, 2);           // normal speed
//!     if (!isset(f6)) {          // not after a restart, which keeps them
//!         set.key(0, 44, c_quit);    // Alt+Z
//!         set.key(0, 63, c_save);    // F5
//!         set.key(0, 65, c_restore); // F7
//!         set.key(0, 67, c_restart); // F9
//!         set.key(0, 58 + N, c_fN);  // each key a room or area handles
//!     }
//!     set(f_place_ego);          // if ego has a view
//!     ...                        // initialize the global bindings
//!     new.room(START_ROOM);      // ends this cycle
//! }
//! if (controller(c_quit)) {
//!     quit(0);                   // asks the player first
//! }
//! if (controller(c_save)) {
//!     save.game();
//! }
//! if (controller(c_restore)) {
//!     restore.game();            // runs logic 0 again if it restores
//! }
//! if (controller(c_restart)) {
//!     restart.game();            // asks first; runs logic 0 again
//! }
//! ...                            // find what was typed, if the game
//!                                // declares verbs or rooms respond to
//!                                // commands (see `verbs.rs`)
//! call.v(v0);                    // run the current room's logic
//! ...                            // if ego has a view: show it standing
//!                                // while it is not moving (see below)
//! ...                            // the commands, if any
//! ...                            // if a view of ego's has `walk_from = 1`:
//! return();                      // keep cel 0 out of the walk
//! ```
//!
//! Restoring a saved game runs logic 0 again from the start, with the saved
//! values and without setting the new room flag, so neither the new game
//! block nor a room's initialization and `on enter` run again. Restarting
//! clears the flags, so the new game block runs again.
//!
//! A room logic runs its `on enter` handler when the interpreter's new room
//! flag (f5) is set, which is during the first cycle in that room. Before
//! the handler, it draws the room's picture, if it has one, or a black
//! picture in a game where other rooms have one, `ego` has a view, a room
//! shows an object or a managed object with a view can be in a room, and
//! `ego`, if it has a view, which `new.room` has removed. `ego` is moved to its starting
//! position only at the start of the game; the interpreter then moves it
//! with the arrow keys, animating it, and keeps it out of the places the
//! picture's control lines block:
//!
//! Bindings, statements and expressions are lowered in `code.rs`.
//!
//! ```text
//! if (isset(f5)) {
//!     assignn(v200, PICTURE);    // picture commands take a variable
//!     assignv(vT, v1);           // for each area the room is in,
//!     subn(vT, FIRST);           // outermost first: unless the previous
//!     if (greatern(vT, LAST - FIRST)) {  // room, v1, is one of the
//!         ...                    // area's, FIRST to LAST, initialize its
//!     }                          // bindings
//!     ...                        // on draw, which may assign v200
//!     load.pic(v200);
//!     draw.pic(v200);
//!     discard.pic(v200);
//!     animate.obj(o0);           // if ego has a view
//!     load.view(VIEW);
//!     set.view(o0, VIEW);
//!     if (isset(f_place_ego)) {
//!         reset(f_place_ego);
//!         position(o0, X, Y);
//!     }
//!     draw(o0);
//!     show.pic();                // if a picture was drawn
//!     animate.obj(oN);           // for each object this logic may show
//!     load.view(VIEW);
//!     set.view(oN, VIEW);
//!     set.cel(oN, PHASE);        // N modulo the cels of loop 0
//!     ignore.objs(oN);           // never stops ego
//!     ignore.horizon(oN);        // may be in the sky
//!     ...                        // the same test for each area again,
//!                                // outermost first, to run its on enter
//!     ...                        // initialize the room's bindings
//!     ...                        // on enter, where OBJECT.show(X, Y) is
//! }                              // erase(oN); position(oN, X, Y); draw(oN);
//! if (equaln(v2, EDGE)) {        // for each exit: ego walked into its edge
//!     ...                        // on exit of each area left, innermost
//!     new.room(ROOM);            // first; puts ego at the opposite edge
//! }
//! if (controller(c_fN)) {        // for each key the room or its areas
//!     ...                        // handle, F1 first: the areas' on key,
//! }                              // outermost first, then the room's
//! return();
//! ```
//!
//! The standard controls are tested in logic 0 before the room's logic
//! runs, and the typed commands after, or at its end if the room or an area
//! responds to them, so the keys come between them. A
//! restore or restart that goes ahead, and `new.room`, clear the
//! controllers, so no key pressed with them is handled afterwards.
//!
//! An area's rooms, including those of the areas nested in it, are numbered
//! together, so their numbers are a range. `new.room` sets v1 to the room
//! being left, and to 0 at the start of a game, so a room knows which of
//! its areas are newly entered without bookkeeping of its own: those whose
//! range does not include v1. AGI's arithmetic wraps, so `v1 - FIRST` is
//! greater than `LAST - FIRST` exactly when v1 is outside the range, which
//! needs no `||`. Which areas an exit leaves is known when the game is
//! compiled: those its room is in and the exit's room is not.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::fold;
use crate::game::{
    COMMAND_WORDS, Command, Coordinate, Direction, Expr, Game, Handled, IGNORED_WORDS, Key,
    Location, Own, Part, Position, Segment, Stmt, Text, Type,
};
use crate::source::Span;

use super::code::{
    self, ARRIVAL_FLAG, ARRIVAL_X_VAR, ARRIVAL_Y_VAR, Code, DESTINATION_VAR, EGO, EGO_EDGE_VAR,
    EGO_VIEW_VAR, PICTURE_VAR, RESTART_WALK_FLAG, STANDING_CEL,
};
use super::contact::Body;
use super::logic::{self, Cond, Instr};
use super::{patrol, play, v2, verbs, view, walk};

/// Set by the interpreter during the first cycle after `new.room`.
pub(super) const NEW_ROOM_FLAG: u8 = 5;
/// The current room number, set by `new.room`.
pub(super) const ROOM_VAR: u8 = 0;
/// The room number before the last `new.room`, which sets it: 0 when the
/// game starts or restarts, as the main logic is logic 0.
const PREVIOUS_ROOM_VAR: u8 = 1;
/// The interpreter's delay between cycles, in twentieths of a second. It
/// starts at 0, the fastest speed.
const SPEED_VAR: u8 = 10;
/// The delay Sierra's games start with, which their menus call normal
/// speed.
const NORMAL_SPEED: u8 = 2;
/// Set by the interpreter when the player restarts the game. Restarting
/// clears the other flags but keeps the key map, so the keys are mapped
/// only when this is clear.
const RESTART_FLAG: u8 = 6;
/// Set once the game has started. Flags are cleared on restart, which
/// starts the game again.
const STARTED_FLAG: u8 = 200;
/// Set at the start of a game, until `ego` has been moved to its starting
/// position.
pub(super) const PLACE_EGO_FLAG: u8 = 201;
/// The direction `ego` is moving in, set by the interpreter from the
/// arrow keys: 0 when it is not moving.
pub(super) const EGO_DIR_VAR: u8 = 6;
/// `ego`'s position this cycle, and its position and direction last cycle.
pub(super) const EGO_X_VAR: u8 = 201;
pub(super) const EGO_Y_VAR: u8 = 202;
pub(super) const LAST_X_VAR: u8 = 203;
pub(super) const LAST_Y_VAR: u8 = 204;
pub(super) const LAST_DIR_VAR: u8 = 205;
/// Set while `ego` is standing still.
pub(super) const STILL_FLAG: u8 = 202;
/// The keys of the interpreter's standard interfaces, as Sierra's games
/// bind them, each with the controller it sets and the command run when
/// it is set. Each key has no ASCII code, and is given by its scan code.
const KEYS: [((u8, u8), u8, Instr); 4] = [
    // Alt+Z quits, asking the player first.
    ((0, 0x2C), 1, Instr::Quit(0)),
    // F5 saves.
    ((0, 0x3F), 2, Instr::SaveGame),
    // F7 restores.
    ((0, 0x41), 3, Instr::RestoreGame),
    // F9 restarts, asking the player first.
    ((0, 0x43), 4, Instr::RestartGame),
];
/// The keys the standard controls use, which `on key` cannot handle, by
/// function key number, with what they do.
const STANDARD_KEYS: [(u8, &str); 3] = [
    (5, "saves the game"),
    (7, "restores a saved game"),
    (9, "restarts the game"),
];
/// The controllers of the keys `on key` handles: F1's is 11, F10's is 20.
const KEY_CONTROLLERS: u8 = 10;
/// The scan code of a function key, which has no ASCII code: F1's is 59.
fn key_scan(key: Key) -> u8 {
    58 + key.number()
}
/// The controller of a key `on key` handles.
fn key_controller(key: Key) -> u8 {
    KEY_CONTROLLERS + key.number()
}
/// What a key does as a standard control, if it is one.
fn standard_key(key: Key) -> Option<&'static str> {
    STANDARD_KEYS
        .iter()
        .find(|&&(number, _)| number == key.number())
        .map(|&(_, what)| what)
}

/// Tab, which shows the inventory in a game with commands, and the
/// controller it sets.
const TAB_KEY: (u8, u8) = (9, 0);
const INVENTORY_CONTROLLER: u8 = 5;
/// Set by the interpreter when the player has typed a line this cycle.
pub(super) const INPUT_FLAG: u8 = 2;
/// Set by the interpreter when `said()` has matched this cycle's line.
pub(super) const SAID_FLAG: u8 = 4;
/// The position of the first word the interpreter did not know in this
/// cycle's line, counting from 1, or 0.
pub(super) const UNKNOWN_WORD_VAR: u8 = 9;
/// The built-in commands' responses (see the design's Built-in commands).
const TAKEN: &str = "Taken.";
const DROPPED: &str = "Dropped.";
const ALREADY_HAVE: &str = "You already have that.";
const NOT_HERE: &str = "You don't see that here.";
const CANNOT_TAKE: &str = "You can't take that.";
const NOT_CARRYING: &str = "You aren't carrying that.";
const UNKNOWN_WORD: &str = "I don't understand that word.";
const NOT_UNDERSTOOD: &str = "I don't understand.";
/// A picture that fills the screen with black: `draw.pic` clears the
/// screen to white, then the whole of it is filled.
const BLACK_PICTURE: &[u8] = &[0xF0, 0x00, 0xF8, 0, 0, 0xFF];
/// The width and height of the AGI picture.
const SCREEN: (u64, u64) = (160, 168);

/// The most objects other than `ego`: the OBJECT file gives the interpreter
/// 16 animated objects, and `ego` is one of them.
const MAX_OBJECTS: usize = 15;
/// The interpreter's horizon at the start of a room. It moves an object at
/// or above it to the row below.
const HORIZON: u64 = 36;
/// The highest logic number.
const MAX_LOGIC: usize = 255;
/// The most views a game can use: they are numbered from 0 to 255.
const MAX_VIEWS: usize = 256;
/// The most rooms a game with managed objects can have: an item in room 255
/// is carried.
const MAX_ROOMS_WITH_ITEMS: usize = 254;
/// The most managed objects: items 1 to 255, after the placeholder item 0.
const MAX_ITEMS: usize = 255;
/// The most portable objects, so that every set of carried objects fits the
/// interpreter's inventory screen, two names to a row on rows 2 to 23.
const MAX_PORTABLE: usize = 44;
/// The longest inventory name that does not run into the name beside it on
/// the inventory screen.
const MAX_NAME_LEN: usize = 18;
/// The room of an item that is carried.
const CARRIED: u8 = 255;
/// The longest word that fits on the input line after `take ` or `drop `
/// on every interpreter: 2.936 takes 40 characters, but ScummVM 2026.1.0
/// only 38.
const MAX_WORD_LEN: usize = 33;
/// The largest `WORDS.TOK`, whose letter index holds 16-bit offsets.
const MAX_WORDS_TOK: usize = 0xFFFF;
/// The group of the words commands ignore, which `said()` skips.
const IGNORED_GROUP: u16 = 0;
/// The groups of the command words. Groups 0, 1 and 9999 have meanings of
/// their own in `said()`.
const TAKE_GROUP: u16 = 2;
const DROP_GROUP: u16 = 3;
const INVENTORY_GROUP: u16 = 4;
/// The group of the first object with words; each object's words are a
/// group of their own, in declaration order.
const FIRST_OBJECT_GROUP: u16 = 5;
/// The room of an item that is nowhere.
const NOWHERE: u8 = 0;
/// The entries in the interpreter's script buffer, which records every
/// logic, view and picture loaded, and every picture drawn or discarded,
/// since the last `new.room`, so that restoring a game can do them again
/// (`SCRIPT.C` and `RESTORE.C`). It stops the game when the buffer is
/// full.
pub(super) const SCRIPT_SIZE: usize = 50;
/// The script buffer entries a picture change records: `load.pic`,
/// `draw.pic` and `discard.pic`.
const PICTURE_ENTRIES: usize = 3;

/// Encoded AGI resources, each indexed by its resource number, and the
/// inventory items.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Resources {
    pub logics: Vec<Vec<u8>>,
    /// Picture files, packaged unchanged.
    pub pictures: Vec<Vec<u8>>,
    /// View files, packaged unchanged.
    pub views: Vec<Vec<u8>>,
    /// The inventory items after the placeholder item 0, one for each
    /// managed object, in order: its name, empty if it is not portable, and
    /// its starting room.
    pub items: Vec<(Vec<u8>, u8)>,
    /// The vocabulary, sorted by word: each word the player can type and
    /// its group.
    pub words: Vec<(String, u16)>,
}

/// Shows `ego` standing, rather than walking on the spot, while it is not
/// moving.
///
/// The interpreter cycles an object's cels every cycle, whether or not it
/// moves, so Sierra's games stop the cycling themselves (Space Quest II's
/// logic 0 does the same tests). `ego` is still if it has no direction, or
/// if neither its position nor its direction has changed since the last
/// cycle, as when it walks into a block line or an edge without an exit.
/// Comparing the direction too lets `ego` start walking again: in the cycle
/// a key is pressed, its direction changes before it has moved. Then cel
/// 0 of its loop is shown, which is the standing pose.
///
/// This runs after the room's logic, which has given `ego` its view: in the
/// first cycle in a room, `set.cel` would fail before that. [`remember`]
/// follows it.
///
/// While `ego`'s loop is locked, this only finds out whether it is still.
fn standing(uses: code::EgoUses) -> Vec<Instr> {
    let still = Instr::Set(STILL_FLAG);
    vec![
        Instr::GetPosn(EGO, EGO_X_VAR, EGO_Y_VAR),
        Instr::Reset(STILL_FLAG),
        Instr::If(Cond::EqualN(EGO_DIR_VAR, 0), vec![still.clone()]),
        Instr::If(
            Cond::All(vec![
                Cond::EqualV(EGO_X_VAR, LAST_X_VAR),
                Cond::EqualV(EGO_Y_VAR, LAST_Y_VAR),
                Cond::EqualV(EGO_DIR_VAR, LAST_DIR_VAR),
            ]),
            vec![still],
        ),
        Instr::If(
            play::unless_locked(uses, Cond::IsSet(STILL_FLAG)),
            vec![Instr::StopCycling(EGO), Instr::SetCel(EGO, STANDING_CEL)],
        ),
        Instr::If(
            play::unless_locked(uses, Cond::Not(Box::new(Cond::IsSet(STILL_FLAG)))),
            vec![Instr::StartCycling(EGO)],
        ),
    ]
}

/// Remembers `ego`'s position and direction for [`standing`] to compare in
/// the next cycle.
fn remember() -> [Instr; 3] {
    [
        Instr::AssignV(LAST_X_VAR, EGO_X_VAR),
        Instr::AssignV(LAST_Y_VAR, EGO_Y_VAR),
        Instr::AssignV(LAST_DIR_VAR, EGO_DIR_VAR),
    ]
}

/// Every view `ego` can have, by its index in `game.views`.
fn ego_views(game: &Game) -> BTreeSet<usize> {
    game.ego_view
        .into_iter()
        .chain(game.ego_views.iter().map(|&(view, _)| view))
        .collect()
}

/// Turns `ego` to the walking loop for its direction, if its view has five
/// or more loops.
///
/// Interpreter 2.936 does this itself, but Sierra's `ANIMATE.C` and ScummVM
/// turn only views of two to four loops. This chooses the loops they choose
/// for a view of four, so on 2.936 it changes nothing.
///
/// It compares the loop shown in every cycle, rather than waiting for the
/// direction to change, since `ego.set_view` or a new room can leave another
/// loop showing while `ego` walks on. Without a direction, `ego` keeps the
/// loop it has.
///
/// The interpreter turns `ego` after the logics have run, so this comes after
/// the commands, whose handlers may change `ego`'s view, and before
/// [`Walks::code`], which must see the loop turned to. It uses a variable
/// [`remember`] sets, which must follow it.
fn turning(game: &Game, views: &[Option<view::Checked>], uses: code::EgoUses) -> Vec<Instr> {
    let all = ego_views(game);
    let turned = all
        .iter()
        // An invalid view has been reported.
        .filter(|&&view| views[view].is_some_and(|view| view.loops > 4))
        .count();
    if turned == 0 {
        return Vec::new();
    }
    let scratch = LAST_X_VAR;
    let after = |dir| Cond::GreaterN(EGO_DIR_VAR, dir);
    let turn = |mut toward: Vec<Cond>, lp| {
        toward.push(Cond::Not(Box::new(Cond::EqualN(scratch, lp))));
        Instr::If(Cond::All(toward), vec![Instr::SetLoop(EGO, lp)])
    };
    // Directions go clockwise from 1, up. A diagonal is right or left.
    let choose = vec![
        Instr::CurrentLoop(EGO, scratch),
        turn(vec![after(1), Cond::LessN(EGO_DIR_VAR, 5)], 0),
        turn(vec![after(5)], 1),
        turn(vec![Cond::EqualN(EGO_DIR_VAR, 5)], 2),
        turn(vec![Cond::EqualN(EGO_DIR_VAR, 1)], 3),
    ];
    // A scripted walk keeps the loop it started with.
    let mut when = vec![after(0)];
    if uses.walks {
        when.push(Cond::Not(Box::new(Cond::IsSet(walk::WALK_FLAG))));
    }
    if uses.plays {
        when.push(Cond::Not(Box::new(play::locked())));
    }
    if turned == all.len() {
        let when = if when.len() == 1 {
            when.remove(0)
        } else {
            Cond::All(when)
        };
        return vec![Instr::If(when, choose)];
    }
    when.push(Cond::GreaterN(scratch, 4));
    // `ego` can also have views the interpreter turns, or that never turn.
    vec![
        Instr::NumberOfLoops(EGO, scratch),
        Instr::If(Cond::All(when), choose),
    ]
}

/// The views `ego` can have that walk from cel 1, with `walk_from = 1`,
/// so that their standing cel is not part of the walk.
struct Walks {
    /// Each such view's number, and whether it turns between loops with
    /// different numbers of cels.
    views: Vec<(u8, bool)>,
    /// Whether every view `ego` can have is one.
    all: bool,
    /// Whether something starts `ego`'s walk again (see
    /// [`code::restarts_walk`]).
    restarts: bool,
}

impl Walks {
    fn new(game: &Game, views: &[Option<view::Checked>], numbers: &[Option<u8>]) -> Self {
        let all = ego_views(game);
        let walks: Vec<(u8, bool)> = all
            .iter()
            .filter(|&&view| game.views[view].walk_from == 1)
            // An invalid view has been reported.
            .filter_map(|&view| Some((numbers[view]?, views[view]?.turns_unevenly)))
            .collect();
        Walks {
            all: walks.len() == all.len(),
            restarts: code::restarts_walk(game),
            views: walks,
        }
    }

    /// Keeps the standing cel out of the walk.
    ///
    /// The interpreter advances `ego`'s cel after the logics have run, and
    /// goes from a loop's last cel to cel 0 (`Animate` and `AdvanceCel` in
    /// Sierra's `ANIMATE.C` and `ADVANCEL.C`). So when `ego` shows the last
    /// cel, this sets cel 0 first, which the interpreter advances to cel 1
    /// before drawing it. A loop of one cel stays at cel 0.
    ///
    /// The interpreter turns `ego` between the two, keeping its cel if the
    /// new loop has it. That cel may be the last of the new loop, and
    /// advance to cel 0, if the loops' lengths differ. So a view with such
    /// loops starts the walk again, by setting cel 0, when `ego`'s direction
    /// changes, in the first cycle in a room, which may have given it the
    /// view, and after `ego.set_view` or the release of a loop, which set
    /// [`RESTART_WALK_FLAG`] rather than showing the standing cel while its
    /// handler still runs.
    ///
    /// This must be the last thing the main logic does before [`remember`]:
    /// a command's handler may change `ego`'s view, and one that draws an
    /// object draws `ego` too, with the cel it then has. The variables
    /// `remember` sets are used until then.
    ///
    /// While `ego`'s loop is locked, its cels are left alone.
    fn code(&self, uses: code::EgoUses) -> Vec<Instr> {
        let restart = || vec![Instr::SetCel(EGO, STANDING_CEL)];
        let not = |cond| Cond::Not(Box::new(cond));
        let (cel, last) = (LAST_X_VAR, LAST_Y_VAR);
        let wrap = |uneven: bool| {
            let mut code = vec![
                Instr::CurrentCel(EGO, cel),
                Instr::LastCel(EGO, last),
                Instr::If(Cond::EqualV(cel, last), restart()),
            ];
            if uneven {
                code.extend([
                    Instr::If(not(Cond::EqualV(EGO_DIR_VAR, LAST_DIR_VAR)), restart()),
                    Instr::If(Cond::IsSet(NEW_ROOM_FLAG), restart()),
                ]);
            }
            code
        };
        let uneven = self.views.iter().any(|&(_, uneven)| uneven);
        let body = if self.views.is_empty() {
            return Vec::new();
        } else if self.all && (self.views.len() == 1 || !uneven) {
            wrap(uneven)
        } else {
            self.views
                .iter()
                .map(|&(view, uneven)| Instr::If(Cond::EqualN(EGO_VIEW_VAR, view), wrap(uneven)))
                .collect()
        };
        let walking = play::unless_locked(uses, not(Cond::IsSet(STILL_FLAG)));
        let mut code = vec![Instr::If(walking, body)];
        if self.restarts {
            // A standing `ego` shows this cel already.
            code.push(Instr::If(
                Cond::IsSet(RESTART_WALK_FLAG),
                vec![
                    Instr::Reset(RESTART_WALK_FLAG),
                    Instr::SetCel(EGO, STANDING_CEL),
                ],
            ));
        }
        code
    }

    /// For each of the game's views, numbered by `numbers`, that is one,
    /// whether `ego.set_view` starts the walk again.
    fn by_view(&self, numbers: &[Option<u8>]) -> Vec<Option<bool>> {
        let uneven = |number| self.views.iter().find(|&&(view, _)| view == number);
        numbers
            .iter()
            .map(|number| number.and_then(uneven).map(|&(_, uneven)| uneven))
            .collect()
    }
}

/// Warnings about features of `game` that its views keep from working well
/// on AGI, with `views` as for [`lower`].
///
/// The interpreter tests the whole width of `ego`'s bottom row, using the
/// cel being shown, against block lines and the screen edges, so if the
/// cels of a loop `ego` walks with differ in width, `ego` can be stopped or
/// moved back depending on which cel is showing. Only the walking loops are
/// considered (see [`view::walking_loops`]), as other loops may hold
/// animations of any size.
///
/// Loop 0 is shown whenever `ego` walks right. If its cels differ in width,
/// `ego` may never reach the right edge: when a wider cel would cross it,
/// `SetCel` in Sierra's `VIEW.C` moves `ego` back and stops it moving that
/// cycle, so `MoveObjs` does not find it at the edge. Whether [`standing`]
/// then lets it reach the edge depends on the order of the cels, so an
/// `east` exit may never be taken. This is warned about at the exit too.
pub fn warnings(game: &Game, views: &[Option<view::Checked>]) -> Vec<Diagnostic> {
    // Every view `ego` can have: its declared view, reported at its `view`
    // property, and each one `ego.set_view` gives it, reported where it is
    // first named.
    let given = game
        .ego_views
        .iter()
        .filter(|&&(view, _)| Some(view) != game.ego_view)
        .map(|&(view, span)| (view, Some(span), false));
    let declared = game.ego_view.map(|view| (view, game.ego_view_span, true));
    let mut diagnostics = verbs::warnings(game);
    // The views whose loop 0, shown as `ego` walks right, has cels of
    // different widths: how each is described, its widths and where `ego`
    // is given it, if it is not `ego`'s own.
    let mut uneven_right = Vec::new();
    for (index, span, is_declared) in declared.into_iter().chain(given) {
        let Some(view) = views[index] else { continue };
        diagnostics.extend(uneven_walking(view, span));
        let (narrowest, widest) = view.walking_widths[0].expect("loop 0 is a walking loop");
        if narrowest != widest {
            let whose = if is_declared {
                "`ego`'s view,".to_string()
            } else {
                format!(
                    "view `{}`, given to `ego` by `ego.set_view`,",
                    game.views[index].name
                )
            };
            uneven_right.push((whose, narrowest, widest, span.filter(|_| !is_declared)));
        }
    }
    let east = game
        .rooms
        .iter()
        .flat_map(|room| &room.exits)
        .find(|exit| exit.direction == Direction::East);
    if let Some(exit) = east
        && !uneven_right.is_empty()
    {
        let mut warning = Diagnostic::warning(
            "`ego` may be unable to walk off the right edge of the screen on AGI",
        )
        .with_span(exit.span)
        .with_label("so this exit may never be taken");
        for (whose, narrowest, widest, given_at) in uneven_right {
            warning = warning.with_note(format!(
                "the cels of loop 0 of {whose} which the interpreter shows as `ego` walks \
                 right, are from {narrowest} to {widest} pixels wide"
            ));
            if let Some(span) = given_at {
                warning = warning.with_note_at(span, "`ego` is given the view here");
            }
        }
        diagnostics.push(
            warning
                .with_note(
                    "when a wider cel would cross the right edge, the interpreter moves `ego` \
                     back instead; whether `ego` still reaches the edge depends on the order \
                     of the cels",
                )
                .with_note("give every cel of loop 0 the same width")
                .with_note("this applies to every `east` exit in the game"),
        );
    }
    diagnostics
}

/// The warning about a view `ego` walks with whose walking loops have cels
/// of different widths, if they do, reported at `span`.
fn uneven_walking(view: view::Checked, span: Option<Span>) -> Option<Diagnostic> {
    let walking = view.walking_widths.iter().flatten().count();
    let directions: &[&str] = match walking {
        4 => &["right", "left", "down", "up"],
        2 => &["right", "left"],
        _ => &[],
    };
    let uneven: Vec<String> = view
        .walking_widths
        .iter()
        .enumerate()
        .filter_map(|(lp, widths)| match *widths {
            Some((narrowest, widest)) if narrowest != widest => Some(match directions.get(lp) {
                Some(direction) => format!(
                    "the cels of loop {lp}, shown as `ego` walks {direction}, are from \
                     {narrowest} to {widest} pixels wide"
                ),
                None => format!(
                    "the cels of loop {lp}, shown as `ego` walks, are from {narrowest} to \
                     {widest} pixels wide"
                ),
            }),
            _ => None,
        })
        .collect();
    if !uneven.is_empty() {
        let mut warning = Diagnostic::warning(
            "`ego` walks with cels of different widths, which can stop it near obstacles on AGI",
        );
        if let Some(span) = span {
            warning = warning.with_span(span);
        }
        for note in uneven {
            warning = warning.with_note(note);
        }
        return Some(
            warning
                .with_note(
                    "the interpreter tests the whole width of `ego`'s bottom row against block \
                     lines and the screen edges, using the cel shown, so how close `ego` can \
                     come to an obstacle on its right changes as the cels cycle",
                )
                .with_note("give every cel of a walking loop the same width"),
        );
    }
    None
}

/// AGI's integers: the interpreter's unsigned 8-bit variables.
const LIMITS: fold::Limits = fold::Limits {
    max: 255,
    target: "AGI",
    ego_loops: None,
    unattached_ego_loops: None,
};

/// A handler for an unmanaged object: its index, and the body.
type ObjectHandler = (usize, Vec<Stmt>);

/// The handlers of an event of unmanaged object `object`, as [`endings`].
fn object_handlers<'a>(
    object: usize,
    chain: &[usize],
    folded: &'a fold::Folded,
    of_room: &'a [ObjectHandler],
    of_area: fn(&fold::FoldedArea) -> &[ObjectHandler],
) -> Vec<(Option<usize>, &'a [Stmt])> {
    chain
        .iter()
        .flat_map(|&area| {
            let handlers = of_area(&folded.areas[area]).iter();
            handlers.map(move |handler| (Some(area), handler))
        })
        .chain(of_room.iter().map(|handler| (None, handler)))
        .filter(|(_, (of, _))| *of == object)
        .map(|(area, (_, body))| (area, body.as_slice()))
        .collect()
}

/// The handlers of an event that the areas in `chain`, outermost first, and
/// then a room run: each with its area, or `None` for the room.
fn endings<'a>(
    chain: &[usize],
    folded: &'a fold::Folded,
    of_room: &'a [Vec<Stmt>],
    of_area: fn(&fold::FoldedArea) -> &[Vec<Stmt>],
) -> Vec<(Option<usize>, &'a [Stmt])> {
    let mut endings = Vec::new();
    for &area in chain {
        let bodies = of_area(&folded.areas[area]).iter();
        endings.extend(bodies.map(|body| (Some(area), body.as_slice())));
    }
    endings.extend(of_room.iter().map(|body| (None, body.as_slice())));
    endings
}

/// Lowers a game to encoded resources. Pictures and views are validated
/// separately, and may be invalid: `views` holds what was found checking
/// each of `game.views`, or `None` for an invalid one, whose error has been
/// reported. Checks that depend on an invalid view are skipped.
pub fn lower(game: &Game, views: &[Option<view::Checked>]) -> Result<Resources, Vec<Diagnostic>> {
    let mut combined = Vec::new();
    lower_game(game, views, &mut combined).map_err(|mut diagnostics| {
        crate::diagnostic::show_values(&mut diagnostics, &game.given, &combined);
        diagnostics
    })
}

/// The same, with errors about properties' values where they are used.
/// `combined` is set to [`fold::Folded::combined`], which they need.
fn lower_game(
    game: &Game,
    views: &[Option<view::Checked>],
    combined: &mut Vec<Vec<u32>>,
) -> Result<Resources, Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let used_views: Vec<&crate::game::Resource> =
        game.views.iter().filter(|view| view.used).collect();
    if let Some(extra) = used_views.get(MAX_VIEWS) {
        diagnostics.push(
            Diagnostic::error("too many views for AGI")
                .with_span(extra.path_span)
                .with_note(format!(
                    "this is view {} of the {} the game uses, in declaration order",
                    MAX_VIEWS + 1,
                    used_views.len()
                ))
                .with_note(format!(
                    "AGI numbers views from 0 to {}, so a game can use at most {MAX_VIEWS}",
                    MAX_VIEWS - 1
                )),
        );
        return Err(diagnostics);
    }
    if game.rooms.len() > MAX_LOGIC {
        let extra = &game.rooms[MAX_LOGIC];
        diagnostics.push(
            Diagnostic::error("too many rooms for AGI")
                .with_span(extra.span)
                .with_note(format!("AGI supports at most {MAX_LOGIC} rooms")),
        );
        return Err(diagnostics);
    }
    let errors = verbs::check_limits(game);
    if !errors.is_empty() {
        diagnostics.extend(errors);
        return Err(diagnostics);
    }
    // Unmanaged objects and managed objects with views are animated
    // objects, numbered together in the order of their first declarations,
    // which their spans' offsets follow, whichever file they are in.
    let mut drawn: Vec<(Span, Drawn)> = game
        .objects
        .iter()
        .enumerate()
        .map(|(index, object)| (object.span, Drawn::Unmanaged(index)))
        .chain(
            game.managed
                .iter()
                .enumerate()
                .filter(|(_, object)| object.view.is_some())
                .map(|(index, object)| (object.span, Drawn::Managed(index))),
        )
        .collect();
    drawn.sort_by_key(|(span, _)| span.start);
    if let Some(&(span, _)) = drawn.get(MAX_OBJECTS) {
        diagnostics.push(
            Diagnostic::error("too many objects for AGI")
                .with_span(span)
                .with_note(format!(
                    "Questive's AGI games have 16 animated objects, and `ego` is one of them, \
                     so there can be at most {MAX_OBJECTS} other objects that are drawn: \
                     unmanaged objects, and managed objects with a `view`"
                ))
                .with_note("this is a limit of the AGI backend, not of the language"),
        );
        return Err(diagnostics);
    }
    if let Some(error) = item_limits(game) {
        diagnostics.push(error);
        return Err(diagnostics);
    }
    // The keys the game handles, which are mapped once, when a new game
    // starts. The standard controls' keys cannot be handled.
    let mut handled_keys = BTreeSet::new();
    let key_handlers = game
        .areas
        .iter()
        .flat_map(|area| &area.on_key)
        .chain(game.rooms.iter().flat_map(|room| &room.on_key));
    for handler in key_handlers {
        match standard_key(handler.key) {
            Some(what) => diagnostics.push(
                Diagnostic::error(format!("`{}` cannot be handled on AGI", handler.key.name()))
                    .with_span(handler.span)
                    .with_note(format!(
                        "{} {what}: the standard controls use F5, F7 and F9",
                        handler.key.name()
                    ))
                    .with_note("on AGI, a game can handle F1 to F4, F6, F8 and F10"),
            ),
            None => {
                handled_keys.insert(handler.key);
            }
        }
        let mut pictures = Vec::new();
        picture_spans(&handler.body, &mut Vec::new(), &mut pictures);
        diagnostics.extend(pictures.into_iter().map(|(span, calls)| {
            let error = Diagnostic::error("`on key` cannot change the picture on AGI")
                .with_span(span)
                .with_note(
                    "the interpreter records every picture change in a buffer of 50 entries \
                     until the player leaves the room, and stops the game when it is full; a \
                     key can be pressed any number of times in one visit",
                )
                .with_note(
                    "a game that steps through backgrounds can give each one a room of its own",
                );
            code::called(error, &calls)
        }));
    }
    let (areas, rooms) = (&game.areas, &game.rooms);
    let in_areas = areas.iter().flat_map(|area| &area.on_command);
    for handler in in_areas.chain(rooms.iter().flat_map(|room| &room.on_command)) {
        let mut pictures = Vec::new();
        picture_spans(&handler.body, &mut Vec::new(), &mut pictures);
        let what = "a room's or an area's handler for a command";
        diagnostics.extend(
            pictures
                .into_iter()
                .map(|(span, calls)| code::called(code::command_picture(what, span), &calls)),
        );
    }
    let walk_ends = areas
        .iter()
        .flat_map(|area| &area.on_walk_end)
        .chain(rooms.iter().flat_map(|room| &room.on_walk_end))
        .chain(
            areas
                .iter()
                .map(|area| &area.on_object_walk_end)
                .chain(rooms.iter().map(|room| &room.on_object_walk_end))
                .flatten()
                .map(|(_, body)| body),
        );
    let play_ends = areas
        .iter()
        .flat_map(|area| &area.on_play_end)
        .chain(rooms.iter().flat_map(|room| &room.on_play_end));
    let ends = walk_ends
        .map(|body| ("walk", body))
        .chain(play_ends.map(|body| ("play", body)));
    let touches = areas
        .iter()
        .flat_map(|area| &area.on_touch)
        .chain(rooms.iter().flat_map(|room| &room.on_touch));
    let ends = ends
        .map(|(what, body)| {
            let any = format!("any number of {what}s can end in one visit");
            (format!("{what}_end"), any, body)
        })
        .chain(touches.map(|(_, body)| {
            let any = "`ego` can touch an object any number of times in one visit";
            ("touch".to_string(), any.to_string(), body)
        }));
    for (event, any, body) in ends {
        let mut pictures = Vec::new();
        picture_spans(body, &mut Vec::new(), &mut pictures);
        diagnostics.extend(pictures.into_iter().map(|(span, calls)| {
            let error = Diagnostic::error(format!("`on {event}` cannot change the picture on AGI"))
                .with_span(span)
                .with_note(format!(
                    "the interpreter records every picture change in a buffer of 50 entries \
                     until the player leaves the room, and stops the game when it is full; {any}"
                ))
                .with_note(
                    "a game that steps through backgrounds can give each one a room of its own",
                );
            code::called(error, &calls)
        }));
    }
    // Values are checked before storage is allocated, which needs to know
    // which `let` bindings have known values.
    let possible = ego_views(game);
    let mut unattached = possible.clone();
    for code in &game.unattached {
        given_views(&code.body, &mut unattached);
    }
    // Unknown if a view is invalid, which has been reported, or is one that
    // each object gives a trait.
    let most_loops = |of: &BTreeSet<usize>| {
        of.iter()
            .map(|&view| Some(u32::from(views.get(view)?.as_ref()?.loops)))
            .collect::<Option<Vec<_>>>()
            .and_then(|loops| loops.into_iter().max())
    };
    let limits = fold::Limits {
        ego_loops: most_loops(&possible),
        unattached_ego_loops: most_loops(&unattached),
        ..LIMITS
    };
    let storage = fold::fold(game, limits).and_then(|folded| {
        combined.clone_from(&folded.combined);
        let storage = code::allocate(game, &folded)?;
        Ok((folded, storage))
    });
    let (folded, storage) = match storage {
        Ok(result) => result,
        Err(errors) => {
            diagnostics.extend(errors);
            return Err(diagnostics);
        }
    };

    let uses = code::EgoUses::new(game);
    for area in &folded.areas {
        check_shows(&area.on_enter, game, views, uses, &mut diagnostics);
        check_shows(&area.on_exit, game, views, uses, &mut diagnostics);
        for stmts in area.repeated() {
            check_shows(stmts, game, views, uses, &mut diagnostics);
        }
    }
    for room in &folded.rooms {
        check_shows(&room.on_enter, game, views, uses, &mut diagnostics);
        for stmts in room.repeated() {
            check_shows(stmts, game, views, uses, &mut diagnostics);
        }
    }
    for stmts in live_handlers(game, &folded) {
        check_shows(stmts, game, views, uses, &mut diagnostics);
    }
    // What nothing runs could not run either.
    let mut unattached = Vec::new();
    for stmts in &folded.unattached {
        check_shows(stmts, game, views, uses, &mut diagnostics);
        code::check_messages(stmts, &mut unattached);
    }
    // Each copy of a method has the same errors.
    crate::diagnostic::dedupe_values(&mut diagnostics);

    // The views used, by `ego` or another object, numbered in declaration
    // order. There are at most 16.
    let mut view_data = Vec::new();
    let view_numbers: Vec<Option<u8>> = game
        .views
        .iter()
        .map(|view| {
            view.used.then(|| {
                view_data.push(view.data.clone());
                u8::try_from(view_data.len() - 1).expect("object count checked")
            })
        })
        .collect();

    let turning = turning(game, views, uses);
    let walks = Walks::new(game, views, &view_numbers);
    let walks_by_view = walks.by_view(&view_numbers);
    let ego_loops: Vec<(u8, u8)> = ego_views(game)
        .iter()
        // An invalid view has been reported.
        .filter_map(|&view| Some((view_numbers[view]?, views[view]?.loops)))
        .collect();

    // How wide `ego` is in each view it can have.
    let body = |view: Option<view::Checked>| {
        view.map(|view| Body {
            width: view.first_cel.0,
            widest: view.widest.pixels,
        })
    };
    let bodies: Vec<(u8, Body)> = ego_views(game)
        .iter()
        .filter_map(|&view| Some((view_numbers[view]?, body(views[view])?)))
        .collect();

    // `ego`'s view number and starting position, if it is drawn. A starting
    // position is checked even without a view.
    let first_cel = game
        .ego_view
        .and_then(|index| views[index])
        .map(|view| view.first_cel);
    let position = game.ego_position.as_ref().and_then(|position| {
        start_position(game, views, position, first_cel)
            .map_err(|errors| diagnostics.extend(errors))
            .ok()
    });
    let ego = match (first_cel, position) {
        (Some(_), Some((x, y))) => game
            .ego_view
            .and_then(|index| view_numbers[index])
            .map(|view| (view, x, y)),
        _ => None,
    };

    let room_numbers = room_numbers(game);
    let start = room_numbers[game.start_room];
    let items = items(game, &room_numbers, &mut diagnostics);
    let vocabulary = Vocabulary::new(game, &mut diagnostics);
    let animated = animated(game, &folded, views, &drawn, &storage);
    check_placed_positions(game, views, &mut diagnostics);
    let mut new_game = vec![
        Instr::Set(STARTED_FLAG),
        Instr::AssignN(SPEED_VAR, NORMAL_SPEED),
    ];
    // A game with a vocabulary has commands: it turns input on, and Tab shows the
    // inventory.
    let commands = !vocabulary.words.is_empty();
    let mut keys: Vec<Instr> = KEYS
        .iter()
        .map(|&((ascii, scan), controller, _)| Instr::SetKey(ascii, scan, controller))
        .collect();
    if commands {
        keys.push(Instr::SetKey(TAB_KEY.0, TAB_KEY.1, INVENTORY_CONTROLLER));
    }
    keys.extend(
        handled_keys
            .iter()
            .map(|&key| Instr::SetKey(0, key_scan(key), key_controller(key))),
    );
    new_game.push(Instr::If(
        Cond::Not(Box::new(Cond::IsSet(RESTART_FLAG))),
        keys,
    ));
    if commands {
        new_game.push(Instr::AcceptInput);
    }
    if game.ego_view.is_some() {
        new_game.push(Instr::Set(PLACE_EGO_FLAG));
    }
    // A game that changes `ego`'s view keeps it in a variable, which starts
    // as the declared view, as restarting does.
    let ego_given = code::changes_ego_view(game);
    let places_ego = code::places_ego(game);
    if let (true, Some((view, _, _))) = (ego_given, ego) {
        new_game.push(Instr::AssignN(EGO_VIEW_VAR, view));
    }
    if uses.facing {
        // `ego` starts with loop 0, which faces right.
        let east = code::direction(Direction::East);
        new_game.push(Instr::AssignN(code::FACING_VAR, east));
    }
    let arrival = |room: Option<usize>| code::Arrival {
        // Without a valid position, no code is output.
        start: ego.map_or((0, 0), |(_, x, y)| (x, y)),
        starts: room == Some(game.start_room),
        placed: places_ego,
    };
    // Every object's declared position, which restarting also restores.
    for (object, placed) in game.managed.iter().zip(&animated.placed) {
        // A position out of range has been reported.
        let value = |coordinate: &Coordinate| u8::try_from(coordinate.value()?).ok();
        if let (Some(placed), Some(position)) = (placed, &object.position)
            && let (Some(x), Some(y)) = (value(&position.x), value(&position.y))
        {
            new_game.extend([Instr::AssignN(placed.x, x), Instr::AssignN(placed.y, y)]);
        }
    }
    let mut main_messages = Messages::default();
    Code::new(&storage, None, &mut main_messages, &mut diagnostics)
        .with_rooms(&room_numbers)
        .with_ego_loops(&ego_loops)
        .with_arrival(arrival(None))
        .initialize(&folded.globals, &mut new_game);
    new_game.push(Instr::NewRoom(start));
    let mut main = vec![Instr::If(
        Cond::Not(Box::new(Cond::IsSet(STARTED_FLAG))),
        new_game,
    )];
    for (_, controller, command) in KEYS {
        main.push(Instr::If(Cond::Controller(controller), vec![command]));
    }
    if commands {
        main.push(Instr::If(
            Cond::Controller(INVENTORY_CONTROLLER),
            vec![Instr::Status],
        ));
    }
    // The code after the commands uses the variables `remember` sets, and so
    // do commands' handlers that release `ego`'s loop.
    let remembers_last = !walks.views.is_empty() || !turning.is_empty() || uses.plays;
    main.extend(uses.each_cycle(walks.restarts));
    // The objects that walk, in declaration order.
    let patrols: Vec<(usize, patrol::Patrol)> = (0..game.objects.len())
        .filter_map(|object| Some((object, storage.patrol(&animated, object)?)))
        .collect();
    main.extend(patrol::each_cycle(&patrols));
    if let Some(typed) = &storage.typed {
        main.extend(typed.find(game, &vocabulary));
    }
    main.push(Instr::CallV(ROOM_VAR));
    if ego.is_some() {
        main.extend(standing(uses));
        if !remembers_last {
            main.extend(remember());
        }
    }
    // The unmanaged objects objects' handlers show, which every room sets
    // up, as the handlers run in any room.
    let mut commands_shown = BTreeSet::new();
    if commands {
        let mut add = |text: &str| {
            main_messages
                .number(text.as_bytes().to_vec())
                .expect("the main logic has few messages")
        };
        let messages = Responses {
            taken: add(TAKEN),
            dropped: add(DROPPED),
            already_have: add(ALREADY_HAVE),
            not_here: add(NOT_HERE),
            cannot_take: add(CANNOT_TAKE),
            not_carrying: add(NOT_CARRYING),
            unknown_word: add(UNKNOWN_WORD),
            not_understood: add(NOT_UNDERSTOOD),
        };
        let mut code = Code::new(&storage, None, &mut main_messages, &mut diagnostics)
            .for_commands()
            .with_rooms(&room_numbers)
            .with_views(&view_numbers)
            .with_walks(&walks_by_view, walks.restarts)
            .with_ego_loops(&ego_loops)
            .with_animated(&animated);
        let commands = Commands {
            game,
            folded: &folded,
            messages,
            ego_drawn: ego.is_some(),
            animated: &animated,
        };
        match &storage.typed {
            Some(typed) => main.extend(commands.run(typed, &mut code)),
            None => main.push(commands.block(&mut code)),
        }
        commands_shown = code.shown().clone();
    }
    if ego.is_some() && remembers_last {
        main.extend(turning);
        main.extend(walks.code(uses));
        main.extend(remember());
    }
    main.push(Instr::Return);
    // The main logic is small: at most a few messages, a few dozen
    // instructions for each global binding, and about 60 bytes of commands
    // for each of at most 255 objects with words.
    let main = logic::encode(&main).and_then(|code| logic::resource(&code, &main_messages.0));
    let mut logics = Vec::new();
    match main {
        Ok(main) => logics.push(main),
        Err(_) => diagnostics.push(
            Diagnostic::error("the main logic is too large for AGI").with_note(
                "it initializes the global bindings, matches what the player types, and runs \
                 the built-in commands, every object's handlers for commands and every \
                 verb's `default`, and is limited to 64 KiB",
            ),
        ),
    }

    // Pictures are numbered from 0, and AGI has numbers up to 255. A
    // picture beyond them has no number, and is reported below, with the
    // black picture, once it is known whether that is needed.
    let mut pictures = Vec::new();
    let mut too_many = None;
    let numbers: Vec<Option<u8>> = game
        .pictures
        .iter()
        .map(|picture| {
            if !picture.used {
                return None;
            }
            let number = u8::try_from(pictures.len()).ok();
            match number {
                Some(_) => pictures.push(picture.data.clone()),
                None => {
                    too_many.get_or_insert(picture.path_span);
                }
            }
            number
        })
        .collect();
    // `new.room` leaves the picture buffer as it is, with the last room's
    // picture and `ego` drawn into it: Sierra's `NewRoom` forgets the
    // background `ego` was drawn over rather than restoring it. So if any
    // room has a picture, `ego` is drawn or an object may be shown or
    // placed, the rooms without a picture draw a black one, which clears the
    // buffer and lets objects be seen (see `show.pic` below). It comes after
    // the imported pictures. At least one room has no imported picture, so it
    // has a number.
    let has_picture = |picture: bool| {
        game.rooms
            .iter()
            .any(|room| room.picture.is_some() == picture)
    };
    let shows = folded
        .rooms
        .iter()
        .any(|room| has_show(&room.on_enter) || room.repeated().any(has_show))
        || !commands_shown.is_empty()
        || folded.areas.iter().any(|area| {
            has_show(&area.on_enter) || has_show(&area.on_exit) || area.repeated().any(has_show)
        });

    // The rooms in each area, and the areas nested in it, are numbered
    // together, so their numbers are a range: the first and last room's.
    // An area without rooms is never entered.
    let mut area_rooms: Vec<Option<(u8, u8)>> = vec![None; game.areas.len()];
    for &index in &order(&room_numbers) {
        let number = room_numbers[index];
        for area in game.chain(game.rooms[index].area) {
            let range = area_rooms[area].get_or_insert((number, number));
            if range.1 != number {
                debug_assert_eq!(range.1 + 1, number, "an area's rooms are consecutive");
                range.1 = number;
            }
        }
    }
    // A managed object with a view is drawn in every room it can be in.
    let places = animated
        .placed
        .iter()
        .flatten()
        .any(|placed| placed.rooms.contains(&true));
    let needs_black =
        (!pictures.is_empty() || too_many.is_some() || ego.is_some() || shows || places)
            && has_picture(false);
    let black = if needs_black {
        let number = u8::try_from(pictures.len()).ok();
        if number.is_some() {
            pictures.push(BLACK_PICTURE.to_vec());
        } else {
            // The last picture with a number is where there is no room
            // for the black picture.
            let last = game.pictures.iter().rev().find(|picture| picture.used);
            too_many.get_or_insert(last.expect("256 pictures used").path_span);
        }
        number
    } else {
        None
    };
    if let Some(span) = too_many {
        diagnostics.push(
            Diagnostic::error("too many pictures for AGI")
                .with_span(span)
                .with_note(format!(
                    "AGI numbers pictures from 0 to {}, and this game uses more{}",
                    u8::MAX,
                    if needs_black {
                        ", counting the black picture `qvc` adds for the rooms that do not \
                         declare one"
                    } else {
                        ""
                    }
                ))
                .with_note("pictures nothing declares or assigns are not counted"),
        );
        return Err(diagnostics);
    }

    // The rooms the objects' handlers can move `ego` to, which every
    // room's logic can leave for.
    let mut commanded = BTreeSet::new();
    for stmts in live_handlers(game, &folded) {
        code::ego_moves(stmts, &mut |target, _| {
            commanded.insert(target);
        });
    }

    // Logics are made in the order of their numbers.
    for index in order(&room_numbers) {
        let (room, folded_room) = (&game.rooms[index], &folded.rooms[index]);
        let mut messages = Messages::default();
        let chain = game.chain(room.area);
        let mut prepare = Vec::new();
        let mut handler = Vec::new();
        let mut exits = Vec::new();
        let mut ends = Vec::new();
        let mut touches = Vec::new();
        let mut contact = Vec::new();
        let mut keys = Vec::new();
        let mut commands_here = Vec::new();
        let mut commanded_moves = Vec::new();
        let shown = {
            let mut code = Code::new(&storage, Some(index), &mut messages, &mut diagnostics)
                .with_pictures(&numbers)
                .with_views(&view_numbers)
                .with_walks(&walks_by_view, walks.restarts)
                .with_ego_loops(&ego_loops)
                .with_rooms(&room_numbers)
                .with_animated(&animated)
                .with_arrival(arrival(Some(index)))
                .with_world(game, &folded);
            // Each area the room is in is newly entered unless the previous
            // room was in it too. Every newly entered area initializes its
            // bindings, outermost first, and the room's `on draw` chooses
            // its picture, before the room is shown. Then each newly
            // entered area runs its `on enter`, outermost first, and the
            // room initializes its bindings and runs its `on enter`.
            for initializing in [true, false] {
                for &area in &chain {
                    let (first, last) = area_rooms[area].expect("an area with a room");
                    let folded_area = &folded.areas[area];
                    code.unless_in(
                        PREVIOUS_ROOM_VAR,
                        first..=last,
                        |code, out| {
                            if initializing {
                                code.initialize_area(area, &folded_area.bindings, out);
                            } else {
                                code.area_handler(area, &folded_area.on_enter, out);
                            }
                        },
                        game.areas[area].span,
                        if initializing {
                            &mut prepare
                        } else {
                            &mut handler
                        },
                    );
                }
                if initializing {
                    code.draw(&folded_room.on_draw, &mut prepare);
                }
            }
            code.initialize(&folded_room.bindings, &mut handler);
            code.stmts(&folded_room.on_enter, &mut handler);
            // Walking off an edge with an exit leaves the areas the exit's
            // room is not in, innermost first, running their `on exit`
            // while this room is still shown, then goes to the room.
            // `new.room` puts `ego` at the opposite edge.
            for exit in &room.exits {
                let edge = match exit.direction {
                    Direction::North => 1,
                    Direction::East => 2,
                    Direction::South => 3,
                    Direction::West => 4,
                };
                let mut body = Vec::new();
                code.leave(exit.room, &mut body);
                body.push(Instr::NewRoom(room_numbers[exit.room]));
                exits.push(Instr::If(Cond::EqualN(EGO_EDGE_VAR, edge), body));
            }
            // An object's handler that moves `ego` calls this logic again
            // with the destination, first thing, even in the cycle the room
            // is entered: it leaves for it as an `on key` move would.
            for &target in &commanded {
                let number = room_numbers[target];
                let mut body = vec![Instr::AssignN(DESTINATION_VAR, 0)];
                code.leave_for_command(target, &mut body);
                body.extend([Instr::AssignN(EGO_EDGE_VAR, 0), Instr::NewRoom(number)]);
                commanded_moves.push(Instr::If(Cond::EqualN(DESTINATION_VAR, number), body));
            }
            // A scripted walk or a play that has ended, which logic 0 has
            // found before calling this logic.
            let walks = endings(&chain, &folded, &folded_room.on_walk_end, |area| {
                &area.on_walk_end
            });
            code.walk_end(&walks, &mut ends);
            let plays = endings(&chain, &folded, &folded_room.on_play_end, |area| {
                &area.on_play_end
            });
            code.play_end(&plays, &mut ends);
            for &(object, _) in &patrols {
                let of_room = &folded_room.on_object_walk_end;
                let handlers = object_handlers(object, &chain, &folded, of_room, |area| {
                    &area.on_object_walk_end
                });
                code.object_walk_end(object, &handlers, &mut ends);
            }
            for object in 0..game.objects.len() {
                let of_room = &folded_room.on_touch;
                let handlers =
                    object_handlers(object, &chain, &folded, of_room, |area| &area.on_touch);
                let mut body = Vec::new();
                code.touch(&handlers, &mut body);
                if !body.is_empty() {
                    touches.push((object, body));
                }
            }
            // Each key the room or its areas handle, in ascending order:
            // the areas' handlers, outermost first, then the room's.
            let keys_here: BTreeSet<Key> = chain
                .iter()
                .flat_map(|&area| &game.areas[area].on_key)
                .chain(&room.on_key)
                .map(|handler| handler.key)
                .filter(|key| handled_keys.contains(key))
                .collect();
            for key in keys_here {
                let mut body = Vec::new();
                for &area in &chain {
                    let handlers = &game.areas[area].on_key;
                    if let Some(at) = handlers.iter().position(|handler| handler.key == key) {
                        code.key_handler(Some(area), &folded.areas[area].on_key[at], &mut body);
                    }
                }
                if let Some(at) = room.on_key.iter().position(|handler| handler.key == key) {
                    code.key_handler(None, &folded_room.on_key[at], &mut body);
                }
                if !body.is_empty() {
                    keys.push(Instr::If(Cond::Controller(key_controller(key)), body));
                }
            }
            if let Some(typed) = &storage.typed {
                RoomCommands {
                    game,
                    folded: &folded,
                    typed,
                    ego_drawn: ego.is_some(),
                    animated: &animated,
                }
                .run(index, &chain, &mut code, &mut commands_here);
            }
            let mut shown = code.shown().clone();
            shown.extend(&commands_shown);
            // Which objects have begun to touch `ego` is settled before any
            // handler of the cycle can move one. One that is never shown here
            // touches nothing.
            for (object, handlers) in touches {
                // An invalid view has been reported.
                let view = game.objects[object].view;
                let (Some(body), true) = (body(views[view]), shown.contains(&object)) else {
                    continue;
                };
                if bodies.is_empty() {
                    continue;
                }
                if let Some((toucher, found)) = code.contact(object, body, &bodies, room.span) {
                    handler.push(toucher.enter());
                    contact.extend(found);
                    ends.push(Instr::If(Cond::IsSet(toucher.begun), handlers));
                }
            }
            shown
        };

        let mut on_enter = Vec::new();
        let picture = match room.picture {
            Some(index) => Some(numbers[index].expect("a room's picture is used")),
            None => black,
        };
        // The declared picture, which `on draw` may replace before it is
        // drawn.
        if let Some(number) = picture {
            on_enter.push(Instr::AssignN(PICTURE_VAR, number));
        }
        on_enter.extend(prepare);
        if picture.is_some() {
            on_enter.extend([
                Instr::LoadPic(PICTURE_VAR),
                Instr::DrawPic(PICTURE_VAR),
                Instr::DiscardPic(PICTURE_VAR),
            ]);
        }
        if let Some((view, x, y)) = ego {
            // The view `ego` has, which may have been changed, or chosen by
            // `on draw`.
            let (load, set) = if ego_given {
                (
                    Instr::LoadViewV(EGO_VIEW_VAR),
                    Instr::SetViewV(EGO, EGO_VIEW_VAR),
                )
            } else {
                (Instr::LoadView(view), Instr::SetView(EGO, view))
            };
            on_enter.extend([
                Instr::AnimateObj(EGO),
                load,
                set,
                Instr::If(
                    Cond::IsSet(PLACE_EGO_FLAG),
                    vec![Instr::Reset(PLACE_EGO_FLAG), Instr::Position(EGO, x, y)],
                ),
            ]);
            // A move with a position, once its room's `on draw` has chosen
            // the view `ego` arrives with. The flag is cleared at once, so
            // that no later entry uses the position.
            if places_ego {
                on_enter.push(Instr::If(
                    Cond::IsSet(ARRIVAL_FLAG),
                    vec![
                        Instr::Reset(ARRIVAL_FLAG),
                        Instr::PositionV(EGO, ARRIVAL_X_VAR, ARRIVAL_Y_VAR),
                    ],
                ));
            }
            // A view `on draw` has chosen may not have the cel `ego` walks
            // in with.
            let mut chosen = Vec::new();
            set_view_calls(&folded_room.on_draw, &mut chosen);
            let chosen: BTreeSet<u8> = chosen
                .into_iter()
                .filter(|&(view, _)| walks_by_view[view].is_some())
                .filter_map(|(view, _)| view_numbers[view])
                .collect();
            on_enter.extend(chosen.into_iter().map(|view| {
                Instr::If(
                    Cond::EqualN(EGO_VIEW_VAR, view),
                    vec![code::show_step(EGO_X_VAR)],
                )
            }));
            on_enter.push(Instr::Draw(EGO));
        }
        // Every managed object that can be in the room is set up, so that
        // moving or dropping it here draws it at once, and the ones here
        // once `on draw` has run are drawn with `ego`, before the room is
        // shown. `v0` is the room the player is in.
        let placed_here: Vec<(usize, &code::Placed)> = animated
            .placed
            .iter()
            .enumerate()
            .filter_map(|(object, placed)| Some((object, placed.as_ref()?)))
            .filter(|(_, placed)| placed.rooms[index])
            .collect();
        for &(object, placed) in &placed_here {
            let view_index = game.managed[object]
                .view
                .expect("a placed object has a view");
            on_enter.extend(set_up(
                placed.number,
                view_index,
                false,
                &view_numbers,
                views,
            ));
            on_enter.push(Instr::If(
                Cond::ObjInRoom(code::item(object), 0),
                code::draw_placed(placed).to_vec(),
            ));
        }
        // The interpreter puts no object on the screen until `show.pic` has
        // shown the picture buffer (`picVisible` in Sierra's `PICTURE.C` and
        // `CMOBJSBR.ASM`). With `ego` drawn, or an object shown, every room
        // has a picture to show, if only the black one.
        if picture.is_some() {
            on_enter.push(Instr::ShowPic);
        }
        // Every object this logic may show, in an area's handler or the
        // room's, is set up first, so that `show` only has to place it, and
        // showing it again keeps its phase.
        for &object in &shown {
            let number = animated.unmanaged[object];
            on_enter.extend(set_up(
                number,
                game.objects[object].view,
                uses.walkers.has(object),
                &view_numbers,
                views,
            ));
            // The interpreter keeps its position from the last room.
            if uses.located.has(object) {
                on_enter.push(Instr::Position(number, 0, 0));
            }
        }
        on_enter.extend(handler);

        // The most a visit to the room can record in the script buffer:
        // the room's logic, its first picture, the views it loads, every
        // picture change its entry code can make, and those of the exit
        // handlers that run before the `new.room` that leaves it.
        // In a game that changes `ego`'s view, the views `ego` may be given
        // during the visit: by the room's handlers, its areas', which
        // include the `on exit` handlers that run before it is left, and
        // the objects', which run in any room.
        let mut view_set: BTreeSet<u8> = BTreeSet::new();
        let mut entry_view = 0;
        if ego_given {
            let mut given = BTreeSet::new();
            let handlers = [&folded_room.on_draw, &folded_room.on_enter]
                .into_iter()
                .map(Vec::as_slice)
                .chain(folded_room.repeated())
                .chain(chain.iter().flat_map(|&area| {
                    let area = &folded.areas[area];
                    [&area.on_enter, &area.on_exit]
                        .into_iter()
                        .map(Vec::as_slice)
                        .chain(area.repeated())
                }))
                .chain(live_handlers(game, &folded));
            for stmts in handlers {
                given_views(stmts, &mut given);
            }
            view_set.extend(
                given
                    .iter()
                    .map(|&view| view_numbers[view].expect("a view `ego` is given is used")),
            );
        } else {
            view_set.extend(ego.iter().map(|&(view, _, _)| view));
        }
        view_set.extend(shown.iter().map(|&object| {
            view_numbers[game.objects[object].view].expect("an object's view is used")
        }));
        view_set.extend(placed_here.iter().map(|&(object, _)| {
            let view = game.managed[object]
                .view
                .expect("a placed object has a view");
            view_numbers[view].expect("an object's view is used")
        }));
        let entering: usize = chain
            .iter()
            .map(|&area| picture_changes(&folded.areas[area].on_enter))
            .sum::<usize>()
            + picture_changes(&folded_room.on_enter);
        // The rooms it can be left for: through its exits, by its keys'
        // moves, and by the objects' handlers' moves.
        let mut targets: Vec<usize> = room.exits.iter().map(|exit| exit.room).collect();
        targets.extend(&commanded);
        for stmts in chain
            .iter()
            .flat_map(|&area| folded.areas[area].repeated())
            .chain(folded_room.repeated())
        {
            code::ego_moves(stmts, &mut |target, _| targets.push(target));
        }
        let leaving = targets
            .iter()
            .map(|&target| {
                let target = game.chain(game.rooms[target].area);
                let common = chain
                    .iter()
                    .zip(&target)
                    .take_while(|(a, b)| a == b)
                    .count();
                chain[common..]
                    .iter()
                    .map(|&area| picture_changes(&folded.areas[area].on_exit))
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        // The view `ego` enters with may be any it can have: it is one more
        // entry, unless they are all counted already.
        if ego_given {
            let all_counted = ego
                .iter()
                .map(|&(view, _, _)| view)
                .all(|view| view_set.contains(&view))
                && game.ego_views.iter().all(|&(view, _)| {
                    view_set.contains(&view_numbers[view].expect("a view `ego` is given is used"))
                });
            if !all_counted {
                entry_view = 1;
            }
        }
        let entries = entry_view
            + 1
            + if picture.is_some() {
                PICTURE_ENTRIES
            } else {
                0
            }
            + view_set.len()
            + PICTURE_ENTRIES * (entering + leaving);
        if entries > SCRIPT_SIZE {
            let changes = entering + leaving;
            let message = if changes > 0 {
                format!(
                    "room `{}` may change its picture too many times for AGI",
                    room.name
                )
            } else {
                format!("room `{}` may load too many views for AGI", room.name)
            };
            let views = if ego_given {
                format!(
                    "{} for the views it may load, including those `ego` may be given",
                    view_set.len() + entry_view
                )
            } else {
                format!("{} for its views", view_set.len())
            };
            diagnostics.push(
                Diagnostic::error(message)
                    .with_span(room.span)
                    .with_note(format!(
                        "the interpreter records every logic, view and picture a room loads, and \
                         every picture it draws or discards, in a buffer of {SCRIPT_SIZE} \
                         entries, and stops the game when it is full"
                    ))
                    .with_note(format!(
                        "a visit to this room may record {entries}: {PICTURE_ENTRIES} for each of \
                         the {changes} picture changes its handlers and its areas' handlers can \
                         make, and the rest for its logic, its first picture and its views: \
                         {views}"
                    )),
            );
        }

        let mut code = commanded_moves;
        code.push(Instr::If(Cond::IsSet(NEW_ROOM_FLAG), on_enter));
        code.extend(exits);
        code.extend(contact);
        code.extend(ends);
        code.extend(keys);
        code.extend(commands_here);
        code.push(Instr::Return);
        let resource = logic::encode(&code)
            .and_then(|code| logic::resource(&code, &messages.0))
            .map_err(|_| {
                Diagnostic::error(format!(
                    "room `{}` is too large for an AGI logic",
                    room.name
                ))
                .with_span(room.span)
                .with_note("an AGI logic resource is limited to 64 KiB")
            });
        match resource {
            Ok(resource) => logics.push(resource),
            Err(diagnostic) => diagnostics.push(diagnostic),
        }
    }
    // Those in code that runs too have been reported with it.
    crate::diagnostic::add_new(&mut diagnostics, unattached);

    if diagnostics.is_empty() {
        Ok(Resources {
            logics,
            pictures,
            views: view_data,
            items,
            words: vocabulary.words,
        })
    } else {
        Err(diagnostics)
    }
}

/// The message numbers of the built-in commands' responses in the main
/// logic.
struct Responses {
    taken: u8,
    dropped: u8,
    already_have: u8,
    not_here: u8,
    cannot_take: u8,
    not_carrying: u8,
    unknown_word: u8,
    not_understood: u8,
}

/// What commands do, in the main logic, which runs them after the room's
/// logic in a cycle in which the player typed a line.
struct Commands<'a> {
    game: &'a Game,
    folded: &'a fold::Folded,
    messages: Responses,
    ego_drawn: bool,
    animated: &'a code::Animated,
}

impl<'a> Commands<'a> {
    /// Taking the object with index `index`, which is not yet known to be
    /// in the room.
    fn take(&self, index: usize, code: &mut Code<'a>) -> Vec<Instr> {
        let item = code::item(index);
        let here = Cond::ObjInRoom(item, ROOM_VAR);
        let portable = self.game.managed[index].inventory_name.is_some();
        // The player cannot already have an object that is not portable.
        let mut take = Vec::new();
        if portable {
            take.push(Instr::If(
                Cond::Has(item),
                vec![Instr::Print(self.messages.already_have)],
            ));
        }
        let mut taking = vec![Instr::If(
            not(here.clone()),
            vec![Instr::Print(self.messages.not_here)],
        )];
        let mut taken = Vec::new();
        if portable {
            let mut action = vec![Instr::Get(item)];
            if let Some(placed) = &self.animated.placed[index] {
                action.push(Instr::Erase(placed.number));
            }
            action.push(Instr::Print(self.messages.taken));
            match &self.folded.managed[index].on_take {
                Some(stmts) => {
                    let action = code::Action::BuiltIn(action);
                    code.object_handler(index, stmts, action, &mut taken);
                }
                None => taken = action,
            }
        } else {
            taken.push(Instr::Print(self.messages.cannot_take));
        }
        taking.push(Instr::If(here, taken));
        if portable {
            take.push(Instr::If(not(Cond::Has(item)), taking));
        } else {
            take.extend(taking);
        }
        take
    }

    /// Dropping the object with index `index`, which may not be carried,
    /// into the room the player is in. An object with a view is drawn at
    /// `ego`'s feet, if `ego` is drawn. Every room has set it up on entry
    /// (see [`animated`]), so dropping it only positions and draws it, which
    /// keeps its phase and loads nothing.
    fn drop(&self, index: usize, code: &mut Code<'a>) -> Vec<Instr> {
        let item = code::item(index);
        let mut drop = vec![Instr::If(
            not(Cond::Has(item)),
            vec![Instr::Print(self.messages.not_carrying)],
        )];
        if self.game.managed[index].inventory_name.is_some() {
            let on_drop = &self.folded.managed[index].on_drop;
            let mut action = vec![Instr::Put(item, ROOM_VAR)];
            if let (Some(placed), true) = (&self.animated.placed[index], self.ego_drawn) {
                // A handler may have moved the object into the room, and
                // drawn it, before `default()`.
                if on_drop.is_some() {
                    action.push(Instr::Erase(placed.number));
                }
                action.push(Instr::GetPosn(EGO, placed.x, placed.y));
                action.extend(code::draw_placed(placed));
            }
            action.push(Instr::Print(self.messages.dropped));
            let mut dropped = Vec::new();
            match on_drop {
                Some(stmts) => {
                    let action = code::Action::BuiltIn(action);
                    code.object_handler(index, stmts, action, &mut dropped);
                }
                None => dropped = action,
            }
            drop.push(Instr::If(Cond::Has(item), dropped));
        }
        drop
    }

    /// The commands of a game that declares no verbs. Each object with words
    /// has `take` and `drop`, matched with `said()`, which marks the line
    /// matched, so a line matches one command at most. A line that matches
    /// none gets a response from the position of its first unknown word, if
    /// any.
    fn block(&self, code: &mut Code<'a>) -> Instr {
        let mut block = Vec::new();
        for (group, index) in (FIRST_OBJECT_GROUP..).zip(self.named()) {
            let take = self.take(index, code);
            block.push(Instr::If(Cond::Said(vec![TAKE_GROUP, group]), take));
            let drop = self.drop(index, code);
            block.push(Instr::If(Cond::Said(vec![DROP_GROUP, group]), drop));
        }
        block.push(Instr::If(
            Cond::Said(vec![INVENTORY_GROUP]),
            vec![Instr::Status],
        ));
        let unknown = Cond::GreaterN(UNKNOWN_WORD_VAR, 0);
        block.push(Instr::If(
            not(Cond::IsSet(SAID_FLAG)),
            vec![
                Instr::If(
                    unknown.clone(),
                    vec![Instr::Print(self.messages.unknown_word)],
                ),
                Instr::If(
                    not(unknown),
                    vec![Instr::Print(self.messages.not_understood)],
                ),
            ],
        ));
        Instr::If(Cond::IsSet(INPUT_FLAG), block)
    }

    /// The commands of a game with verbs, or with handlers for commands in
    /// rooms, once [`verbs`] has found what was typed.
    fn run(&self, typed: &verbs::Typed, code: &mut Code<'a>) -> Vec<Instr> {
        let when = |number, body| Instr::If(Cond::EqualN(typed.verb, number), body);
        let print = |message| vec![Instr::Print(message)];
        let mut commands = vec![
            when(verbs::UNKNOWN_WORD, print(self.messages.unknown_word)),
            when(verbs::NOT_UNDERSTOOD, print(self.messages.not_understood)),
        ];
        let named =
            |index, body| Instr::If(Cond::EqualN(typed.objects[0], code::item(index)), body);
        let (mut take, mut drop) = (Vec::new(), Vec::new());
        for index in self.named() {
            take.push(named(index, self.take(index, code)));
            drop.push(named(index, self.drop(index, code)));
        }
        for (command, body) in [
            (Command::Take, take),
            (Command::Drop, drop),
            (Command::Inventory, vec![Instr::Status]),
        ] {
            if !body.is_empty() {
                commands.push(when(verbs::command_number(command), body));
            }
        }
        for (index, verb) in self.game.verbs.iter().enumerate() {
            let mut respond = self.respond(index, typed, code);
            let mut default = Vec::new();
            code.verb_default(index, &self.folded.verbs[index].default, &mut default);
            if respond.is_empty() {
                respond = default;
            } else {
                // Nothing else has responded.
                respond.push(when(verbs::number(index), default));
            }
            // Every sentence of a verb names the same objects.
            let places: Vec<_> = verb.sentences[0].places().collect();
            let checked = typed.check_objects(
                &places,
                Some((self.messages.not_here, self.messages.not_carrying)),
                respond,
            );
            commands.push(when(verbs::number(index), checked));
        }
        commands
    }

    /// What objects do for verb `verb`, once their places are checked: the
    /// first object's handler for the second, or its handler for any. It
    /// forgets the command first, so that nothing else responds.
    fn respond(&self, verb: usize, typed: &verbs::Typed, code: &mut Code<'a>) -> Vec<Instr> {
        let action = code::Action::Verb(verb, &self.folded.verbs[verb].default);
        let typed_here = Cond::EqualN(typed.verb, verbs::number(verb));
        let mut respond = Vec::new();
        for index in self.named() {
            let handlers = self.folded.managed[index].on_verb.iter();
            let (exact, any): (Vec<_>, Vec<_>) = handlers
                .filter(|handler| handler.verb == verb)
                .partition(|handler| handler.second.is_some());
            for handler in exact.into_iter().chain(any) {
                let mut when = vec![
                    typed_here.clone(),
                    Cond::EqualN(typed.objects[0], code::item(index)),
                ];
                if let Some(second) = handler.second {
                    when.push(Cond::EqualN(typed.objects[1], code::item(second)));
                }
                let mut body = vec![Instr::AssignN(typed.verb, 0)];
                code.object_handler(index, &handler.body, action.clone(), &mut body);
                respond.push(Instr::If(Cond::All(when), body));
            }
        }
        respond
    }

    /// The objects the player can name.
    fn named(&self) -> impl Iterator<Item = usize> {
        let objects = self.game.managed.iter().enumerate();
        objects
            .filter(|(_, object)| !object.words.is_empty())
            .map(|(index, _)| index)
    }
}

/// What a room and the areas it is in do for the commands whose first object
/// says nothing of its own, in the room's logic, which has their bindings.
struct RoomCommands<'a> {
    game: &'a Game,
    folded: &'a fold::Folded,
    typed: &'a verbs::Typed,
    ego_drawn: bool,
    animated: &'a code::Animated,
}

impl<'a> RoomCommands<'a> {
    /// The commands room `room` responds to, in areas `chain`, outermost
    /// first: the room's handler, or else the innermost area's. Each forgets
    /// the command, so that logic 0 does nothing more for it.
    fn run(&self, room: usize, chain: &[usize], code: &mut Code<'a>, out: &mut Vec<Instr>) {
        let of_area = |&area: &usize| (Some(area), &self.folded.areas[area].on_command);
        let owners = std::iter::once((None, &self.folded.rooms[room].on_command))
            .chain(chain.iter().rev().map(of_area));
        let mut handled = Vec::new();
        for (owner, handlers) in owners {
            for handler in handlers {
                if handled.contains(&handler.command) {
                    continue;
                }
                handled.push(handler.command);
                // The checker has warned that it never runs.
                if !self.game.left_to_rooms(handler.command) {
                    continue;
                }
                let action = match handler.command {
                    Handled::Verb(verb) => {
                        code::Action::Verb(verb, &self.folded.verbs[verb].default)
                    }
                    // Its message is only needed if it is used.
                    Handled::BuiltIn(command) => {
                        code::Action::BuiltIn(match code::first_default(&handler.body) {
                            Some(span) => self.built_in(command, span, code),
                            None => Vec::new(),
                        })
                    }
                };
                let mut body = vec![Instr::AssignN(self.typed.verb, 0)];
                code.command_handler(owner, &handler.body, action, &mut body);
                out.push(self.typed.in_room(self.game, handler.command, body));
            }
        }
    }

    /// The objects the player can name that leave `command` to the room, at
    /// least with some second object.
    fn silent(&self, command: Handled) -> impl Iterator<Item = usize> {
        self.game
            .nameable(&Part::Object)
            .filter(move |&index| matches!(self.game.own(command, index), Own::Seconds(_)))
    }

    /// What `take` or `drop` does by default to the object the player named,
    /// for a `default()` at `span`, as [`Commands::take`] and
    /// [`Commands::drop`] do to one that is known.
    fn built_in(&self, command: Command, span: Span, code: &mut Code<'a>) -> Vec<Instr> {
        let named = self.typed.objects[0];
        let placed = self.silent(Handled::BuiltIn(command)).filter_map(|index| {
            let placed = self.animated.placed[index].as_ref()?;
            Some((Cond::EqualN(named, code::item(index)), placed))
        });
        let mut action = Vec::new();
        if command == Command::Take {
            action.push(Instr::GetV(named));
            action.extend(
                placed.map(|(this, placed)| Instr::If(this, vec![Instr::Erase(placed.number)])),
            );
            action.push(Instr::Print(code.response(TAKEN, span)));
        } else {
            action.push(Instr::PutV(named, ROOM_VAR));
            if self.ego_drawn {
                action.extend(placed.map(|(this, placed)| {
                    // The handler may have moved the object into the room, and
                    // drawn it, before `default()`.
                    let mut draw = vec![
                        Instr::Erase(placed.number),
                        Instr::GetPosn(EGO, placed.x, placed.y),
                    ];
                    draw.extend(code::draw_placed(placed));
                    Instr::If(this, draw)
                }));
            }
            action.push(Instr::Print(code.response(DROPPED, span)));
        }
        action
    }
}

fn not(cond: Cond) -> Cond {
    Cond::Not(Box::new(cond))
}

/// An object other than `ego` that is drawn: an unmanaged object or a
/// managed object with a view, by index.
#[derive(Clone, Copy)]
enum Drawn {
    Unmanaged(usize),
    Managed(usize),
}

/// Numbers the animated objects in `drawn`, in order from 1, and finds the
/// rooms each managed object can be in: the room it starts in, and every
/// room a statement moves it to. A portable object can be dropped in any
/// room, so every room sets it up on entry, and dropping it only draws it,
/// which keeps its phase and loads nothing.
fn animated(
    game: &Game,
    folded: &fold::Folded,
    views: &[Option<view::Checked>],
    drawn: &[(Span, Drawn)],
    storage: &code::Storage,
) -> code::Animated {
    let mut rooms = vec![vec![false; game.rooms.len()]; game.managed.len()];
    for (object, managed) in game.managed.iter().enumerate() {
        if let Location::Room(room) = managed.start {
            rooms[object][room] = true;
        }
    }
    let handlers = folded
        .rooms
        .iter()
        .flat_map(|room| {
            [&room.on_draw, &room.on_enter]
                .into_iter()
                .map(Vec::as_slice)
                .chain(room.repeated())
        })
        .chain(folded.areas.iter().flat_map(|area| {
            [&area.on_enter, &area.on_exit]
                .into_iter()
                .map(Vec::as_slice)
                .chain(area.repeated())
        }));
    for stmts in handlers.chain(live_handlers(game, folded)) {
        moves(stmts, &mut |object, room| rooms[object][room] = true);
    }
    for (object, managed) in game.managed.iter().enumerate() {
        if managed.inventory_name.is_some() {
            rooms[object].fill(true);
        }
    }
    let mut animated = code::Animated {
        unmanaged: vec![0; game.objects.len()],
        // An invalid view has been reported.
        turned: game
            .objects
            .iter()
            .map(|object| views[object.view].is_some_and(|view| view.loops > 4))
            .collect(),
        placed: game.managed.iter().map(|_| None).collect(),
    };
    for (number, &(_, object)) in (1..).zip(drawn) {
        match object {
            Drawn::Unmanaged(index) => animated.unmanaged[index] = number,
            Drawn::Managed(index) => {
                let (x, y) =
                    storage.positions[index].expect("an object with a view has a position");
                animated.placed[index] = Some(code::Placed {
                    number,
                    x,
                    y,
                    rooms: std::mem::take(&mut rooms[index]),
                });
            }
        }
    }
    animated
}

/// What typed commands can run: the handlers of objects with words, of which
/// only portable ones can be taken and dropped, and verbs' `default` blocks.
fn live_handlers<'a>(game: &'a Game, folded: &'a fold::Folded) -> impl Iterator<Item = &'a [Stmt]> {
    game.managed
        .iter()
        .zip(&folded.managed)
        .filter(|(object, _)| !object.words.is_empty())
        .flat_map(|(object, folded)| {
            let portable = object.inventory_name.is_some();
            let built_in = folded.on_take.iter().chain(&folded.on_drop);
            let verbs = folded.on_verb.iter().map(|handler| &handler.body);
            built_in.filter(move |_| portable).chain(verbs)
        })
        .chain(folded.verbs.iter().map(|verb| &verb.default))
        .map(Vec::as_slice)
}

/// Adds the views every `ego.set_view` in `stmts` gives `ego` to `found`.
fn given_views(stmts: &[Stmt], found: &mut BTreeSet<usize>) {
    let mut calls = Vec::new();
    set_view_calls(stmts, &mut calls);
    found.extend(calls.into_iter().map(|(view, _)| view));
}

/// Calls `found` with the object and room of every move to a room in
/// `stmts`.
fn moves(stmts: &[Stmt], found: &mut impl FnMut(usize, usize)) {
    for stmt in stmts {
        match stmt {
            Stmt::Move {
                object,
                to: Location::Room(room),
                ..
            } => found(*object, *room),
            Stmt::If {
                branches,
                otherwise,
            } => {
                for branch in branches {
                    moves(&branch.body, found);
                }
                moves(otherwise, found);
            }
            Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
                moves(body, found)
            }
            Stmt::Move { .. }
            | Stmt::Print { .. }
            | Stmt::Quit { .. }
            | Stmt::Assign { .. }
            | Stmt::Declare { .. }
            | Stmt::Picture { .. }
            | Stmt::Default { .. }
            | Stmt::Show { .. }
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

/// Sets up animated object `number` to show view `view_index` as objects
/// other than `ego` are: cycling through loop 0 from a cel chosen by its
/// number, colliding with nothing, and allowed above the horizon.
fn set_up(
    number: u8,
    view_index: usize,
    walks: bool,
    view_numbers: &[Option<u8>],
    views: &[Option<view::Checked>],
) -> Vec<Instr> {
    let view = view_numbers[view_index].expect("an object's view is used");
    let cels = views[view_index].map_or(1, |view| view.loop_0_cels);
    let mut out = vec![
        Instr::AnimateObj(number),
        Instr::LoadView(view),
        Instr::SetView(number, view),
    ];
    if walks {
        // The interpreter keeps the loop it had in the last room.
        out.push(Instr::SetLoop(number, 0));
    }
    out.extend([
        Instr::SetCel(number, number % cels),
        Instr::IgnoreObjs(number),
        Instr::IgnoreHorizon(number),
    ]);
    out
}

/// Checks the declared position of every managed object with a view
/// against its view, as `show` positions are checked. Objects whose view
/// is invalid, which has been reported, are skipped.
fn check_placed_positions(
    game: &Game,
    views: &[Option<view::Checked>],
    diagnostics: &mut Vec<Diagnostic>,
) {
    for object in &game.managed {
        if let (Some(view), Some(position)) = (object.view, &object.position)
            && let Some(view) = views[view]
        {
            let literal = |coordinate: &Coordinate| Expr::Int {
                digits: coordinate.digits.clone(),
                span: coordinate.span,
            };
            diagnostics.extend(object_position(
                &object.name,
                "`x`",
                "`y`",
                &literal(&position.x),
                &literal(&position.y),
                1,
                view.loop_0_size,
            ));
        }
    }
}

/// Checks the limits on rooms and managed objects that the inventory items
/// set.
fn item_limits(game: &Game) -> Option<Diagnostic> {
    let backend = "this is a limit of the AGI backend, not of the language";
    if !game.managed.is_empty()
        && let Some(extra) = game.rooms.get(MAX_ROOMS_WITH_ITEMS)
    {
        return Some(
            Diagnostic::error("too many rooms for AGI in a game with managed objects")
                .with_span(extra.span)
                .with_note(format!(
                    "AGI records a carried object as being in room 255, so a game with \
                     managed objects can have at most {MAX_ROOMS_WITH_ITEMS} rooms"
                ))
                .with_note_at(
                    game.managed[0].span,
                    "the first managed object is declared here",
                ),
        );
    }
    if let Some(extra) = game.managed.get(MAX_ITEMS) {
        return Some(
            Diagnostic::error("too many managed objects for AGI")
                .with_span(extra.span)
                .with_note(format!(
                    "each managed object is an AGI inventory item, and there can be at most \
                     {MAX_ITEMS}"
                ))
                .with_note(backend),
        );
    }
    // Reported at the `name` that makes the object portable, which may be
    // in another fragment than the object's first declaration.
    let mut portable = game
        .managed
        .iter()
        .filter_map(|object| object.inventory_name.as_ref());
    if let Some(extra) = portable.nth(MAX_PORTABLE) {
        return Some(
            Diagnostic::error("too many portable objects for AGI")
                .with_span(extra.span)
                .with_note(format!(
                    "the AGI inventory screen shows at most {MAX_PORTABLE} names, so at most \
                     {MAX_PORTABLE} objects can have a `name`"
                ))
                .with_note(backend),
        );
    }
    None
}

/// The words the player can type.
pub(super) struct Vocabulary {
    /// Each word and its group, sorted by word.
    words: Vec<(String, u16)>,
}

impl Vocabulary {
    /// The vocabulary, checking each word against the target's
    /// limits. A game in which no object has a `name` or `words`, and that
    /// has no verb and no handler for a command in a room, has nothing to
    /// command, and keeps the empty vocabulary of games before M8. Otherwise
    /// the vocabulary always has `a` and `i`, which the parser otherwise
    /// ignores: `a` is ignored and `i` shows the inventory.
    ///
    /// An object's words share a group, and so do a built-in command's, except
    /// those that are in verbs' sentences too, which each have their own.
    fn new(game: &Game, diagnostics: &mut Vec<Diagnostic>) -> Self {
        let commands = verbs::finds_first(game)
            || game
                .managed
                .iter()
                .any(|object| object.inventory_name.is_some() || !object.words.is_empty());
        if !commands {
            return Vocabulary { words: Vec::new() };
        }
        // Each word of the verbs' sentences, and where it is first given.
        let mut in_sentences: BTreeMap<&str, Span> = BTreeMap::new();
        for (_, sentence) in game.sentences() {
            for part in &sentence.parts {
                if let Part::Word(word) = part {
                    in_sentences.entry(word).or_insert(sentence.span);
                }
            }
        }
        let mut words: Vec<(String, u16, Option<Span>)> = IGNORED_WORDS
            .iter()
            .map(|&word| (word.to_string(), IGNORED_GROUP, None))
            .chain(COMMAND_WORDS.iter().map(|&(word, command)| {
                let group = match command {
                    Command::Take => TAKE_GROUP,
                    Command::Drop => DROP_GROUP,
                    Command::Inventory => INVENTORY_GROUP,
                };
                (word.to_string(), group, None)
            }))
            .collect();
        let objects = game
            .managed
            .iter()
            .filter(|object| !object.words.is_empty());
        let mut first_own = FIRST_OBJECT_GROUP;
        for (group, object) in (FIRST_OBJECT_GROUP..).zip(objects) {
            first_own = group + 1;
            for word in &object.words {
                if word.text.len() > MAX_WORD_LEN {
                    diagnostics.push(
                        Diagnostic::error(format!("word `{}` is too long for AGI", word.text))
                            .with_span(word.span)
                            .with_note(format!(
                                "the input line takes 38 characters on ScummVM, and 40 on Sierra's \
                             interpreter, so a word must fit after `take ` or `drop `: at most \
                             {MAX_WORD_LEN} characters, and this one has {}",
                                word.text.len()
                            )),
                    );
                    // It is left out, so the words encoded are all short.
                    continue;
                }
                words.push((word.text.clone(), group, Some(word.span)));
            }
        }
        // Words in sentences get groups of their own, but not one that has a
        // meaning of its own in `said()`.
        let mut own = (first_own..=u16::MAX).filter(|&group| group != verbs::REST_OF_LINE);
        for (word, group, _) in &mut words {
            if in_sentences.remove(word.as_str()).is_some() {
                *group = own.next().expect("few words are built in or objects'");
            }
        }
        for (word, span) in in_sentences {
            let Some(group) = own.next() else {
                diagnostics.push(
                    Diagnostic::error("too many different words for AGI")
                        .with_span(span)
                        .with_note(format!(
                            "each word in a verb's sentences needs a number of its own, and \
                             there are none left for `{word}`"
                        )),
                );
                // No code is output after an error.
                return Vocabulary { words: Vec::new() };
            };
            words.push((word.to_string(), group, Some(span)));
        }
        // The checker has made every object's word unique.
        words.sort_by(|a, b| a.0.cmp(&b.0));
        let (words, spans): (Vec<(String, u16)>, Vec<Option<Span>>) = words
            .into_iter()
            .map(|(word, group, span)| ((word, group), span))
            .unzip();
        // The first entry that does not fit may be a built-in word's. The
        // built-in words alone fit, so one the author gives comes before it, and
        // the error is at the last of those.
        let mut size = v2::words_tok_size(&[]);
        let mut last_given = None;
        for ((entry, span), (word, _)) in v2::word_entries(&words).zip(&spans).zip(&words) {
            size += entry.len();
            if span.is_some() {
                last_given = *span;
            }
            if size > MAX_WORDS_TOK {
                let mut diagnostic = Diagnostic::error("too many words for AGI")
                    .with_span(last_given.expect("the built-in words alone fit"))
                    .with_note(format!(
                        "`WORDS.TOK` holds at most {MAX_WORDS_TOK} bytes, as it is indexed with \
                     16-bit offsets"
                    ));
                diagnostic = if span.is_some() {
                    diagnostic.with_note("this word does not fit")
                } else {
                    diagnostic.with_note(format!(
                        "the built-in word `{word}`, which comes after this word, does not fit"
                    ))
                };
                diagnostics.push(diagnostic.with_note("words are stored in alphabetical order"));
                break;
            }
        }
        Vocabulary { words }
    }

    /// The group of a word, which is in the vocabulary, unless it is too
    /// long, which has been reported.
    pub fn group(&self, word: &str) -> u16 {
        let found = self
            .words
            .binary_search_by(|(known, _)| known.as_str().cmp(word));
        found.map_or(IGNORED_GROUP, |index| self.words[index].1)
    }

    /// The groups of `words`, each once.
    pub fn groups<'a>(&self, words: impl IntoIterator<Item = &'a str>) -> BTreeSet<u16> {
        words.into_iter().map(|word| self.group(word)).collect()
    }
}

/// The inventory items, checking each portable object's name.
fn items(
    game: &Game,
    room_numbers: &[u8],
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<(Vec<u8>, u8)> {
    game.managed
        .iter()
        .map(|object| {
            let name = object
                .inventory_name
                .as_ref()
                .map(|text| {
                    let errors = check_name(text);
                    let name = text.written().expect("names do not interpolate");
                    diagnostics.extend(errors);
                    name.into_bytes()
                })
                .unwrap_or_default();
            (name, item_room(object.start, room_numbers))
        })
        .collect()
}

/// The room number the interpreter records for an item at `location`,
/// given the logic number of each room.
pub(super) fn item_room(location: Location, room_numbers: &[u8]) -> u8 {
    match location {
        Location::Room(room) => room_numbers[room],
        Location::Ego => CARRIED,
        Location::Nowhere => NOWHERE,
    }
}

/// Checks that an inventory name can be shown on the interpreter's
/// inventory screen: printable ASCII except `%`, as for messages, and at
/// most [`MAX_NAME_LEN`] characters, at least one of them not a space.
/// Spaces around the name are kept, not trimmed.
fn check_name(text: &Text) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let written = || {
        text.segments
            .iter()
            .filter_map(|segment| match segment {
                Segment::Written(written) => Some(written),
                Segment::Value { .. } => None,
            })
            .flat_map(|written| written.text.chars().zip(&written.spans))
    };
    if let Some((c, &span)) = written().find(|&(c, _)| !(' '..='~').contains(&c)) {
        diagnostics.push(
            Diagnostic::error(format!(
                "character U+{:04X} cannot be used in an inventory name",
                c as u32
            ))
            .with_span(span)
            .with_note(
                "inventory names may only contain printable ASCII characters \
                 (U+0020 to U+007E) so far",
            ),
        );
    }
    if let Some((_, &span)) = written().find(|&(c, _)| c == '%') {
        diagnostics.push(
            Diagnostic::error("`%` cannot be used in an AGI 2 inventory name")
                .with_span(span)
                .with_note("the AGI 2 interpreter treats `%` in an inventory name as formatting")
                .with_note("this is a limitation of the AGI 2 target, not of Questive strings"),
        );
    }
    let length = written().count();
    if length == 0 || length > MAX_NAME_LEN {
        diagnostics.push(
            Diagnostic::error(if length == 0 {
                "an inventory name cannot be empty".to_string()
            } else {
                format!(
                    "this inventory name is {length} characters long, which is too long for AGI"
                )
            })
            .with_span(text.span)
            .with_note(format!(
                "the AGI inventory screen shows two names to a row, so a name can be at most \
                 {MAX_NAME_LEN} characters long"
            )),
        );
    } else if written().all(|(c, _)| c == ' ') {
        diagnostics.push(
            Diagnostic::error("an inventory name cannot be only spaces")
                .with_span(text.span)
                .with_note("the inventory screen would show it as a blank entry"),
        );
    }
    diagnostics
}

/// The logic number of each of the game's rooms, by index, from 1, in the
/// order of the area tree: the rooms and areas declared directly in the game
/// or in an area, ordered by their first declarations, with each area's rooms
/// numbered where the area is. The rooms of an area, and of the areas nested
/// in it, are therefore numbered together, even if the area is reopened
/// after other rooms. When no area is reopened, this is declaration order.
/// There must be at most [`MAX_LOGIC`] rooms.
fn room_numbers(game: &Game) -> Vec<u8> {
    /// A room or area, by index.
    #[derive(Clone, Copy)]
    enum Node {
        Room(usize),
        Area(usize),
    }
    // What is declared directly in the game, at index 0, and in each area,
    // at its index + 1, ordered by first declaration.
    let mut children: Vec<Vec<(Span, Node)>> = vec![Vec::new(); game.areas.len() + 1];
    let slot = |area: Option<usize>| area.map_or(0, |area| area + 1);
    for (index, room) in game.rooms.iter().enumerate() {
        children[slot(room.area)].push((room.span, Node::Room(index)));
    }
    for (index, area) in game.areas.iter().enumerate() {
        children[slot(area.parent)].push((area.span, Node::Area(index)));
    }
    for nodes in &mut children {
        nodes.sort_by_key(|(span, _)| span.start);
    }
    // Walked depth first, without recursion.
    let mut numbers = vec![0; game.rooms.len()];
    let mut next = 1;
    let mut stack: Vec<std::slice::Iter<(Span, Node)>> = vec![children[0].iter()];
    while let Some(nodes) = stack.last_mut() {
        match nodes.next() {
            None => {
                stack.pop();
            }
            Some(&(_, Node::Room(index))) => {
                numbers[index] = u8::try_from(next).expect("room count checked");
                next += 1;
            }
            Some(&(_, Node::Area(index))) => stack.push(children[index + 1].iter()),
        }
    }
    numbers
}

/// The indexes of the game's rooms in the order of their numbers.
fn order(room_numbers: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..room_numbers.len()).collect();
    order.sort_by_key(|&index| room_numbers[index]);
    order
}

/// Checks `ego`'s starting position, returning the coordinates. They must
/// be on the screen. If `ego` is first drawn with a valid view, `whose`,
/// whose first cel is `first_cel`, as width and height, the cel must be on
/// the screen too, and below the horizon: the interpreter would move `ego`
/// from any other position when drawing it (see `FindPosn` and `GoodPos` in
/// Sierra's `FINDPOSN.C`).
fn ego_position(
    position: &Position,
    first_cel: Option<(u8, u8)>,
    whose: &str,
) -> Result<(u8, u8), Vec<Diagnostic>> {
    let (width, height) = first_cel.map_or((1, 1), |(w, h)| (u64::from(w), u64::from(h)));
    let max_x = SCREEN.0 - width;
    let min_y = if first_cel.is_some() {
        (HORIZON + 1).max(height - 1)
    } else {
        0
    };
    let max_y = SCREEN.1 - 1;
    let (x, y) = (position.x.value(), position.y.value());
    let mut errors = Vec::new();
    if !x.is_some_and(|x| x <= max_x) {
        let mut error = Diagnostic::error("`x` is out of range for AGI")
            .with_span(position.x.span)
            .with_label(format!("must be from 0 to {max_x}"))
            .with_note(format!(
                "on AGI, `x` is the column of `ego`'s left edge, and the screen is {} \
                 pixels wide",
                SCREEN.0
            ));
        if first_cel.is_some() {
            error = error.with_note(cel_note(width, height, whose));
        }
        errors.push(error);
    }
    if !y.is_some_and(|y| (min_y..=max_y).contains(&y)) {
        let mut error = Diagnostic::error("`y` is out of range for AGI")
            .with_span(position.y.span)
            .with_label(format!("must be from {min_y} to {max_y}"))
            .with_note(format!(
                "on AGI, `y` is the row of `ego`'s bottom edge, and the screen is {} pixels \
                 high",
                SCREEN.1
            ));
        if first_cel.is_some() {
            error = error.with_note(cel_note(width, height, whose));
            if y.is_some_and(|y| y <= HORIZON) {
                error = error.with_note(format!(
                    "the interpreter moves `ego` below the horizon, which is at row {HORIZON} \
                     when a room starts"
                ));
            }
        }
        errors.push(error);
    }
    match (x, y) {
        (Some(x), Some(y)) if errors.is_empty() => Ok((
            u8::try_from(x).expect("x checked"),
            u8::try_from(y).expect("y checked"),
        )),
        _ => Err(errors),
    }
}

/// Checks `ego`'s starting position, returning the coordinates, against
/// every view `ego` can first be drawn with: its own, whose first cel is
/// `first_cel`, and each view a `set_view` in the starting room's `on draw`
/// gives it, which runs before `ego` is placed, including those that can
/// never run. Each coordinate is reported once, for the first view it does
/// not suit. Views that are invalid, which has been reported, are skipped.
fn start_position(
    game: &Game,
    views: &[Option<view::Checked>],
    position: &Position,
    first_cel: Option<(u8, u8)>,
) -> Result<(u8, u8), Vec<Diagnostic>> {
    let declared = ego_position(position, first_cel, "its view");
    let mut given = Vec::new();
    set_view_calls(&game.rooms[game.start_room].on_draw, &mut given);
    let (mut x_error, mut y_error) = (None, None);
    let mut file = |errors: Vec<Diagnostic>, call: Option<(&str, Span)>| {
        for mut error in errors {
            if let Some((name, span)) = call {
                error = error.with_note_at(
                    span,
                    format!("the starting room's `on draw` can give `ego` view `{name}` here"),
                );
            }
            let slot = if error.message.starts_with("`x`") {
                &mut x_error
            } else {
                &mut y_error
            };
            slot.get_or_insert(error);
        }
    };
    let result = match declared {
        Ok(at) => Some(at),
        Err(errors) => {
            file(errors, None);
            None
        }
    };
    let mut checked = vec![game.ego_view];
    for (view, span) in given {
        if checked.contains(&Some(view)) {
            continue;
        }
        checked.push(Some(view));
        let Some(cel) = views[view].map(|view| view.first_cel) else {
            continue;
        };
        let name = &game.views[view].name;
        if let Err(errors) = ego_position(position, Some(cel), &format!("view `{name}`")) {
            file(errors, Some((name, span)));
        }
    }
    let errors: Vec<Diagnostic> = [x_error, y_error].into_iter().flatten().collect();
    match result {
        Some(at) if errors.is_empty() => Ok(at),
        _ => Err(errors),
    }
}

/// Adds each `ego.set_view` in `stmts` to `found`, as its view and the
/// call, in order, including those in branches that can never run.
fn set_view_calls(stmts: &[Stmt], found: &mut Vec<(usize, Span)>) {
    for stmt in stmts {
        match stmt {
            Stmt::SetView { view, span } => found.push((*view, *span)),
            Stmt::If {
                branches,
                otherwise,
            } => {
                for branch in branches {
                    set_view_calls(&branch.body, found);
                }
                set_view_calls(otherwise, found);
            }
            Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
                set_view_calls(body, found)
            }
            Stmt::Print { .. }
            | Stmt::Quit { .. }
            | Stmt::Picture { .. }
            | Stmt::Assign { .. }
            | Stmt::Declare { .. }
            | Stmt::Show { .. }
            | Stmt::Default { .. }
            | Stmt::MoveEgo { .. }
            | Stmt::Walk { .. }
            | Stmt::Stop { .. }
            | Stmt::WalkTo { .. }
            | Stmt::StopObject { .. }
            | Stmt::Play { .. }
            | Stmt::ReleaseLoop { .. }
            | Stmt::EndHandler { .. }
            | Stmt::Move { .. } => {}
        }
    }
}

/// Checks the position given to each `show` in `stmts`, including those
/// that can never run, against every cel of loop 0 of the object's view,
/// which it cycles through. Checks for an object with an invalid view,
/// which has been reported, are skipped, and so is a coordinate that each
/// object gives a trait.
fn check_shows(
    stmts: &[Stmt],
    game: &Game,
    views: &[Option<view::Checked>],
    uses: code::EgoUses,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for stmt in stmts {
        match stmt {
            // An object that walks may show any of its walking loops, wherever
            // it is shown and wherever it walks to.
            Stmt::Show { object, x, y, .. } | Stmt::WalkTo { object, x, y, .. }
                if *object != crate::game::ANY =>
            {
                let walks = uses.patrols.has(*object) || matches!(stmt, Stmt::WalkTo { .. });
                let object = &game.objects[*object];
                let method = match stmt {
                    Stmt::Show { .. } => "show",
                    _ => "walk_to",
                };
                if let Some(view) = views[object.view] {
                    let (loops, size) = match view::walking_loops(view.loops) {
                        loops if walks && loops > 1 => (loops, view.walking_size),
                        _ => (1, view.loop_0_size),
                    };
                    diagnostics.extend(object_position(
                        &object.name,
                        &format!("the column given to `{method}`"),
                        &format!("the row given to `{method}`"),
                        x,
                        y,
                        loops,
                        size,
                    ));
                }
            }
            Stmt::Move {
                object,
                position: Some((x, y)),
                ..
            } if *object != crate::game::ANY => {
                let object = &game.managed[*object];
                if let Some(view) = object.view.and_then(|view| views[view]) {
                    diagnostics.extend(object_position(
                        &object.name,
                        "the column given to `move_to`",
                        "the row given to `move_to`",
                        x,
                        y,
                        1,
                        view.loop_0_size,
                    ));
                }
            }
            Stmt::If {
                branches,
                otherwise,
            } => {
                for branch in branches {
                    check_shows(&branch.body, game, views, uses, diagnostics);
                }
                check_shows(otherwise, game, views, uses, diagnostics);
            }
            Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
                check_shows(body, game, views, uses, diagnostics)
            }
            Stmt::MoveEgo {
                position: Some((x, y)),
                ..
            } => diagnostics.extend(arrival_position(game, views, x, y)),
            // In a trait by itself, what is shown is not known.
            Stmt::Show { .. }
            | Stmt::WalkTo { .. }
            | Stmt::Print { .. }
            | Stmt::Quit { .. }
            | Stmt::Assign { .. }
            | Stmt::Declare { .. }
            | Stmt::Picture { .. }
            | Stmt::Default { .. }
            | Stmt::Move { .. }
            | Stmt::MoveEgo { .. }
            | Stmt::Walk { .. }
            | Stmt::Stop { .. }
            | Stmt::StopObject { .. }
            | Stmt::Play { .. }
            | Stmt::ReleaseLoop { .. }
            | Stmt::EndHandler { .. }
            | Stmt::SetView { .. } => {}
        }
    }
}

/// Checks the folded position given to `ego.move_to`, `x` and `y`,
/// against every cel of every loop of every view `ego` can have, as it
/// keeps its loop and cel from room to room, and the room it arrives in can
/// change its view. Views that are invalid, which has been reported, are
/// skipped.
fn arrival_position(
    game: &Game,
    views: &[Option<view::Checked>],
    x: &Expr,
    y: &Expr,
) -> Vec<Diagnostic> {
    let mut indices: Vec<usize> = game.ego_view.into_iter().collect();
    for &(view, _) in &game.ego_views {
        if !indices.contains(&view) {
            indices.push(view);
        }
    }
    let checked = indices
        .iter()
        .filter_map(|&index| Some((index, views[index]?)));
    // The first view with the widest cel, and the first with the tallest.
    let widest = checked.clone().fold(
        None,
        |found: Option<(usize, view::Largest)>, (index, view)| match found {
            Some((_, cel)) if cel.pixels >= view.widest.pixels => found,
            _ => Some((index, view.widest)),
        },
    );
    let tallest = checked.fold(
        None,
        |found: Option<(usize, view::Largest)>, (index, view)| match found {
            Some((_, cel)) if cel.pixels >= view.tallest.pixels => found,
            _ => Some((index, view.tallest)),
        },
    );
    let (Some((wide_view, wide)), Some((tall_view, tall))) = (widest, tallest) else {
        return Vec::new();
    };
    let value = |expr: &Expr| match expr {
        Expr::Int { digits, .. } => digits.parse::<u64>().ok(),
        _ => None,
    };
    let cel_note = |view: usize, cel: view::Largest, dimension: &str| {
        format!(
            "`ego` keeps its loop and cel when it moves, and may arrive with any view it can \
             have: cel {} of loop {} of view `{}` is {} pixels {dimension}",
            cel.cel, cel.lp, game.views[view].name, cel.pixels
        )
    };
    let max_x = SCREEN.0 - u64::from(wide.pixels);
    let (min_y, max_y) = ((HORIZON + 1).max(u64::from(tall.pixels) - 1), SCREEN.1 - 1);
    let mut errors = Vec::new();
    if value(x).is_some_and(|x| x > max_x) {
        errors.push(
            Diagnostic::error("the column given to `ego.move_to` is out of range for AGI")
                .with_span(x.span())
                .with_label(format!("must be from 0 to {max_x}"))
                .with_note(format!(
                    "on AGI, it is the column of `ego`'s left edge, and the screen is {} pixels \
                     wide",
                    SCREEN.0
                ))
                .with_note(cel_note(wide_view, wide, "wide")),
        );
    }
    let row = value(y);
    if row.is_some_and(|y| !(min_y..=max_y).contains(&y)) {
        let mut error = Diagnostic::error("the row given to `ego.move_to` is out of range for AGI")
            .with_span(y.span())
            .with_label(format!("must be from {min_y} to {max_y}"))
            .with_note(format!(
                "on AGI, it is the row of `ego`'s bottom edge, and the screen is {} pixels \
                     high",
                SCREEN.1
            ))
            .with_note(cel_note(tall_view, tall, "high"));
        if row.is_some_and(|y| y <= HORIZON) {
            error = error.with_note(format!(
                "the interpreter moves `ego` below the horizon, which is at row {HORIZON} when \
                 a room starts"
            ));
        }
        errors.push(error);
    }
    errors
}

/// The most picture changes that `stmts` can make when they run: the
/// picture assignments on the path through them with the most. Questive
/// has no loops, so each runs at most once. An assignment of the picture
/// already shown changes nothing, but is counted.
fn picture_changes(stmts: &[Stmt]) -> usize {
    stmts
        .iter()
        .map(|stmt| match stmt {
            Stmt::Picture { .. } => 1,
            Stmt::If {
                branches,
                otherwise,
            } => branches
                .iter()
                .map(|branch| picture_changes(&branch.body))
                .chain([picture_changes(otherwise)])
                .max()
                .unwrap_or(0),
            Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
                picture_changes(body)
            }
            Stmt::Print { .. }
            | Stmt::Quit { .. }
            | Stmt::Assign { .. }
            | Stmt::Declare { .. }
            | Stmt::Show { .. }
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
            | Stmt::SetView { .. } => 0,
        })
        .sum()
}

/// Adds the span of every picture assignment in `stmts` to `found`, with the
/// calls of the methods it is in, outermost first. `calls` are those that
/// `stmts` are in.
fn picture_spans(stmts: &[Stmt], calls: &mut Vec<Span>, found: &mut Vec<(Span, Vec<Span>)>) {
    for stmt in stmts {
        match stmt {
            Stmt::Picture { span, .. } => found.push((*span, calls.clone())),
            Stmt::If {
                branches,
                otherwise,
            } => {
                for branch in branches {
                    picture_spans(&branch.body, calls, found);
                }
                picture_spans(otherwise, calls, found);
            }
            Stmt::Block { body } | Stmt::SuspendControl { body, .. } => {
                picture_spans(body, calls, found);
            }
            Stmt::Call { body, span } => {
                calls.push(*span);
                picture_spans(body, calls, found);
                calls.pop();
            }
            Stmt::Print { .. }
            | Stmt::Quit { .. }
            | Stmt::Assign { .. }
            | Stmt::Declare { .. }
            | Stmt::Show { .. }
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

/// Whether `stmts` contain a `show`, even one that can never run.
fn has_show(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Show { .. } => true,
        Stmt::If {
            branches,
            otherwise,
        } => branches.iter().any(|branch| has_show(&branch.body)) || has_show(otherwise),
        Stmt::Block { body } | Stmt::Call { body, .. } | Stmt::SuspendControl { body, .. } => {
            has_show(body)
        }
        Stmt::Print { .. }
        | Stmt::Quit { .. }
        | Stmt::Assign { .. }
        | Stmt::Declare { .. }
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
        | Stmt::SetView { .. } => false,
    })
}

/// Checks that `name`, whose cels are up to `size` wide and high, is on the
/// screen at the folded coordinates `x` and `y`. There is no horizon check:
/// objects other than `ego` may be above it.
fn object_position(
    name: &str,
    column: &str,
    row: &str,
    x: &Expr,
    y: &Expr,
    loops: usize,
    size: (u8, u8),
) -> Vec<Diagnostic> {
    let (width, height) = (u64::from(size.0), u64::from(size.1));
    let value = |expr: &Expr| match expr {
        Expr::Int { digits, .. } => digits.parse::<u64>().ok(),
        _ => None,
    };
    let size_note = format!(
        "`{name}` cycles through the cels of {} of its view, which are up to {width} \
         pixels wide and {height} pixels high",
        match loops {
            1 => "loop 0".to_string(),
            2 => "loops 0 and 1".to_string(),
            _ => format!("loops 0 to {}", loops - 1),
        }
    );
    let max_x = SCREEN.0 - width;
    let (min_y, max_y) = (height - 1, SCREEN.1 - 1);
    let mut errors = Vec::new();
    if value(x).is_some_and(|x| x > max_x) {
        errors.push(
            Diagnostic::error(format!("{column} is out of range for AGI"))
                .with_span(x.span())
                .with_label(format!("must be from 0 to {max_x}"))
                .with_note(format!(
                    "on AGI, it is the column of the object's left edge, and the screen is {} \
                     pixels wide",
                    SCREEN.0
                ))
                .with_note(size_note.clone()),
        );
    }
    if value(y).is_some_and(|y| !(min_y..=max_y).contains(&y)) {
        errors.push(
            Diagnostic::error(format!("{row} is out of range for AGI"))
                .with_span(y.span())
                .with_label(format!("must be from {min_y} to {max_y}"))
                .with_note(format!(
                    "on AGI, it is the row of the object's bottom edge, and the screen is {} \
                     pixels high",
                    SCREEN.1
                ))
                .with_note(size_note),
        );
    }
    errors
}

fn cel_note(width: u64, height: u64, whose: &str) -> String {
    format!(
        "`ego` is first drawn with cel 0 of loop 0 of {whose}, which is {width} by {height} \
         pixels"
    )
}

/// A logic's message table, without duplicates.
#[derive(Default)]
pub(super) struct Messages(Vec<Vec<u8>>);

impl Messages {
    /// The 1-based number of a message, adding it if it is new, or `None`
    /// if it is new and the table is full.
    pub(super) fn number(&mut self, text: Vec<u8>) -> Option<u8> {
        if let Some(index) = self.0.iter().position(|m| *m == text) {
            return u8::try_from(index + 1).ok();
        }
        // A message that does not fit is left out, so that the error is
        // reported once, and not again as a logic too large to encode.
        let number = u8::try_from(self.0.len() + 1).ok()?;
        self.0.push(text);
        Some(number)
    }
}

/// The most characters a message may show. The original interpreter
/// formats a message into a buffer of 600 bytes, wrapping it at 30
/// characters, and stops only after 20 lines: text without spaces adds a
/// newline to every line, so beyond 580 characters it can write past the
/// buffer, which stopped 2.936 in testing. 569 is the most a message shows
/// on 2.936: a window holds 19 lines of 30, but a line that fills the
/// window is always followed by another, so if the last line is full, the
/// message takes 20 lines and is too verbose, as 570 characters without
/// spaces were in testing. See `docs/research/agi-interpolation.md`.
pub(super) const MAX_MESSAGE_CHARS: usize = 569;

/// The interpreter's strings that hold `true` or `false` while a message
/// shows a boolean whose value is not known when the game is compiled.
/// `s0` is left alone. Nothing else uses the strings yet, so they are only
/// needed until the message is shown.
pub(super) const FORMAT_STRINGS: std::ops::RangeInclusive<u8> = 1..=11;

/// The widest an integer whose value is not known is shown, 255.
const INT_WIDTH: usize = 3;
/// The widest a boolean whose value is not known is shown, `false`.
const BOOL_WIDTH: usize = 5;

/// Checks that `text` can be displayed by the AGI 2 interpreter: its
/// written characters, the most characters it can show, and the number of
/// different booleans it shows whose values are not known.
///
/// Written text must be printable ASCII (U+0020 to U+007E), except `%`. The
/// original 2.936 interpreter formats the displayed text a second time,
/// after AGI's own `%` substitutions and `\` escapes, so even an escaped `%`
/// can be replaced by a number or read past the end of the message. See
/// `docs/agi-backend.md`.
pub(super) fn check_text(text: &Text) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let written = || {
        text.segments.iter().flat_map(|segment| match segment {
            Segment::Written(written) => written.text.chars().zip(&written.spans).collect(),
            Segment::Value { .. } => Vec::new(),
        })
    };

    let mut unsupported = written().filter(|&(c, _)| !(' '..='~').contains(&c));
    if let Some((c, &span)) = unsupported.next() {
        let mut diagnostic = Diagnostic::error(format!(
            "character U+{:04X} cannot be used in a message",
            c as u32
        ))
        .with_span(span)
        .with_note(
            "messages may only contain printable ASCII characters (U+0020 to U+007E) so far",
        );
        let more = unsupported.count();
        if more > 0 {
            diagnostic = diagnostic.with_note(format!(
                "this message contains {more} more unsupported character{}",
                if more == 1 { "" } else { "s" }
            ));
        }
        diagnostics.push(diagnostic);
    }

    if let Some((_, &span)) = written().find(|&(c, _)| c == '%') {
        diagnostics.push(
            Diagnostic::error("`%` cannot be used in an AGI 2 message")
                .with_span(span)
                .with_note(
                    "the original AGI 2 interpreter treats `%` in displayed text as \
                     formatting, even when escaped, so it cannot be shown reliably",
                )
                .with_note("this is a limitation of the AGI 2 target, not of Questive strings"),
        );
    }

    let mut length = 0;
    let mut booleans = Vec::new();
    for segment in &text.segments {
        length += match segment {
            Segment::Written(written) => written.text.chars().count(),
            Segment::Value { value, ty } => match (value, ty) {
                (Expr::Int { digits, .. }, _) => digits.len(),
                (Expr::Bool { value, .. }, _) => {
                    if *value {
                        4
                    } else {
                        5
                    }
                }
                (_, Type::Int) => INT_WIDTH,
                (_, Type::Bool) => {
                    if let Expr::Var { var, span } = value
                        && !booleans.contains(var)
                    {
                        booleans.push(*var);
                        if booleans.len() == FORMAT_STRINGS.len() + 1 {
                            diagnostics.push(too_many_booleans(*span));
                        }
                    }
                    BOOL_WIDTH
                }
            },
        };
    }
    if length > MAX_MESSAGE_CHARS {
        let widest = if text.segments.iter().any(|segment| {
            matches!(
                segment,
                Segment::Value {
                    value: Expr::Var { .. },
                    ..
                }
            )
        }) {
            " at most"
        } else {
            ""
        };
        let mut diagnostic = Diagnostic::error("message too long for AGI 2")
            .with_span(text.span)
            .with_note(format!(
                "this message shows{widest} {length} characters, and an AGI 2 message can \
                 show at most {MAX_MESSAGE_CHARS}"
            ))
            .with_note(
                "the original interpreter shows at most 19 lines of 30 characters, less one, \
                 and a longer message can stop it",
            );
        if !widest.is_empty() {
            diagnostic = diagnostic.with_note(format!(
                "an integer whose value is not known counts as {INT_WIDTH} characters, and a \
                 boolean as {BOOL_WIDTH}"
            ));
        }
        diagnostics.push(diagnostic);
    }
    diagnostics
}

fn too_many_booleans(span: Span) -> Diagnostic {
    Diagnostic::error("too many different booleans in one AGI 2 message")
        .with_span(span)
        .with_note(format!(
            "an AGI 2 message can show at most {} different booleans whose values are not \
             known when the game is compiled",
            FORMAT_STRINGS.len()
        ))
}

/// A part of a message, ready to encode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    /// Text shown as it is, written or the value of a binding that is
    /// known when the game is compiled.
    Text(String),
    /// `%vN`: the value of variable `N`.
    Var(u8),
    /// `%sN`: string `N`.
    Str(u8),
}

/// Encodes a message for AGI `print`, which treats `\` as an escape for
/// the next character, so each backslash is doubled. The interpreter reads
/// every digit after `%vN` or `%sN` as part of `N`, and a `|` after `%vN`
/// as the start of a width, so a digit or `|` that follows one is escaped.
/// Text containing `%` is rejected by [`check_text`] before encoding.
pub(super) fn encode(pieces: &[Piece]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut after_sequence = false;
    for piece in pieces {
        match piece {
            Piece::Text(text) => {
                debug_assert!(!text.contains('%'));
                for byte in text.bytes() {
                    if byte == b'\\' || (after_sequence && (byte.is_ascii_digit() || byte == b'|'))
                    {
                        out.push(b'\\');
                    }
                    out.push(byte);
                    after_sequence = false;
                }
            }
            Piece::Var(n) => {
                out.extend(format!("%v{n}").bytes());
                after_sequence = true;
            }
            Piece::Str(n) => {
                out.extend(format!("%s{n}").bytes());
                after_sequence = true;
            }
        }
    }
    out
}

/// Encodes text with no interpolations, as [`encode`] does.
pub(super) fn escape(text: &str) -> Vec<u8> {
    encode(&[Piece::Text(text.to_string())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Coordinate, Exit, Resource, Room, Stmt};

    fn room(name: &str, on_enter: Vec<Stmt>) -> Room {
        Room {
            name: name.to_string(),
            span: Span::new(0, 0),
            area: None,
            picture: None,
            exits: Vec::new(),
            bindings: Vec::new(),
            on_draw: Vec::new(),
            on_enter,
            on_key: Vec::new(),
            on_walk_end: Vec::new(),
            on_play_end: Vec::new(),
            on_object_walk_end: Vec::new(),
            on_touch: Vec::new(),
            on_command: Vec::new(),
            locals: Vec::new(),
        }
    }

    fn print(text: &str, start: usize) -> Stmt {
        Stmt::Print {
            text: Text::plain(text, start),
        }
    }

    fn exit(direction: Direction, room: usize) -> Exit {
        Exit {
            direction,
            room,
            span: Span::new(0, 0),
        }
    }

    fn quit() -> Stmt {
        Stmt::Quit {
            span: Span::new(0, 0),
        }
    }

    /// Lowers `game`, checking its views first as `compile_v2` does.
    fn lowered(game: &Game) -> Result<Resources, Vec<Diagnostic>> {
        let views: Vec<_> = game.views.iter().map(|v| view::check(v).ok()).collect();
        lower(game, &views)
    }

    /// A valid view: one loop with one 1 × 1 cel.
    const DOT: &[u8] = &[1, 1, 1, 0, 0, 7, 0, 1, 3, 0, 1, 1, 0, 0x41, 0];

    /// A valid view whose only cel is `width` by `height` pixels.
    fn cel_view(width: u8, height: u8) -> Vec<u8> {
        let mut data = vec![1, 1, 1, 0, 0, 7, 0, 1, 3, 0, width, height, 0];
        data.extend([0x41, 0].repeat(usize::from(height)));
        assert_eq!(view::validate(&data), Ok(()));
        data
    }

    fn view(data: &[u8], used: bool) -> Resource {
        Resource {
            data: data.to_vec(),
            ..picture("v", used)
        }
    }

    /// A position whose coordinates' literals are at 1000 and 1003.
    fn at(x: impl ToString, y: impl ToString) -> Option<Position> {
        Some(Position {
            x: Coordinate {
                digits: x.to_string(),
                span: Span::new(1000, 1001),
            },
            y: Coordinate {
                digits: y.to_string(),
                span: Span::new(1003, 1005),
            },
        })
    }

    /// Decodes a logic resource into its bytecode and decrypted messages.
    fn decode(resource: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
        let code_len = u16::from_le_bytes([resource[0], resource[1]]) as usize;
        let code = resource[2..2 + code_len].to_vec();
        let section = &resource[2 + code_len..];
        let count = section[0] as usize;
        let table = &section[3..3 + 2 * count];
        let mut text = section[3 + 2 * count..].to_vec();
        logic::xor(&mut text);
        let text_start = 2 + 2 * count;
        let messages = table
            .chunks(2)
            .map(|offset| {
                let offset = u16::from_le_bytes([offset[0], offset[1]]) as usize;
                let start = offset - text_start;
                let end = start + text[start..].iter().position(|&b| b == 0).unwrap();
                text[start..end].to_vec()
            })
            .collect();
        (code, messages)
    }

    /// A valid view whose loop 0 has cels of these widths and heights.
    fn cels_view(cels: &[(u8, u8)]) -> Vec<u8> {
        let mut table = vec![u8::try_from(cels.len()).unwrap()];
        let mut bodies = Vec::new();
        let mut offset = 1 + 2 * cels.len();
        for &(width, height) in cels {
            table.extend(u16::try_from(offset).unwrap().to_le_bytes());
            let mut cel = vec![width, height, 0];
            cel.extend([0x40 | width, 0].repeat(usize::from(height)));
            offset += cel.len();
            bodies.extend(cel);
        }
        let mut data = vec![1, 1, 1, 0, 0, 7, 0];
        data.extend(table);
        data.extend(bodies);
        assert_eq!(view::validate(&data), Ok(()));
        data
    }

    /// Checks and lowers `text`, whose view declarations may use the files
    /// in `files`, as `qvc` does.
    fn compile(text: &str, files: &[(&str, Vec<u8>)]) -> Result<Resources, Vec<Diagnostic>> {
        use crate::source::SourceFile;
        let file = SourceFile::new("t.qv", text);
        let program = crate::parser::parse_source(file).unwrap();
        let mut read = |_, path: &str| match files.iter().find(|(name, _)| *name == path) {
            Some((_, data)) => Ok(data.clone()),
            None => Err(std::io::Error::other("no such file")),
        };
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        match game {
            Some(game) => lowered(&game),
            None => Err(diagnostics),
        }
    }

    /// Whether `code` contains the encoding of `instrs`.
    fn contains(code: &[u8], instrs: &[Instr]) -> bool {
        let wanted = logic::encode(instrs).unwrap();
        code.windows(wanted.len()).any(|window| window == wanted)
    }

    /// The errors in a game with `items`, each with the source it is at, and
    /// at its first note's place, with that note.
    fn value_errors(items: &str) -> Vec<(String, String, Option<String>, String, String)> {
        let text = format!(
            "view v {{ file = \"v.agv\"; }} picture p {{ file = \"p.agp\"; }}\n\
             object ego {{ location = r; view = v; x = 80; y = 140; }}\n\
             room r {{ picture = p; }}\n{items}"
        );
        let files = [("v.agv", cel_view(7, 16)), ("p.agp", vec![0xFF])];
        let at = |span: Option<Span>| {
            span.map_or(String::new(), |span| text[span.start..span.end].to_string())
        };
        let errors = compile(&text, &files).err().unwrap_or_default();
        errors
            .into_iter()
            .map(|error| {
                let note = error.notes[0].clone();
                let (used, place) = (note.message, at(note.span));
                (error.message, at(error.span), error.label, used, place)
            })
            .collect()
    }

    #[test]
    fn errors_in_values_given_to_traits_are_at_the_values() {
        let long = |c: char| format!("\"{}\"", c.to_string().repeat(600));
        let (one, two) = (long('b'), long('c'));
        let range = Some("must be from 0 to 153");
        // What a trait does with `self.v`, the values two objects give it,
        // and the error in each, with its label and where it is used.
        for (does, [first, second], message, label, place) in [
            (
                "location = r; x = self.v; y = 100; view = v;",
                ["170", "171"],
                "`x` is out of range for AGI",
                range,
                "self.v",
            ),
            (
                "view = v; method m() { self.move_to(r, self.v, 100); }",
                ["170", "171"],
                "the column given to `move_to` is out of range for AGI",
                range,
                "self.v",
            ),
            // The same value, given twice.
            (
                "method m() { ego.move_to(r, self.v, 100); }",
                ["170", "170"],
                "the column given to `ego.move_to` is out of range for AGI",
                range,
                "self.v",
            ),
            (
                "method m() { ego.walk(east, 9, self.v); }",
                ["0", "0"],
                "the step given to `ego.walk` must be at least 1",
                None,
                "self.v",
            ),
            (
                "method m() { print(self.v); }",
                [&one, &two],
                "message too long for AGI 2",
                None,
                "self.v",
            ),
            (
                "name = self.v;",
                [&one, &two],
                "this inventory name is 600 characters long, which is too long for AGI",
                None,
                "self.v",
            ),
        ] {
            let ty = if first.starts_with('"') {
                "string"
            } else {
                "integer"
            };
            let items = format!(
                "trait T {{ property v : {ty}; {does} }}\n\
                 object one : T {{ v = {first}; words = \"one\"; }}\n\
                 object two : T {{ v = {second}; words = \"two\"; }}"
            );
            let expected = [("one", first), ("two", second)].map(|(name, value)| {
                (
                    message.to_string(),
                    value.to_string(),
                    label.map(str::to_string),
                    format!("`v` of object `{name}` is used here"),
                    place.to_string(),
                )
            });
            assert_eq!(value_errors(&items), expected, "{does}");
        }
        // The message has the word.
        let items = format!(
            "trait T {{ property v : string; words = self.v; }}\n\
             object one : T {{ v = {one}; }} object two : T {{ v = {two}; }}"
        );
        let found: Vec<_> = value_errors(&items)
            .into_iter()
            .map(|e| (e.1, e.3))
            .collect();
        let used = |name: &str| format!("`v` of object `{name}` is used here");
        assert_eq!(found, [(one, used("one")), (two, used("two"))]);
    }

    #[test]
    fn errors_worked_out_from_values_given_to_traits() {
        // The value is not what is out of range, so the note says what is.
        for (body, place) in [
            ("ego.move_to(r, self.v + 1, 100);", "self.v + 1"),
            ("ego.move_to(r, 1 + (self.v), 100);", "1 + (self.v)"),
            ("let $x = self.v + 1; ego.move_to(r, $x, 100);", "$x"),
            ("ego.move_to(r, self.$first, 100);", "self.$first"),
        ] {
            let items = format!(
                "trait T {{ property v : integer; let $first = self.v + 1; method m() {{ {body} }} }}\n\
                 object one : T {{ v = 153; }} object two : T {{ v = 154; }} object ok : T {{ v = 9; }}"
            );
            let expected = [("one", "153"), ("two", "154")].map(|(name, value)| {
                (
                    "the column given to `ego.move_to` is out of range for AGI".to_string(),
                    value.to_string(),
                    None,
                    format!("`v` of object `{name}` is used here: must be from 0 to 153"),
                    place.to_string(),
                )
            });
            assert_eq!(value_errors(&items), expected, "{body}");
        }
        // Whatever is done with the value on the way.
        for (body, message, given, place, says) in [
            (
                "let $x = self.v; ego.move_to(r, $x + 1, 100);",
                "the column given to `ego.move_to` is out of range for AGI",
                "153",
                "$x + 1",
                "must be from 0 to 153",
            ),
            (
                "let $x = self.v; let $y = $x + 1; let $z = 1 + $y; ego.move_to(r, $z * 2, 100);",
                "the column given to `ego.move_to` is out of range for AGI",
                "76",
                "$z * 2",
                "must be from 0 to 153",
            ),
            (
                "let $x = self.v; ego.move_to(r, $x + 100, 100);",
                "integer out of range for AGI",
                "200",
                "$x + 100",
                "this works out to 300",
            ),
            (
                "let $x = self.v; let $y = $x - 1; ego.move_to(r, 6 / $y, 100);",
                "division by zero",
                "1",
                "$y",
                "this is always 0",
            ),
            (
                "let $x = self.v; $n /= $x - 1;",
                "division by zero",
                "1",
                "$x - 1",
                "this is always 0",
            ),
        ] {
            let items = format!(
                "trait T {{ property v : integer; var $n = 1; method m() {{ {body} }} }}\n\
                 object one : T {{ v = {given}; }} object two : T {{ v = {given}; }}"
            );
            let expected = ["one", "two"].map(|name| {
                (
                    message.to_string(),
                    given.to_string(),
                    None,
                    format!("`v` of object `{name}` is used here: {says}"),
                    place.to_string(),
                )
            });
            assert_eq!(value_errors(&items), expected, "{body}");
        }
        // A step has no label.
        let items = "trait T { property v : integer; method m() { let $x = self.v; ego.walk(east, 9, $x - 1); } }\n\
                     object one : T { v = 1; } object two : T { v = 1; }";
        let found: Vec<_> = value_errors(items)
            .into_iter()
            .map(|e| (e.1, e.3))
            .collect();
        let used = |name: &str| {
            (
                "1".to_string(),
                format!("`v` of object `{name}` is used here"),
            )
        };
        assert_eq!(found, [used("one"), used("two")]);
        // One that a trait gives is one error, however many objects have it.
        let items = "trait T { property v : integer = 170; method m() { ego.move_to(r, self.v, 100); } }\n\
                     object one : T {} object two : T {}";
        let errors = value_errors(items);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].1, "170");
        assert_eq!(errors[0].3, "`v` of trait `T` is used here");
        // One written in the trait's own statement is there.
        let items = "trait T { method m() { ego.move_to(r, 170, 100); } } object one : T {}";
        let errors = value_errors(items);
        assert_eq!(errors.len(), 1);
        assert_eq!(
            (errors[0].1.as_str(), errors[0].2.as_deref()),
            ("170", Some("must be from 0 to 153"))
        );
        assert!(errors[0].3.starts_with("on AGI"));
    }

    #[test]
    fn errors_worked_out_from_several_values_given_to_traits() {
        // Any of them may be the wrong one, so the error is not at the first.
        let errors = |body: &str, objects: &str| -> Vec<(String, Vec<String>)> {
            let text = format!(
                "view v {{ file = \"v.agv\"; }} picture p {{ file = \"p.agp\"; }}\n\
                 object ego {{ location = r; view = v; x = 80; y = 140; }} room r {{ picture = p; }}\n\
                 trait T {{ property base : integer = 10; property more : integer = 3; method m() {{ {body} }} }}\n\
                 {objects}"
            );
            let files = [("v.agv", cel_view(7, 16)), ("p.agp", vec![0xFF])];
            let errors = compile(&text, &files).err().unwrap_or_default();
            let source = |span: Span| text[span.start..span.end].to_string();
            errors
                .into_iter()
                .map(|error| {
                    let notes = error.notes.iter();
                    let notes = notes.filter_map(|note| {
                        Some(format!("{}: {}", note.message, source(note.span?)))
                    });
                    (source(error.span.unwrap()), notes.collect())
                })
                .collect()
        };
        let base = "`base` of trait `T` is given here: 10".to_string();
        let more =
            |name: &str, value: u8| format!("`more` of object `{name}` is given here: {value}");
        // They share a default. Each has an error, even with equal values.
        let objects = "object one : T { more = 150; } object two : T { more = 151; }\n\
                       object six : T { more = 150; } object ok : T { more = 9; }";
        for (body, at) in [
            (
                "ego.move_to(r, self.base + self.more, 100);",
                "self.base + self.more",
            ),
            (
                "let $x = self.more; let $y = self.base; ego.move_to(r, $x + 0 + $y, 100);",
                "$x + 0 + $y",
            ),
            // Each of them is in it once.
            (
                "let $x = self.base + self.more; ego.move_to(r, $x + self.base - self.base, 100);",
                "$x + self.base - self.base",
            ),
        ] {
            let expected = [("one", 150), ("two", 151), ("six", 150)]
                .map(|(name, value)| (at.to_string(), vec![base.clone(), more(name, value)]));
            assert_eq!(errors(body, objects), expected, "{body}");
        }
        // While it is folded too.
        let expected = [("one", 150), ("two", 151), ("six", 150)].map(|(name, value)| {
            (
                "self.base - self.more".to_string(),
                vec![base.clone(), more(name, value)],
            )
        });
        assert_eq!(
            errors("ego.move_to(r, self.base - self.more, 100);", objects)[..3],
            expected
        );
        // Objects with nothing but the traits' values have the same error.
        assert_eq!(
            errors(
                "ego.move_to(r, self.base * self.more * 8, 100);",
                "object a : T {} object b : T {}"
            ),
            [(
                "self.base * self.more * 8".to_string(),
                vec![base, "`more` of trait `T` is given here: 3".to_string()],
            )]
        );
    }

    #[test]
    fn one_value_used_in_two_ways_has_an_error_for_each() {
        // Two objects whose views are 7 and 20 pixels wide go to one column.
        let text = "view v { file = \"v.agv\"; } view w { file = \"w.agv\"; } picture p { file = \"p.agp\"; }\n\
             object ego { location = r; view = v; x = 80; y = 140; } room r { picture = p; }\n\
             unmanaged object thin { view = v; } unmanaged object wide { view = w; }\n\
             trait T { property at : integer; method m() { thin.show(self.at, 100); wide.show(self.at, 100); } }\n\
             object a : T { at = 170; }";
        let files = [
            ("v.agv", cel_view(7, 16)),
            ("w.agv", cel_view(20, 16)),
            ("p.agp", vec![0xFF]),
        ];
        // Its method is copied to where it is called, which repeats them.
        for text in [
            text.to_string(),
            text.replace(
                "picture = p; }",
                "picture = p; on enter { a.m(); a.m(); } }",
            ),
        ] {
            let errors = compile(&text, &files).err().unwrap();
            let found: Vec<_> = errors
                .iter()
                .map(|error| {
                    let at = error.span.unwrap();
                    (&text[at.start..at.end], error.label.as_deref().unwrap())
                })
                .collect();
            assert_eq!(
                found,
                [
                    ("170", "must be from 0 to 153"),
                    ("170", "must be from 0 to 140")
                ]
            );
            let used: Vec<_> = errors
                .iter()
                .map(|error| error.notes[0].span.unwrap())
                .collect();
            assert_ne!(used[0], used[1]);
        }
    }

    /// A game for the area transition matrix. Rooms are numbered from 1:
    /// `top` 1, `a1` 2, `b1` 3, `b2` 4, `a2` 5 and `c1` 6. Exits go north
    /// (1), east (2), south (3) and west (4).
    const AREAS: &str = "object ego { location = START; }
        var $g = 0;
        room top {
            east = a1;
            let $seen = $g;
            on enter { print(\"top\"); if $seen == 5 { print(\"top sees 5\"); } }
        }
        area outer {
            var $visits = 0;
            on enter { $visits += 1; print(\"enter outer\"); }
            on exit { if $g == 5 { print(\"exit outer sees 5\"); } print(\"exit outer\"); }
            room a1 { north = a1; east = b1; south = a2; west = top; on enter { print(\"a1\"); } }
            area inner {
                var $n = 10;
                let $snap = $visits;
                on enter {
                    print(\"enter inner\");
                    if $snap == 0 { print(\"snap 0\"); }
                    if $snap == 1 { print(\"snap 1\"); }
                    if $visits == 1 { print(\"visits 1\"); }
                }
                on exit {
                    if $n == 11 { print(\"exit inner n 11\"); }
                    $g = 5;
                    print(\"exit inner\");
                }
                room b1 {
                    north = b2; east = c1; south = top; west = a1;
                    on enter { print(\"b1\"); if $n == 10 { print(\"n 10\"); } }
                }
                room b2 { south = b1; on enter { $n += 1; print(\"b2\"); } }
            }
            room a2 { north = a1; on enter { print(\"a2\"); } }
        }
        area other {
            on enter { print(\"enter other\"); }
            on exit { $g = 0; print(\"exit other\"); }
            room c1 { west = b1; on enter { print(\"c1\"); } }
        }
        area empty { on enter { print(\"never\"); } }";

    fn machine(start: &str) -> super::super::sim::Machine {
        let resources = compile(&AREAS.replace("START", start), &[]).unwrap();
        let mut machine = super::super::sim::Machine::new(resources.logics);
        machine.settle();
        machine
    }

    #[test]
    fn area_transitions() {
        use super::super::sim::Event;
        let (north, east, south, west) = (1, 2, 3, 4);
        // Starting in nested areas enters each, outermost first, then the
        // room. Both areas initialize their bindings before either `on
        // enter` runs: the inner area's `$snap` is taken before the outer
        // area's `on enter` counts the visit, which the inner area's `on
        // enter` then sees.
        let mut game = machine("b1");
        assert_eq!(
            game.printed(),
            [
                "enter outer",
                "enter inner",
                "snap 0",
                "visits 1",
                "b1",
                "n 10"
            ]
        );
        // Within an area, no area handlers run, and its bindings are kept.
        game.walk(north);
        assert_eq!(game.printed(), ["b2"]);
        game.walk(south);
        assert_eq!(game.printed(), ["b1"]);
        // Leaving the inner area runs its `on exit`, which sees its live
        // bindings, while the old room is still shown: before the next
        // picture is drawn.
        game.walk(west);
        assert_eq!(
            game.take(),
            [
                Event::Print("exit inner n 11".into()),
                Event::Print("exit inner".into()),
                Event::Print("a1".into())
            ]
        );
        // A self-transition runs no area handlers.
        game.walk(north);
        assert_eq!(game.printed(), ["a1"]);
        // Entering the inner area again initializes its bindings afresh;
        // the outer area's are kept, so its `on enter` does not run.
        game.walk(east);
        // `$snap` sees the kept count.
        assert_eq!(
            game.printed(),
            ["enter inner", "snap 1", "visits 1", "b1", "n 10"]
        );
        // Across nesting depths, into a sibling area: exits innermost
        // first, each seeing the effects of the one before, then enters.
        game.walk(east);
        assert_eq!(
            game.printed(),
            [
                "exit inner",
                "exit outer sees 5",
                "exit outer",
                "enter other",
                "c1"
            ]
        );
        // And back: the outer area is entered afresh, so `$visits` is 1
        // again.
        game.walk(west);
        assert_eq!(
            game.printed(),
            [
                "exit other",
                "enter outer",
                "enter inner",
                "snap 0",
                "visits 1",
                "b1",
                "n 10"
            ]
        );
        // Leaving every area for a top-level room, whose initializer sees
        // what the exit handlers did.
        game.walk(south);
        assert_eq!(
            game.printed(),
            [
                "exit inner",
                "exit outer sees 5",
                "exit outer",
                "top",
                "top sees 5"
            ]
        );
        game.walk(east);
        assert_eq!(game.printed(), ["enter outer", "a1"]);
        game.walk(south);
        assert_eq!(game.printed(), ["a2"]);
    }

    #[test]
    fn area_transitions_and_drawing() {
        use super::super::sim::Event::{Draw, Picture, Print, ShowPic};
        // The order of what is drawn and printed: exit handlers run before
        // the destination's picture is drawn; the destination's picture and
        // `ego` are shown before an area's `on enter`, which comes before
        // the room's.
        let text = "object ego { location = a; view = v; x = 70; y = 100; }\n\
                    view v { file = \"v.agv\"; }\n\
                    unmanaged object crab { view = v; }\n\
                    picture pa { file = \"a.agp\"; }\n\
                    picture pb { file = \"b.agp\"; }\n\
                    area shore { \
                        on enter { crab.show(10, 50); print(\"enter shore\"); } \
                        on exit { print(\"exit shore\"); } \
                        room a { picture = pa; east = b; on enter { print(\"room a\"); } } \
                    }\n\
                    room b { picture = pb; west = a; on enter { print(\"room b\"); } }";
        let files = [
            ("v.agv", DOT.to_vec()),
            ("a.agp", vec![0xF0, 1, 0xFF]),
            ("b.agp", vec![0xF0, 2, 0xFF]),
        ];
        let resources = compile(text, &files).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        let print = |text: &str| Print(text.into());
        assert_eq!(
            game.take(),
            [
                Picture(0),
                Draw(0),
                ShowPic,
                Draw(1),
                print("enter shore"),
                print("room a")
            ]
        );
        game.walk(2);
        assert_eq!(
            game.take(),
            [
                print("exit shore"),
                Picture(1),
                Draw(0),
                ShowPic,
                print("room b")
            ]
        );
        game.walk(4);
        assert_eq!(
            game.take(),
            [
                Picture(0),
                Draw(0),
                ShowPic,
                Draw(1),
                print("enter shore"),
                print("room a")
            ]
        );
    }

    /// A game whose caves choose their pictures by candlelight. Pictures
    /// are numbered `lit` 0, `dark` 1, `sand` 2, and the black picture 3.
    const CANDLE: &str = "object ego { location = cove; view = v; x = 70; y = 100; }
        view v { file = \"v.agv\"; }
        picture lit { file = \"lit.agp\"; }
        picture dark { file = \"dark.agp\"; }
        picture sand { file = \"sand.agp\"; }
        room cove { picture = sand; east = mouth; on enter { print(\"cove\"); } }
        area caves {
            var $candle = 2;
            on enter { if $candle == 2 { print(\"fresh\"); } }
            on exit { picture = sand; print(\"leaving\"); }
            room mouth {
                west = cove; east = pool;
                on draw { if $candle == 0 { picture = dark; } else { picture = lit; } }
                on enter { if $candle > 0 { picture = lit; } print(\"mouth\"); }
            }
            room pool {
                picture = lit; west = mouth;
                on draw { if $candle == 0 { picture = dark; } }
                on enter {
                    if $candle > 0 {
                        $candle -= 1;
                        if $candle == 0 { picture = dark; print(\"out\"); }
                    }
                }
            }
        }";

    fn candle_game() -> super::super::sim::Machine {
        let files = [
            ("v.agv", DOT.to_vec()),
            ("lit.agp", vec![0xF0, 1, 0xFF]),
            ("dark.agp", vec![0xF0, 2, 0xFF]),
            ("sand.agp", vec![0xF0, 3, 0xFF]),
        ];
        let resources = compile(CANDLE, &files).unwrap();
        assert_eq!(resources.pictures.len(), 4);
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        game
    }

    #[test]
    fn choosing_and_changing_pictures() {
        use super::super::sim::Event::{Draw, Picture, Print, ShowPic};
        let (lit, dark, sand) = (Picture(0), Picture(1), Picture(2));
        let print = |text: &str| Print(text.into());
        let (east, west) = (2, 4);
        let mut game = candle_game();
        assert_eq!(game.take(), [sand.clone(), Draw(0), ShowPic, print("cove")]);
        // Entering the caves initializes the candle before the mouth's `on
        // draw` chooses a picture for it, without a default: only the
        // chosen picture is drawn. Assigning the picture already shown
        // does nothing.
        game.walk(east);
        assert_eq!(
            game.take(),
            [
                lit.clone(),
                Draw(0),
                ShowPic,
                print("fresh"),
                print("mouth")
            ]
        );
        game.walk(east);
        assert_eq!(game.take(), [lit.clone(), Draw(0), ShowPic]);
        game.walk(west);
        game.take();
        // The candle goes out: the pool goes dark before the message.
        game.walk(east);
        assert_eq!(
            game.take(),
            [
                lit.clone(),
                Draw(0),
                ShowPic,
                dark.clone(),
                ShowPic,
                print("out")
            ]
        );
        let saved = game.save();
        // With the candle out, both rooms are dark from their first frame.
        game.walk(west);
        assert_eq!(
            game.take(),
            [dark.clone(), Draw(0), ShowPic, print("mouth")]
        );
        game.walk(east);
        assert_eq!(game.take(), [dark.clone(), Draw(0), ShowPic]);
        // An area's `on exit` changes the picture of the room being left,
        // before the next room is drawn.
        game.walk(west);
        game.take();
        game.walk(west);
        assert_eq!(
            game.take(),
            [
                sand.clone(),
                ShowPic,
                print("leaving"),
                sand.clone(),
                Draw(0),
                ShowPic,
                print("cove")
            ]
        );
        // A new trip has a new candle, so the mouth is lit.
        game.walk(east);
        assert_eq!(
            game.take(),
            [
                lit.clone(),
                Draw(0),
                ShowPic,
                print("fresh"),
                print("mouth")
            ]
        );
        // Restoring runs no handlers, and shows the picture on the screen
        // when the game was saved: the interpreter draws each picture the
        // visit drew again, off the screen, and shows only the last.
        game.restore(&saved);
        assert_eq!(game.room(), 3);
        assert_eq!(game.take(), [lit.clone(), dark.clone(), ShowPic]);
        game.walk(west);
        assert_eq!(game.take(), [dark, Draw(0), ShowPic, print("mouth")]);
        // Restarting starts again in the cove, and the caves are lit.
        game.restart();
        game.take();
        game.walk(east);
        assert_eq!(
            game.take(),
            [lit, Draw(0), ShowPic, print("fresh"), print("mouth")]
        );
    }

    #[test]
    fn on_draw_bindings_and_errors() {
        use super::super::sim::Event::Print;
        // `on draw` sees the bindings of the areas being entered, and what
        // it assigns is seen by their `on enter` and the room's bindings.
        let text = "object ego { location = r; }
            area a {
                var $n = 1;
                on enter { if $n == 5 { print(\"area sees 5\"); } }
                room r {
                    let $m = $n;
                    on draw { if $n == 1 { $n = 5; } }
                    on enter { if $m == 5 { print(\"room sees 5\"); } }
                }
            }";
        let mut game = super::super::sim::Machine::new(compile(text, &[]).unwrap().logics);
        game.settle();
        assert_eq!(game.printed(), ["area sees 5", "room sees 5"]);
        // A division by zero in `on draw` is reported, and the game quits,
        // before the room is shown.
        let text = "object ego { location = r; }
            picture p { file = \"p.agp\"; }
            room r {
                picture = p;
                on draw { var $zero = 0; let $q = 10 / $zero; }
                on enter { print(\"never\"); }
            }";
        let resources = compile(text, &[("p.agp", vec![0xF0, 1, 0xFF])]).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        assert_eq!(game.take(), [Print(code::DIVISION_BY_ZERO.into())]);
    }

    #[test]
    fn picture_changes_fit_the_script_buffer() {
        // A visit records the room's logic, its first picture and `ego`'s
        // view, 5 entries, and 3 for each picture change: 15 changes fill
        // the 50 entries of the script buffer. An `if` counts its branch
        // with the most.
        let changes = "picture = dark; picture = lit; ".repeat(6)
            + "picture = dark; \
               if $g == 0 { picture = lit; picture = dark; } else { picture = lit; }";
        let game = |exit: &str| {
            format!(
                "object ego {{ location = r; view = v; x = 70; y = 100; }}
                 view v {{ file = \"v.agv\"; }}
                 picture lit {{ file = \"lit.agp\"; }}
                 picture dark {{ file = \"dark.agp\"; }}
                 var $g = 0;
                 area a {{
                     on exit {{ {exit} }}
                     room r {{ picture = lit; east = s; on enter {{ {changes} }} }}
                 }}
                 room s {{ west = r; }}"
            )
        };
        let files = [
            ("v.agv", DOT.to_vec()),
            ("lit.agp", vec![0xF0, 1, 0xFF]),
            ("dark.agp", vec![0xF0, 2, 0xFF]),
        ];
        let resources = compile(&game(""), &files).unwrap();
        let mut machine = super::super::sim::Machine::new(resources.logics);
        machine.settle();
        assert_eq!(machine.most_script, SCRIPT_SIZE);
        // A change in the `on exit` of an area an exit leaves counts too.
        let errors = compile(&game("picture = dark;"), &files).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(
            messages,
            ["room `r` may change its picture too many times for AGI"]
        );
        assert!(errors[0].notes[1].message.contains("may record 53"));
    }

    #[test]
    fn script_buffer_counts_each_view_once() {
        // `ego`'s view, and four objects whose views are shared or not,
        // with 14 picture changes: 1 + 3 + 4 + 42 = 50 entries if two
        // objects share a view, and 51 if they do not.
        let changes = "picture = dark; picture = lit; ".repeat(7);
        let game = |b_view: &str| {
            format!(
                "object ego {{ location = r; view = v; x = 70; y = 100; }}
                 view v {{ file = \"v.agv\"; }}
                 view w {{ file = \"v.agv\"; }}
                 view x {{ file = \"v.agv\"; }}
                 view y {{ file = \"v.agv\"; }}
                 view z {{ file = \"v.agv\"; }}
                 unmanaged object a {{ view = w; }}
                 unmanaged object b {{ view = {b_view}; }}
                 unmanaged object c {{ view = x; }}
                 unmanaged object d {{ view = y; }}
                 picture lit {{ file = \"lit.agp\"; }}
                 picture dark {{ file = \"dark.agp\"; }}
                 room r {{
                     picture = lit;
                     on enter {{
                         a.show(10, 50); b.show(20, 50); c.show(30, 50); d.show(40, 50);
                         {changes}
                     }}
                 }}"
            )
        };
        let files = [
            ("v.agv", DOT.to_vec()),
            ("lit.agp", vec![0xF0, 1, 0xFF]),
            ("dark.agp", vec![0xF0, 2, 0xFF]),
        ];
        // `z` is unused when `b` shares `a`'s view, which is only a warning.
        let resources = compile(&game("w"), &files).unwrap();
        let mut machine = super::super::sim::Machine::new(resources.logics);
        machine.settle();
        assert_eq!(machine.most_script, SCRIPT_SIZE);
        let errors = compile(&game("z"), &files).unwrap_err();
        assert_eq!(
            errors[0].message,
            "room `r` may change its picture too many times for AGI"
        );
        assert!(errors[0].notes[1].message.contains("may record 51"));
    }

    #[test]
    fn picture_numbers_are_limited() {
        // AGI numbers pictures from 0 to 255, including the black picture
        // `qvc` adds for rooms without one.
        let game = |count: usize, declared: bool| {
            let decls: String = (0..count)
                .map(|i| format!("picture p{i} {{ file = \"p.agp\"; }}\n"))
                .collect();
            let first = usize::from(declared);
            let assigned: String = (first..count)
                .map(|i| format!("picture = p{i}; "))
                .collect();
            let picture = if declared { "picture = p0;" } else { "" };
            format!(
                "object ego {{ location = r; }}\n{decls}\
                 room r {{ {picture} on draw {{ {assigned} }} }}"
            )
        };
        let files = [("p.agp", vec![0xF0, 1, 0xFF])];
        // Every room declares a picture, so there is no black one.
        assert_eq!(
            compile(&game(256, true), &files).unwrap().pictures.len(),
            256
        );
        // 255 pictures and the black one.
        assert_eq!(
            compile(&game(255, false), &files).unwrap().pictures.len(),
            256
        );
        for (count, declared, at) in [(257, true, 256), (256, false, 255)] {
            let text = game(count, declared);
            let errors = compile(&text, &files).unwrap_err();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert_eq!(errors[0].message, "too many pictures for AGI");
            let path = text.match_indices("\"p.agp\"").nth(at).unwrap().0;
            assert_eq!(errors[0].span.unwrap().start, path);
            assert_eq!(errors[0].notes[0].message.contains("black"), !declared);
        }
    }

    #[test]
    fn pictureless_rooms_fall_back_to_black() {
        use super::super::sim::Event::{Picture, ShowPic};
        // A room without a declared picture, whose `on draw` chooses the
        // only picture on its first visit and none on its second, shows
        // the black picture then, not the last picture shown. Pictures are
        // `p` 0 and black 1.
        let text = "object ego { location = r; }
            picture p { file = \"p.agp\"; }
            var $first = true;
            room r { east = s; on draw { if $first { picture = p; } } }
            room s { west = r; on enter { $first = false; } }";
        let resources = compile(text, &[("p.agp", vec![0xF0, 1, 0xFF])]).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        assert_eq!(game.take(), [Picture(0), ShowPic]);
        game.walk(2);
        assert_eq!(game.take(), [Picture(1), ShowPic]);
        game.walk(4);
        assert_eq!(game.take(), [Picture(1), ShowPic]);
    }

    #[test]
    fn restoring_and_self_transitions_keep_the_picture_rules() {
        use super::super::sim::Event::{Picture, Print, ShowPic};
        // Pictures are `lit` 0 and `dark` 1.
        let text = "object ego { location = r; }
            picture lit { file = \"lit.agp\"; }
            picture dark { file = \"dark.agp\"; }
            var $visits = 0;
            area a {
                on exit { picture = dark; print(\"bye\"); }
                room r {
                    picture = lit; north = r; east = s;
                    on draw { $visits += 1; if $visits == 1 { picture = dark; } }
                    on enter {
                        if $visits == 1 { print(\"first\"); }
                        if $visits == 2 { print(\"second\"); }
                    }
                }
            }
            room s { picture = lit; }";
        let files = [
            ("lit.agp", vec![0xF0, 1, 0xFF]),
            ("dark.agp", vec![0xF0, 2, 0xFF]),
        ];
        let resources = compile(text, &files).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        let print = |text: &str| Print(text.into());
        assert_eq!(game.take(), [Picture(1), ShowPic, print("first")]);
        let saved = game.save();
        // A self-transition starts from the declared picture again and runs
        // `on draw` again, which chooses nothing this time.
        game.walk(1);
        assert_eq!(game.take(), [Picture(0), ShowPic, print("second")]);
        // Restoring keeps the picture on the screen and the bindings `on
        // draw` assigned, without running it again: the next visit is the
        // second, not the third.
        game.restore(&saved);
        assert_eq!(game.take(), [Picture(1), ShowPic]);
        assert_eq!(game.vars[usize::from(PICTURE_VAR)], 1);
        game.walk(1);
        assert_eq!(game.take(), [Picture(0), ShowPic, print("second")]);
        // After restoring, assigning the picture on the screen draws
        // nothing: leaving the area assigns `dark`, which is shown.
        game.restore(&saved);
        game.take();
        game.walk(2);
        assert_eq!(game.take(), [print("bye"), Picture(0), ShowPic]);
    }

    #[test]
    fn tutorial_chapter_7_plays_as_described() {
        use super::super::sim::Event;
        // Chapter 7 of the tutorial demonstrates area lifetimes with a
        // candle in the caves, which are dark when it is out; this plays it
        // as its README describes.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/tutorial/07-into-the-caves");
        let text = std::fs::read_to_string(dir.join("island.qv")).unwrap();
        let files: Vec<(&str, Vec<u8>)> = [
            "art/beach.agp",
            "art/cove.agp",
            "art/cave_mouth.agp",
            "art/dark_cave_mouth.agp",
            "art/underground_pool.agp",
            "art/dark_underground_pool.agp",
            "art/ego.agv",
            "art/crab.agv",
            "art/gull.agv",
        ]
        .into_iter()
        .map(|file| (file, std::fs::read(dir.join(file)).unwrap()))
        .collect();
        let resources = compile(&text, &files).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;
        // The pictures, numbered in declaration order, and what the
        // player sees: pictures as they are shown, and messages.
        const NAMES: [&str; 6] = ["beach", "cove", "mouth", "dark mouth", "pool", "dark pool"];
        const MOUTH: &str = "Daylight from the cove falls on the walls of the cave. \
                             A passage leads on into the dark.";
        const DARK_MOUTH: &str =
            "Without your candle, only the daylight from the cove shows you the way out.";
        const STILL: &str =
            "A still, black pool fills the cavern. Drops of water fall into it from the roof.";
        const BRIMMING: &str = "The sea has found a way in: the pool is brimming, \
                                and rises and falls with the waves.";
        const OUT: &str = "Your candle gutters and goes out. In the dark, you hear water lapping.";
        const PITCH: &str =
            "It is pitch dark. Somewhere in front of you, water laps against the rock.";
        // Each picture shown, as `[name]`, and each message, in order. A
        // picture drawn but not shown, before another is drawn, would
        // appear as `(name)`.
        let seen = |events: Vec<Event>| {
            let mut seen = Vec::new();
            let mut drawn = None;
            for event in events {
                match event {
                    Event::Picture(number) => {
                        if let Some(previous) = drawn.replace(number) {
                            seen.push(format!("({})", NAMES[usize::from(previous)]));
                        }
                    }
                    Event::ShowPic => {
                        if let Some(number) = drawn.take() {
                            seen.push(format!("[{}]", NAMES[usize::from(number)]));
                        }
                    }
                    Event::Print(text) => seen.push(text),
                    Event::Draw(_) | Event::Inventory(_) => {}
                }
            }
            seen
        };
        let walk = |game: &mut super::super::sim::Machine, edge: u8| {
            game.walk(edge);
            seen(game.take())
        };
        // The beach, then the cove, which turns the tide from out to
        // coming in.
        walk(&mut game, RIGHT);

        // The first trip: the candle lasts three visits to the pool, and
        // moving between the cave rooms runs none of the caves' handlers.
        assert_eq!(
            walk(&mut game, RIGHT),
            [
                "[mouth]",
                "You light the candle you brought with you, and step into the dark.",
                MOUTH
            ]
        );
        assert_eq!(walk(&mut game, RIGHT), ["[pool]", STILL]);
        assert_eq!(walk(&mut game, LEFT), ["[mouth]", MOUTH]);
        assert_eq!(
            walk(&mut game, RIGHT),
            ["[pool]", STILL, "Your candle is burning low."]
        );
        assert_eq!(walk(&mut game, LEFT), ["[mouth]", MOUTH]);
        // The candle goes out: the pool goes dark before the message.
        assert_eq!(walk(&mut game, RIGHT), ["[pool]", "[dark pool]", OUT]);
        let saved = game.save();
        // Without the candle, both rooms are dark from the start.
        assert_eq!(walk(&mut game, LEFT), ["[dark mouth]", DARK_MOUTH]);
        assert_eq!(walk(&mut game, RIGHT), ["[dark pool]", PITCH]);
        assert_eq!(walk(&mut game, LEFT), ["[dark mouth]", DARK_MOUTH]);
        // Leaving with the candle out, over the dark cave mouth; the cove
        // turns the tide to high.
        let cove = walk(&mut game, LEFT);
        assert_eq!(cove[0], "You stumble out into the daylight, blinking.");
        assert_eq!(cove[1], "[cove]");
        assert!(cove[2].starts_with("The tide is coming in."));

        // The second trip: the island still counts trips, the candle is
        // new, so the caves are lit, and the pool sees the island's tide,
        // now high.
        assert_eq!(
            walk(&mut game, RIGHT),
            [
                "[mouth]",
                "You light a new candle for trip 2 into the caves, and step into the dark again.",
                MOUTH
            ]
        );
        assert_eq!(walk(&mut game, RIGHT), ["[pool]", BRIMMING]);
        assert_eq!(walk(&mut game, LEFT), ["[mouth]", MOUTH]);
        // Leaving with the candle still lit.
        let cove = walk(&mut game, LEFT);
        assert_eq!(
            cove[0],
            "You blow out your candle, and step out into the daylight."
        );
        assert!(cove[2].starts_with("The tide is high."));

        // Restoring the game saved when the candle went out shows the dark
        // pool, drawing the lit one only off the screen, and runs nothing.
        game.restore(&saved);
        assert_eq!(seen(game.take()), ["(pool)", "[dark pool]"]);
        game.walk(LEFT);
        assert_eq!(seen(game.take()), ["[dark mouth]", DARK_MOUTH]);
    }

    #[test]
    fn tutorial_chapter_8_charts_the_island() {
        // Chapter 8 splits chapter 7's game across files, and adds a chart
        // in a file of its own, which reopens the island, the caves and
        // their rooms. This plays its first trip, as its README describes.
        let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/tutorial/08-charting-the-island/island.qv");
        let bytes = std::fs::read(&main).unwrap();
        let (mut host, identity) = crate::FsHost::new(&main).unwrap();
        let main = crate::load::Main {
            name: "island.qv",
            identity,
            bytes: &bytes,
        };
        let (game, report) =
            crate::check_program(main, &mut host, &mut crate::read_bounded(1 << 20));
        let game = game.unwrap_or_else(|| panic!("{}", report.render()));
        assert!(report.diagnostics.is_empty(), "{}", report.render());
        let resources = lowered(&game).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;
        // Each place is charted on the first visit, after its own messages.
        let beach = game.printed();
        assert_eq!(beach.len(), 3);
        assert_eq!(
            beach[2],
            "You sketch the beach and the headland on your chart. Places charted: 1 of 4."
        );
        game.walk(RIGHT);
        let cove = game.printed();
        assert_eq!(
            cove.last().unwrap(),
            "You add the cove and its rock pool to your chart. Places charted: 2 of 4."
        );
        game.walk(RIGHT);
        assert_eq!(
            game.printed(),
            [
                "You light the candle you brought with you, and step into the dark.",
                "Daylight from the cove falls on the walls of the cave. A passage leads on into \
                 the dark.",
                "By the light of your candle, you draw the mouth of the cave on your chart. \
                 Places charted: 3 of 4."
            ]
        );
        game.walk(RIGHT);
        assert_eq!(
            game.printed(),
            [
                "A still, black pool fills the cavern. Drops of water fall into it from the roof.",
                "You mark the underground pool on your chart, deep under the headland. Places \
                 charted: 4 of 4."
            ]
        );
        // Charted places are not charted again.
        game.walk(LEFT);
        assert_eq!(game.printed().len(), 1);
        // Leaving the caves runs both of their `on exit` handlers, in
        // order: the chart is complete.
        game.walk(LEFT);
        let cove = game.printed();
        assert_eq!(
            cove[..2],
            [
                "You blow out your candle, and step out into the daylight.",
                "Back in the daylight, you look over your chart. Gull Island is charted, from \
                 the beach to the underground pool."
            ]
        );
        assert!(cove[2].starts_with("The tide is coming in."));
        // Only once.
        game.walk(RIGHT);
        game.walk(LEFT);
        let cove = game.printed();
        assert_eq!(
            cove[1..3],
            [
                "Daylight from the cove falls on the walls of the cave. A passage leads on into \
                 the dark.",
                "You blow out your candle, and step out into the daylight."
            ]
        );
        assert!(cove[3].starts_with("The tide is high."));
    }

    #[test]
    fn tutorial_chapter_9_carries_a_light() {
        // Chapter 9 adds a seashell and a stub of candle to chapter 8's game.
        // The caves are lit only if the player carries the candle into them,
        // and it burns away at the third lit visit to the pool; then another
        // washes up in the cove. This plays the route its README describes,
        // checking what is drawn as well as what is said.
        use super::super::sim::{Event, Machine};
        let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/tutorial/09-a-light-to-carry/island.qv");
        let bytes = std::fs::read(&main).unwrap();
        let (mut host, identity) = crate::FsHost::new(&main).unwrap();
        let main = crate::load::Main {
            name: "island.qv",
            identity,
            bytes: &bytes,
        };
        let (game, report) =
            crate::check_program(main, &mut host, &mut crate::read_bounded(1 << 20));
        let game = game.unwrap_or_else(|| panic!("{}", report.render()));
        assert!(report.diagnostics.is_empty(), "{}", report.render());
        let shell = 1 + game.managed.iter().position(|o| o.name == "shell").unwrap();
        let candle = 1 + game
            .managed
            .iter()
            .position(|o| o.name == "candle")
            .unwrap();
        let resources = lowered(&game).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;
        const CARRIED: u8 = 255;
        // The pictures, numbered in declaration order.
        const BEACH: u8 = 0;
        const COVE: u8 = 1;
        const MOUTH: u8 = 2;
        const DARK_MOUTH: u8 = 3;
        const POOL: u8 = 4;
        const DARK_POOL: u8 = 5;
        // The pictures shown, in order, and the messages printed.
        let seen = |events: Vec<Event>| {
            let (mut shown, mut printed, mut drawn) = (Vec::new(), Vec::new(), None);
            for event in events {
                match event {
                    Event::Picture(number) => drawn = Some(number),
                    Event::ShowPic => shown.extend(drawn.take()),
                    Event::Print(text) => printed.push(text),
                    Event::Draw(_) | Event::Inventory(_) => {}
                }
            }
            (shown, printed)
        };
        let walk = |game: &mut Machine, edge: u8| {
            game.walk(edge);
            seen(game.take())
        };
        let says = |game: &mut Machine, line: &str| {
            assert!(!game.type_line(line), "{line}");
            seen(game.take()).1
        };
        // The animated object drawn at an object's declared position.
        let at = |game: &Machine, x: u8, y: u8| {
            game.objects
                .iter()
                .position(|o| o.drawn && (o.x, o.y) == (x, y))
                .unwrap_or_else(|| panic!("nothing drawn at ({x}, {y})"))
        };

        game.settle();
        let (shown, printed) = seen(game.take());
        assert_eq!(shown, [BEACH]);
        assert_eq!(printed.len(), 3);
        let shell_drawn = at(&game, 40, 150);
        // The shell's `on take` runs the default, which takes it off the
        // screen, then says more.
        assert_eq!(
            says(&mut game, "take the shell"),
            [
                "Taken.",
                "You turn the shell over in your hand, and wonder what lived inside it."
            ]
        );
        assert!(!game.objects[shell_drawn].drawn);
        assert!(!game.type_line("i"));
        assert_eq!(game.take(), [Event::Inventory(vec![shell as u8])]);
        assert_eq!(says(&mut game, "drop seashell"), ["Dropped."]);
        assert!(game.objects[shell_drawn].drawn);
        assert_eq!(game.items[shell], game.room());
        assert_eq!(says(&mut game, "get shell").len(), 2);
        assert!(!game.objects[shell_drawn].drawn);

        // Without the candle, the caves are dark, and nothing is charted.
        let (shown, _) = walk(&mut game, RIGHT);
        assert_eq!(shown, [COVE]);
        let candle_drawn = at(&game, 128, 152);
        assert_eq!(
            walk(&mut game, RIGHT),
            (
                vec![DARK_MOUTH],
                vec![
                    "You step into the dark, with nothing to light your way.".to_string(),
                    "Without a light, only the daylight from the cove shows you the way out."
                        .to_string()
                ]
            )
        );
        assert_eq!(
            walk(&mut game, RIGHT),
            (
                vec![DARK_POOL],
                vec![
                    "It is pitch dark. Somewhere in front of you, water laps against the rock."
                        .to_string()
                ]
            )
        );
        assert_eq!(walk(&mut game, LEFT).0, [DARK_MOUTH]);
        let (shown, printed) = walk(&mut game, LEFT);
        assert_eq!(shown, [COVE]);
        assert_eq!(printed[0], "You stumble out into the daylight, blinking.");
        assert!(game.objects[candle_drawn].drawn);

        // Take the candle, and drop it and take it again at the cove's west
        // edge, where `ego` came in, which moves it from where it was
        // declared.
        assert_eq!(says(&mut game, "take candle"), ["Taken."]);
        assert!(!game.objects[candle_drawn].drawn);
        assert_eq!(says(&mut game, "drop candle"), ["Dropped."]);
        let dropped = game.objects[candle_drawn];
        assert!(dropped.drawn);
        assert_ne!((dropped.x, dropped.y), (128, 152));
        assert_eq!(says(&mut game, "take candle"), ["Taken."]);

        // With it, the caves are lit, and charted.
        let (shown, printed) = walk(&mut game, RIGHT);
        assert_eq!(shown, [MOUTH]);
        assert_eq!(
            printed[0],
            "You light your candle for trip 2 into the caves, and step into the dark again."
        );
        assert_eq!(printed.len(), 3);
        let (shown, printed) = walk(&mut game, RIGHT);
        assert_eq!(shown, [POOL]);
        assert_eq!(printed.len(), 2);
        assert_eq!(walk(&mut game, LEFT).0, [MOUTH]);
        let (shown, printed) = walk(&mut game, RIGHT);
        assert_eq!(shown, [POOL]);
        assert_eq!(printed[1], "Your candle is burning low.");

        // Saving now, with the candle burning low, and restoring after a
        // restart, keeps both the candle and how long it has left.
        let saved = game.save();
        game.restart();
        game.take();
        assert_ne!(game.items[candle], CARRIED);
        game.restore(&saved);
        assert_eq!(seen(game.take()).0, [POOL]);
        assert_eq!(game.items[candle], CARRIED);
        assert_eq!(walk(&mut game, LEFT).0, [MOUTH]);

        // At the third lit visit, the candle burns away: `remove()` takes it
        // out of the inventory, and the pool goes dark in front of you.
        assert_eq!(
            walk(&mut game, RIGHT),
            (
                vec![POOL, DARK_POOL],
                vec![
                    "Your candle gutters and goes out, and nothing is left of it but a puddle \
                     of wax. In the dark, you hear water lapping."
                        .to_string()
                ]
            )
        );
        assert_eq!(game.items[candle], 0);
        assert!(!game.type_line("inventory"));
        assert_eq!(game.take(), [Event::Inventory(vec![shell as u8])]);
        assert_eq!(walk(&mut game, LEFT).0, [DARK_MOUTH]);

        // Back in the cove, a new candle washes up, beside the rock pool
        // again, not where the last one was dropped.
        let (shown, cove) = walk(&mut game, LEFT);
        assert_eq!(shown, [COVE]);
        assert_eq!(
            cove[..2],
            [
                "You stumble out into the daylight, blinking.",
                "Back in the daylight, you look over your chart. Gull Island is charted, from \
                 the beach to the underground pool."
            ]
        );
        assert_eq!(
            cove.last().unwrap(),
            "A fresh stub of candle has washed up beside the rock pool."
        );
        assert_eq!(game.items[candle], game.room());
        assert_eq!(at(&game, 128, 152), candle_drawn);
        assert_eq!(says(&mut game, "take stub"), ["Taken."]);
        assert!(!game.objects[candle_drawn].drawn);
    }

    #[test]
    fn tutorial_chapter_10_opens_the_chest() {
        // Chapter 10 adds verbs to chapter 9's game, a key to find and a
        // chest to unlock with it. This plays the route its README
        // describes.
        use super::super::sim::{Event, Machine};
        let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/tutorial/10-the-keepers-logbook/island.qv");
        let bytes = std::fs::read(&main).unwrap();
        let (mut host, identity) = crate::FsHost::new(&main).unwrap();
        let main = crate::load::Main {
            name: "island.qv",
            identity,
            bytes: &bytes,
        };
        let (game, report) =
            crate::check_program(main, &mut host, &mut crate::read_bounded(1 << 20));
        let game = game.unwrap_or_else(|| panic!("{}", report.render()));
        assert!(report.diagnostics.is_empty(), "{}", report.render());
        let item = |name: &str| 1 + game.managed.iter().position(|o| o.name == name).unwrap();
        let (key, shut, open) = (item("key"), item("shut_chest"), item("open_chest"));
        let logbook = item("logbook");
        let resources = lowered(&game).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;
        const CARRIED: u8 = 255;
        let drawn = |game: &Machine, x: u8, y: u8| {
            game.objects.iter().any(|o| o.drawn && (o.x, o.y) == (x, y))
        };
        // Each line's messages start as given, and there are no others.
        let play = |game: &mut Machine, lines: &[(&str, &[&str])]| {
            for (line, starts) in lines {
                assert!(!game.type_line(line), "{line}");
                let printed = game.printed();
                assert_eq!(printed.len(), starts.len(), "{line}: {printed:?}");
                for (text, start) in printed.iter().zip(*starts) {
                    assert!(text.starts_with(start), "{line}: {text}");
                }
            }
        };

        game.settle();
        game.take();
        play(
            &mut game,
            &[
                ("look", &["The sand curves round"]),
                ("look around", &["The sand curves round"]),
                ("examine lighthouse", &["Its red and white paint"]),
                ("take the lighthouse", &["You can't take that."]),
                ("examine key", ABSENT),
                ("examine shell", &["You hold it to your ear"]),
                ("examine chest", ABSENT),
            ],
        );
        assert!(!drawn(&game, 64, 154));
        play(
            &mut game,
            &[("look at the boat", &["You look under the seat"])],
        );
        assert!(drawn(&game, 64, 154));
        play(
            &mut game,
            &[
                ("look at boat", &["It is an old rowing boat"]),
                ("pick up the key", &["Taken."]),
                ("examine key", &["It is heavy and rusty."]),
                ("read key", &["There is nothing written on it."]),
                ("unlock boat with key", &["That doesn't work."]),
                ("unlock boat", MISUNDERSTOOD),
                // Found only once, though it is dropped and taken again.
                ("put down key", &["Dropped."]),
                ("examine boat", &["It is an old rowing boat"]),
                ("take key", &["Taken."]),
            ],
        );

        game.walk(RIGHT);
        game.take();
        play(
            &mut game,
            &[
                ("look", &["Cliffs shelter the cove. There is a rock pool"]),
                ("examine candle", &["You see nothing special about it."]),
                ("pick up stub", &["Taken."]),
            ],
        );
        game.walk(RIGHT);
        game.take();
        let mouth = game.room();
        assert!(drawn(&game, 46, 136));
        assert_eq!((game.items[shut], game.items[open]), (mouth, 0));
        play(
            &mut game,
            &[
                ("look", &["An old sea chest stands where"]),
                ("examine box", &["It is an old sea chest"]),
                ("take chest", &["You can't take that."]),
                ("examine logbook", ABSENT),
                ("unlock chest with candle", &["That doesn't work."]),
                ("unlock chest with shell", NOT_CARRIED),
            ],
        );
        let before = game.save();
        play(
            &mut game,
            &[("open the chest with the key", &["The key grates"])],
        );
        assert_eq!((game.items[shut], game.items[open]), (0, mouth));
        assert!(drawn(&game, 46, 136) && drawn(&game, 64, 142));
        play(
            &mut game,
            &[
                ("unlock chest with key", &["It is open already."]),
                ("look", &["An old sea chest stands open"]),
                ("examine chest", &["Its lid is up."]),
                ("read logbook", NOT_CARRIED),
                ("pick up book", &["Taken."]),
                (
                    "look at book",
                    &["You see nothing special about it.", "Its pages are full"],
                ),
                ("read book", &["The last page says", "For whoever keeps"]),
            ],
        );
        assert_eq!(game.items[logbook], CARRIED);

        // The pool has no `on look` of its own, so its area's runs, and its
        // `on drop` is for whatever is dropped.
        game.walk(RIGHT);
        game.take();
        play(
            &mut game,
            &[
                ("look", &["You are under the headland"]),
                ("drop key", &["Dropped.", "The sound echoes"]),
                ("put down book", &["Dropped.", "The sound echoes"]),
            ],
        );
        assert_eq!(game.items[key], game.room());

        // The chest stays open when you come back, and is shut again in a
        // game saved before it was opened.
        game.walk(LEFT);
        game.take();
        assert_eq!((game.items[shut], game.items[open]), (0, mouth));
        assert!(drawn(&game, 46, 136));
        game.restore(&before);
        game.take();
        assert_eq!((game.items[shut], game.items[open]), (mouth, 0));
        play(
            &mut game,
            &[
                ("look", &["An old sea chest stands where"]),
                ("examine book", ABSENT),
            ],
        );

        // At high tide, on the third visit to the cove, the pool is covered.
        for edge in [LEFT, LEFT, RIGHT] {
            game.walk(edge);
        }
        game.take();
        play(
            &mut game,
            &[("look", &["Cliffs shelter the cove. The sea has covered"])],
        );
        assert!(!game.type_line("i"));
        let carried = game.take();
        let [Event::Inventory(items)] = &carried[..] else {
            panic!("{carried:?}");
        };
        assert!(items.contains(&(key as u8)) && !items.contains(&(logbook as u8)));
    }

    /// The game of the tutorial's `chapter`, with `more` at the end of its
    /// main file.
    fn chapter(chapter: &str, more: &str) -> Game {
        let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/tutorial")
            .join(chapter)
            .join("island.qv");
        let mut bytes = std::fs::read(&main).unwrap();
        bytes.extend(more.bytes());
        let (mut host, identity) = crate::FsHost::new(&main).unwrap();
        let main = crate::load::Main {
            name: "island.qv",
            identity,
            bytes: &bytes,
        };
        let (game, report) =
            crate::check_program(main, &mut host, &mut crate::read_bounded(1 << 20));
        let game = game.unwrap_or_else(|| panic!("{}", report.render()));
        assert!(report.diagnostics.is_empty(), "{}", report.render());
        game
    }

    /// `game` in a machine that knows how many cels each loop of its
    /// views has, which it needs for objects that walk.
    fn started(game: &Game) -> super::super::sim::Machine {
        let resources = lowered(game).unwrap();
        let word = |view: &[u8], at: usize| usize::from(view[at]) + 256 * usize::from(view[at + 1]);
        let cels = |view: &Vec<u8>| -> Vec<u8> {
            (0..usize::from(view[2]))
                .map(|lp| view[word(view, 5 + 2 * lp)])
                .collect()
        };
        let views: Vec<Vec<u8>> = resources.views.iter().map(cels).collect();
        let views: Vec<&[u8]> = views.iter().map(Vec::as_slice).collect();
        super::super::sim::Machine::with_items(resources.logics, &resources.items)
            .with_words(&resources.words)
            .with_views(&views)
    }

    #[test]
    fn tutorial_chapter_12_opens_closes_and_locks() {
        // Chapter 12 has the library's traits in place of its own. This plays
        // the route its README describes, and then has the story open the
        // chest and the door.
        use super::super::sim::Machine;
        let game = chapter(
            "12-off-the-shelf",
            "verb force { grammar = \"force\"; default { chest.open(); door.open(); } }\n",
        );
        let item = |name: &str| 1 + game.managed.iter().position(|o| o.name == name).unwrap();
        let (shut, open) = (item("shut_chest"), item("open_chest"));
        let (latchkey, logbook) = (item("latchkey"), item("logbook"));
        let resources = lowered(&game).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;
        let go = |game: &mut Machine, line: &str, start: &str| {
            assert!(game.type_line(line), "{line}");
            game.settle();
            let printed = game.printed();
            assert!(printed[0].starts_with(start), "{line}: {printed:?}");
        };
        let chest = "It is an old sea chest, bound with iron. A small anchor is stamped on its \
                     brass lock.";
        let oak = "It is a stout oak door, at the top of the path. A small anchor is stamped on \
                   its brass lock.";
        let falls = "A book slides out onto the floor of the cave, and a brass latchkey after it.";
        let up = "Its lid is up. A small anchor is carved inside it.";
        let grates = "The key grates in the lock, and turns.";

        game.settle();
        game.take();
        let beach = game.room();
        says(
            &mut game,
            &[
                ("examine door", &[oak, "The door is shut."]),
                ("open door", &["The door is locked."]),
                ("open lighthouse", &["The door is locked."]),
                ("climb lighthouse", &["The door is shut."]),
                ("enter door", &["The door is shut."]),
                ("climb boat", &["You can't go in there."]),
                ("open boat", &["You can't open that."]),
            ],
        );
        assert!(!game.type_line("examine boat"));
        assert!(game.printed()[0].starts_with("You look under the seat"));
        says(
            &mut game,
            &[
                ("take key", &["Taken."]),
                ("unlock door with key", &["That doesn't work."]),
            ],
        );
        let start = game.save();

        game.walk(RIGHT);
        game.walk(RIGHT);
        game.take();
        let mouth = game.room();
        says(
            &mut game,
            &[
                ("open chest", &["It is locked."]),
                ("examine chest", &[chest, "Its lid is down."]),
                ("unlock chest with key", &[grates]),
                ("close chest", &["Its lid is down."]),
            ],
        );
        assert_eq!((game.items[shut], game.items[open]), (mouth, 0));
        assert_eq!((game.items[latchkey], game.items[logbook]), (0, 0));
        says(
            &mut game,
            &[("open chest", &["The lid creaks open.", falls])],
        );
        assert_eq!((game.items[shut], game.items[open]), (0, mouth));
        assert_eq!((game.items[latchkey], game.items[logbook]), (mouth, mouth));
        says(
            &mut game,
            &[
                (
                    "look",
                    &["An old sea chest stands open where the daylight reaches into the cave."],
                ),
                ("examine chest", &[chest, up]),
                ("take book", &["Taken."]),
                ("take latchkey", &["Taken."]),
                ("lock chest with key", &["You have to close it first."]),
                ("close chest", &["You close it."]),
            ],
        );
        assert_eq!((game.items[shut], game.items[open]), (mouth, 0));
        says(
            &mut game,
            &[
                (
                    "look",
                    &["An old sea chest stands where the daylight reaches into the cave."],
                ),
                ("lock chest with latchkey", &["That doesn't work."]),
                ("lock chest with key", &["You lock it."]),
                ("open chest", &["It is locked."]),
                ("unlock chest with key", &[grates]),
                // What was in it stays where it is.
                ("open chest", &["The lid creaks open."]),
            ],
        );
        assert_eq!((game.items[latchkey], game.items[logbook]), (255, 255));

        game.walk(LEFT);
        game.walk(LEFT);
        game.take();
        assert_eq!(game.room(), beach);
        says(
            &mut game,
            &[
                ("open door", &["The door is locked."]),
                ("unlock door with latchkey", &["You unlock it."]),
                ("climb lighthouse", &["The door is shut."]),
                ("open lighthouse", &["You open it."]),
                ("examine door", &[oak, "The door stands open."]),
            ],
        );
        let climbed = "You climb the winding stairs";
        go(&mut game, "enter door", climbed);
        assert_eq!((game.objects[0].x, game.objects[0].y), (46, 146));
        let glass = "You swing the great glass open on its hinge, and find not a speck of dust \
                     inside. You close it again with care.";
        says(
            &mut game,
            &[
                ("open lamp", &[glass]),
                ("open stairs", &["You can't open that."]),
            ],
        );
        go(&mut game, "climb stairs", "You are back on the beach");
        assert_eq!((game.objects[0].x, game.objects[0].y), (138, 126));
        go(&mut game, "climb lighthouse", climbed);
        go(&mut game, "go down stairs", "You are back on the beach");
        says(
            &mut game,
            &[
                ("close door", &["You close it."]),
                ("enter door", &["The door is shut."]),
            ],
        );

        // In a game saved before all that, both are locked. The story opens
        // them, and only the chest's hook has something to say, once.
        game.restore(&start);
        game.take();
        says(
            &mut game,
            &[
                ("open door", &["The door is locked."]),
                ("force", &[falls]),
                ("force", &[]),
                ("examine door", &[oak, "The door stands open."]),
            ],
        );
        assert_eq!((game.items[shut], game.items[open]), (0, mouth));
    }

    #[test]
    fn tutorial_chapter_13_trades_with_the_crab() {
        // The crab is two objects. Wherever the player goes, either both are
        // there or neither is. The trade happens once, wherever the shell has
        // been.
        use super::super::sim::Machine;
        let game = chapter("13-a-word-with-the-locals", "");
        let item = |name: &str| 1 + game.managed.iter().position(|o| o.name == name).unwrap();
        let (crab, shell, oilcan) = (item("crab"), item("shell"), item("oilcan"));
        let game_views: Vec<String> = game.views.iter().map(|view| view.name.clone()).collect();
        let mut game = started(&game);
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;
        const CARRIED: u8 = 255;
        // Where the crab is drawn, if it is: only one object has its view.
        let crab_view = game_views.iter().position(|name| name == "crab_view");
        let crab_view = crab_view.map(|view| view as u8);
        let sprite = |game: &Machine| {
            let mut crabs = game.objects.iter().filter(|o| o.view == crab_view);
            let crab = crabs.next().filter(|o| o.drawn).map(|o| (o.x, o.y));
            assert!(crabs.next().is_none());
            crab
        };
        let together = |game: &Machine| {
            let drawn = sprite(game).is_some();
            assert_eq!(game.items[crab] == game.room(), drawn);
            drawn
        };
        // It has one place in the cove, and marches along a row of the beach.
        let in_cove = |game: &Machine| together(game) && sprite(game) == Some((104, 128));
        let marching = |game: &Machine| {
            together(game) && sprite(game).is_some_and(|(x, y)| (92..=132).contains(&x) && y == 158)
        };
        let go = |game: &mut Machine, edge: u8| {
            game.walk(edge);
            game.printed()
        };
        let here =
            &["It is a small red crab, marching up and down in front of the oilcan like a sentry."];
        let mine = &["The crab gets there first, and raises its claws. 'Mine,' it says."];
        let no_shell = &[
            "'My oilcan,' says the crab. 'I found it. I don't know what it's for, but it's mine. Now, if you had a nice shell, we could talk.'",
        ];
        let sees_shell = &[
            "'That shell,' says the crab, and can't take its eyes off it. 'I'd give anything for a shell like that. I'd give an oilcan.'",
        ];
        let no_thanks = &[
            "The crab looks it over, and pushes it back to you. 'Very nice,' it says. 'Not for me.'",
        ];
        let traded = &[
            "The crab holds the shell up to the light, turns it over twice, and hides it under the old boat.",
            "'Done,' it says. 'The oilcan's yours.'",
        ];
        let returns = &[
            "'No returns,' says the crab. Then it nods at the headland. 'You could do something about that lamp, now. We used to have such nice evenings.'",
        ];
        let marks = &[
            "Small claw marks go down into it. Somebody lives here, and is waiting for the tide to turn and go out.",
        ];

        game.settle();
        game.take();
        assert!(!together(&game));
        says(
            &mut game,
            &[
                ("talk to crab", ABSENT),
                ("examine oilcan", ABSENT),
                ("talk to boat", &["There is no answer."]),
                (
                    "take shell",
                    &[
                        "Taken.",
                        "You turn the shell over in your hand, and wonder what lived inside it.",
                    ],
                ),
                ("give shell to boat", &["There is nobody there to take it."]),
            ],
        );
        // Three visits to the cove without the crab, and then it is there.
        for _ in 0..3 {
            go(&mut game, RIGHT);
            assert!(!together(&game));
            says(
                &mut game,
                &[("examine crab", ABSENT), ("examine pool", marks)],
            );
            go(&mut game, LEFT);
            assert!(!together(&game));
        }
        go(&mut game, RIGHT);
        assert!(in_cove(&game));
        let wait = &[
            "'Can't stop,' says the crab. 'Tide's going out, and there are things to be found on the beach. Come and see me there.'",
        ];
        says(
            &mut game,
            &[
                ("talk to crab", wait),
                (
                    "examine crab",
                    &[
                        "It is a small red crab, waving its claws at you from the edge of the rock pool.",
                    ],
                ),
                ("take crab", &["You can't take that."]),
                ("take candle", &["Taken."]),
            ],
        );
        let not_now = &[
            "'Not now,' says the crab, though it looks at the shell for a long time. 'Bring it to the beach. I may have something for you.'",
        ];
        says(
            &mut game,
            &[
                (
                    "examine pool",
                    &["The crab is sitting at the edge of it, looking at you."],
                ),
                ("give shell to crab", not_now),
                ("give shell to crab", not_now),
                ("give candle to crab", no_thanks),
                ("talk to crab", wait),
            ],
        );
        assert_eq!((game.items[shell], game.items[oilcan]), (CARRIED, 0));
        assert!(in_cove(&game));
        let cove = game.save();

        // By way of the caves, it has left the cove before you are back.
        go(&mut game, RIGHT);
        assert!(!together(&game));
        go(&mut game, LEFT);
        assert!(!together(&game));
        says(
            &mut game,
            &[
                ("talk to crab", ABSENT),
                (
                    "examine pool",
                    &["It is quiet, now that the crab has gone to the beach."],
                ),
            ],
        );
        let arrives = "The crab from the rock pool has got here before you. It is marching up and down in front of an oilcan.";
        assert!(go(&mut game, LEFT).iter().any(|text| text == arrives));
        assert!(marching(&game));
        let beach = game.room();
        assert_eq!(game.items[oilcan], beach);
        says(
            &mut game,
            &[
                ("examine crab", here),
                ("take oilcan", mine),
                ("talk to crab", sees_shell),
                ("give candle to crab", no_thanks),
                ("drop shell", &["Dropped."]),
                ("speak to crab", no_shell),
                (
                    "take shell",
                    &[
                        "Taken.",
                        "You turn the shell over in your hand, and wonder what lived inside it.",
                    ],
                ),
            ],
        );
        assert_eq!(game.items[item("candle")], CARRIED);
        // It goes on marching, to and fro, on its own row.
        let mut seen = [false; 2];
        for _ in 0..400 {
            game.cycle();
            assert!(marching(&game));
            let (x, _) = sprite(&game).unwrap();
            seen[0] |= x == 92;
            seen[1] |= x == 132;
        }
        assert_eq!(seen, [true; 2]);

        // The shell can be left anywhere, and fetched.
        go(&mut game, RIGHT);
        assert!(!together(&game));
        says(
            &mut game,
            &[
                ("give shell to crab", ABSENT),
                ("drop shell", &["Dropped."]),
            ],
        );
        assert!(!go(&mut game, LEFT).iter().any(|text| text == arrives));
        assert!(marching(&game));
        says(
            &mut game,
            &[
                ("give shell to crab", NOT_CARRIED),
                ("talk to crab", no_shell),
            ],
        );
        go(&mut game, RIGHT);
        assert!(!game.type_line("take shell"));
        go(&mut game, LEFT);
        game.take();
        let before = game.save();
        says(&mut game, &[("give shell to crab", traded)]);
        assert_eq!(game.items[shell], 0);
        let after = [
            ("give shell to crab", NOT_CARRIED),
            ("talk to crab", returns),
            (
                "examine crab",
                &["It is a small red crab. It looks pleased with itself."][..],
            ),
            ("take oil", &["Taken."]),
            ("give can to crab", no_thanks),
        ];
        says(&mut game, &after);
        assert_eq!(game.items[oilcan], CARRIED);
        // The can stays where it is put.
        go(&mut game, RIGHT);
        says(&mut game, &[("drop oilcan", &["Dropped."])]);
        let room = game.room();
        go(&mut game, LEFT);
        assert_eq!((game.items[oilcan], game.items[shell]), (room, 0));
        assert!(marching(&game));

        // Before the trade again, and before the crab came to the beach.
        game.restore(&before);
        game.take();
        assert!(marching(&game));
        says(
            &mut game,
            &[("take can", mine), ("give shell to crab", traded)],
        );
        game.restore(&cove);
        game.take();
        assert!(in_cove(&game));
        says(&mut game, &[("talk to crab", wait)]);
        assert!(go(&mut game, LEFT).iter().any(|text| text == arrives));
        assert!(marching(&game));

        // Restarting takes the crab back to wherever it was at first.
        game.restart();
        game.settle();
        game.take();
        assert!(!together(&game));
        assert_eq!((game.items[crab], game.items[oilcan]), (0, 0));
        assert_eq!(game.items[shell], beach);
        says(&mut game, &[("talk to crab", ABSENT)]);
    }

    /// Everything that chapter 14's story needs, in its rooms.
    struct Island {
        game: super::super::sim::Machine,
        names: Vec<String>,
        rooms: Vec<String>,
    }

    impl Island {
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;

        fn new() -> Island {
            let game = chapter("14-a-light-in-the-dark", "");
            let names = game.managed.iter().map(|o| o.name.clone()).collect();
            let rooms = game.rooms.iter().map(|room| room.name.clone()).collect();
            let mut game = started(&game);
            game.settle();
            game.take();
            Island { game, names, rooms }
        }

        /// The room the player is in.
        fn room(&self) -> &str {
            &self.rooms[usize::from(self.game.room()) - 1]
        }

        /// Where a managed object is: a room, `ego` or nowhere.
        fn place(&self, name: &str) -> &str {
            let item = 1 + self.names.iter().position(|n| n == name).unwrap();
            match self.game.items[item] {
                0 => "nowhere",
                255 => "ego",
                room => &self.rooms[usize::from(room) - 1],
            }
        }

        /// Types a command, and returns what is printed, in the next room too
        /// if it leads there.
        fn say(&mut self, line: &str) -> Vec<String> {
            self.game.take();
            if self.game.type_line(line) {
                self.game.settle();
            }
            self.game.printed()
        }

        /// Types commands that each print a message starting as given.
        fn lines(&mut self, lines: &[(&str, &str)]) {
            for (line, start) in lines {
                let printed = self.say(line);
                assert!(
                    printed.iter().any(|text| text.starts_with(start)),
                    "{line}: {printed:?}"
                );
            }
        }

        /// Walks to a room, by the way that leads there.
        fn go(&mut self, to: &str) {
            const WAY: [&str; 4] = ["beach", "cove", "cave_mouth", "underground_pool"];
            for _ in 0..8 {
                if self.room() == to {
                    self.game.take();
                    return;
                }
                if self.room() == "lamp_room" {
                    self.say("climb stairs");
                } else if self.room() == "night" {
                    self.game.walk(Island::LEFT);
                } else if to == "lamp_room" && self.room() == "beach" {
                    self.say("open door");
                    self.say("enter door");
                    assert_eq!(self.room(), "lamp_room");
                } else {
                    let at = WAY.iter().position(|room| *room == self.room()).unwrap();
                    let end = WAY.iter().position(|room| *room == to).unwrap_or(0);
                    self.game.walk(if end > at {
                        Island::RIGHT
                    } else {
                        Island::LEFT
                    });
                }
            }
            panic!("no way to {to}");
        }

        /// Fetches a thing from wherever it is, unless it is carried.
        fn fetch(&mut self, name: &str, word: &str) {
            if self.place(name) == "ego" {
                return;
            }
            // The sea brings another candle.
            if self.place(name) == "nowhere" && name == "candle" {
                self.go("beach");
                self.go("cove");
            }
            let room = self.place(name).to_string();
            self.go(&room);
            self.say(&format!("take {word}"));
            assert_eq!(self.place(name), "ego", "{word}");
        }

        /// Plays on from wherever the story is to the ending, as a player
        /// would who knows what to do. It asserts that this can be done.
        fn finish(&mut self) {
            if self.place("iron_key") == "nowhere" {
                self.go("beach");
                self.say("examine boat");
            }
            if self.place("latchkey") == "nowhere" {
                self.fetch("iron_key", "key");
                self.go("cave_mouth");
                self.say("unlock chest with key");
                self.say("open chest");
            }
            for _ in 0..5 {
                if self.place("crab") == "nowhere" {
                    self.go("beach");
                    self.go("cove");
                }
            }
            self.go("beach");
            if self.place("shell") != "nowhere" {
                self.fetch("shell", "shell");
                self.go("beach");
                self.say("give shell to crab");
            }
            if self.place("oilcan") != "nowhere" {
                self.fetch("oilcan", "oilcan");
            }
            // The candle comes last, as fetching anything else from the caves
            // can burn it away.
            self.fetch("latchkey", "latchkey");
            self.fetch("candle", "candle");
            self.go("beach");
            self.say("unlock door with latchkey");
            self.go("lamp_room");
            self.say("fill lamp with oil");
            self.say("light lamp with candle");
            assert_eq!(self.room(), "night");
        }
    }

    const THINGS: [(&str, &str); 5] = [
        ("shell", "shell"),
        ("iron_key", "key"),
        ("latchkey", "latchkey"),
        ("candle", "candle"),
        ("oilcan", "oilcan"),
    ];

    #[test]
    fn tutorial_chapter_14_can_be_finished() {
        // The whole story, with everything tried too early and again too late.
        let mut island = Island::new();
        island.lines(&[
            ("take shell", "Taken."),
            (
                "examine lighthouse",
                "Its red and white paint is peeling, and its lamp is dark.",
            ),
            ("examine boat", "You look under the seat"),
            ("take key", "Taken."),
        ]);
        for _ in 0..3 {
            island.go("cove");
            island.go("beach");
        }
        island.go("cove");
        island.lines(&[
            ("talk to crab", "'Can't stop,'"),
            ("give shell to crab", "'Not now,'"),
            ("take candle", "Taken."),
            ("light candle", "You will light it when"),
        ]);
        island.go("cave_mouth");
        island.lines(&[
            ("unlock chest with key", "The key grates"),
            ("open chest", "The lid creaks open."),
            ("take latchkey", "Taken."),
        ]);
        island.go("beach");
        island.lines(&[
            ("unlock door with latchkey", "You unlock it."),
            ("open door", "You open it."),
            ("enter door", "You climb the winding stairs"),
            // No oil yet.
            ("examine lamp", "There is no oil left in it."),
            (
                "light lamp with candle",
                "You hold your candle to the wick. It smokes",
            ),
            ("light lamp with latchkey", "That doesn't work."),
            ("light lamp", "What do you want to light it with?"),
            ("fill lamp", "What do you want to fill it with?"),
            ("fill lamp with oil", "You aren't carrying that."),
            ("fill lamp with shell", "That doesn't work."),
            ("light stairs", "You can't light that."),
        ]);
        assert_eq!(
            (island.place("candle"), island.place("shell")),
            ("ego", "ego")
        );
        let empty = island.game.save();
        island.go("beach");
        island.lines(&[
            ("give shell to crab", "The crab holds the shell"),
            ("take oilcan", "Taken."),
            ("talk to crab", "'No returns,'"),
        ]);
        island.go("lamp_room");
        island.lines(&[
            ("fill lamp with oilcan", "You pour in the oil"),
            ("fill lamp with oil", "You aren't carrying that."),
            ("fill lamp", "It is full already."),
            ("examine lamp", "It is full of oil"),
            ("examine lamp", "The great glass is whole"),
        ]);
        assert_eq!(island.place("oilcan"), "nowhere");
        // Coming back to the beach does not bring another oilcan.
        island.go("beach");
        assert_eq!(island.place("oilcan"), "nowhere");
        island.go("lamp_room");
        let full = island.game.save();
        let printed = island.say("light lamp with candle");
        assert_eq!(island.room(), "night");
        for start in [
            "You hold your candle",
            "You run down",
            "The light sweeps",
            "It is the supply boat",
            "Congratulations!",
        ] {
            assert!(
                printed.iter().any(|text| text.starts_with(start)),
                "{start}: {printed:?}"
            );
        }

        // The game goes on for as long as the player likes.
        for _ in 0..500 {
            assert!(!island.game.cycle());
        }
        assert!(island.game.take().is_empty());
        island.lines(&[
            ("look", "The beam turns above you"),
            ("talk to crab", "'Now that,'"),
            ("examine lighthouse", "The lamp room blazes"),
            ("examine tower", "The lamp room blazes"),
            ("examine boat", "The supply boat has a red hull"),
            ("examine ship", "The supply boat has a red hull"),
            // What these do by day must not work here.
            ("enter lighthouse", "You have only just come down."),
            ("climb tower", "You have only just come down."),
            ("open lighthouse", "You left the door open"),
            ("open boat", "You can't open that."),
            ("enter boat", "You can't go in there."),
            ("examine door", "You don't see that here."),
            ("unlock door with latchkey", "You don't see that here."),
            ("light lighthouse with candle", "That doesn't work."),
            ("take boat", "You can't take that."),
            ("drop candle", "You would never find it"),
            ("drop key", "You would never find it"),
            ("drop latchkey", "You would never find it"),
        ]);
        assert_eq!((island.room(), island.place("candle")), ("night", "ego"));
        let night = island.game.save();
        for edge in [Island::LEFT, Island::RIGHT] {
            island.game.restore(&night);
            island.game.take();
            island.game.walk(edge);
            let printed = island.game.printed();
            assert_eq!(island.room(), "beach");
            let morning = |text: &String| text.starts_with("It is morning.");
            assert_eq!(printed.iter().filter(|text| morning(text)).count(), 1);
            island.lines(&[
                ("talk to crab", "'Morning, keeper,'"),
                (
                    "examine lighthouse",
                    "Its red and white paint is peeling, but",
                ),
                ("examine boat", "It is an old rowing boat"),
                ("enter lighthouse", "You climb the winding stairs"),
                ("climb stairs", "You are back on the beach"),
            ]);
            island.go("cove");
            island.game.walk(Island::LEFT);
            assert!(!island.game.printed().iter().any(morning));
        }
        island.go("lamp_room");
        island.lines(&[
            ("examine lamp", "It burns with"),
            ("light lamp with candle", "It is burning already."),
            ("light lamp", "It is burning already."),
            ("open lamp", "It is much too hot"),
            ("fill lamp", "It is full already."),
        ]);
        assert_eq!(island.room(), "lamp_room");

        // Before the oil, before the light, and from the start.
        island.game.restore(&empty);
        island.lines(&[("examine lamp", "There is no oil left in it.")]);
        island.finish();
        island.game.restore(&full);
        island.lines(&[("examine lamp", "It is full of oil")]);
        island.finish();
        island.game.restart();
        island.game.settle();
        island.lines(&[(
            "examine lighthouse",
            "Its red and white paint is peeling, and its lamp is dark.",
        )]);
        assert_eq!(island.place("oilcan"), "nowhere");
        island.finish();
    }

    #[test]
    fn gull_islands_walkthrough_leads_to_the_ending() {
        // Each row of the walkthrough's tables is a step: what to do, a
        // command or a way to walk, and how a message that follows begins.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/tutorial/14-a-light-in-the-dark/WALKTHROUGH.md");
        let text = std::fs::read_to_string(path).unwrap();
        let mut island = Island::new();
        let mut steps = 0;
        let mut ended = false;
        for line in text.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let [_, number, step, message, _] = cells[..] else {
                continue;
            };
            if number.parse::<usize>().is_err() {
                continue;
            }
            steps += 1;
            assert_eq!(number, steps.to_string());
            let printed = match step {
                "Walk east" | "Walk west" => {
                    let from = island.room().to_string();
                    island.game.take();
                    island.game.walk(if step == "Walk east" {
                        Island::RIGHT
                    } else {
                        Island::LEFT
                    });
                    assert_ne!(island.room(), from, "step {number}");
                    island.game.printed()
                }
                _ => {
                    let line = step
                        .strip_prefix('`')
                        .and_then(|step| step.strip_suffix('`'));
                    island.say(line.unwrap_or_else(|| panic!("step {number}: {step}")))
                }
            };
            assert!(
                printed.iter().any(|text| text.starts_with(message)),
                "step {number}, {step}: {printed:#?}"
            );
            ended |= island.room() == "night";
        }
        assert!(ended && steps > 20, "{steps} steps");
        assert_eq!(island.room(), "beach");
    }

    #[test]
    fn tutorial_chapter_14_cannot_be_spoiled() {
        // Whatever the player drops, wherever, and however often the candle
        // burns away, the story can still be finished.
        const ROOMS: [&str; 5] = [
            "beach",
            "cove",
            "cave_mouth",
            "underground_pool",
            "lamp_room",
        ];
        // Everything found, with the door unlocked, and nothing used yet.
        let mut island = Island::new();
        island.say("take shell");
        island.say("examine boat");
        island.say("take key");
        for _ in 0..4 {
            island.go("beach");
            island.go("cove");
        }
        island.go("cave_mouth");
        island.say("unlock chest with key");
        island.say("open chest");
        island.say("take latchkey");
        island.go("beach");
        island.say("unlock door with latchkey");
        let ready = island.game.save();

        for (name, word) in THINGS {
            for room in ROOMS {
                island.game.restore(&ready);
                if name == "oilcan" {
                    island.say("give shell to crab");
                }
                island.fetch(name, word);
                island.go(room);
                // The candle can burn away on the way there.
                if island.place(name) == "ego" {
                    island.say(&format!("drop {word}"));
                    assert_eq!(island.place(name), room);
                }
                island.finish();
            }
        }
        // All of them at once.
        for room in ROOMS {
            island.game.restore(&ready);
            island.fetch("candle", "candle");
            island.go(room);
            for (_, word) in THINGS {
                island.say(&format!("drop {word}"));
            }
            island.finish();
        }
        // Everything tried with everything else, wherever that is possible,
        // before the oil is found.
        const VERBS: [&str; 5] = [
            "give {} to crab",
            "fill lamp with {}",
            "light lamp with {}",
            "unlock door with {}",
            "lock door with {}",
        ];
        island.game.restore(&ready);
        for room in ["cove", "lamp_room", "beach"] {
            island.fetch("candle", "candle");
            island.go(room);
            for verb in VERBS {
                for (_, word) in THINGS {
                    // The trade on the beach is part of the story.
                    if (room, verb, word) != ("beach", VERBS[0], "shell") {
                        island.say(&verb.replace("{}", word));
                    }
                }
            }
            assert_ne!(island.place("shell"), "nowhere");
        }
        island.finish();
        // The candle burned away, with the lamp empty and with it full.
        for full in [false, true] {
            island.game.restore(&ready);
            if full {
                island.say("give shell to crab");
                island.say("take oilcan");
                island.go("lamp_room");
                island.say("fill lamp with oil");
            }
            island.fetch("candle", "candle");
            for _ in 0..3 {
                island.go("underground_pool");
                island.go("cave_mouth");
            }
            assert_eq!(island.place("candle"), "nowhere");
            island.go("lamp_room");
            island.lines(&[("light lamp with candle", "You")]);
            assert_eq!(island.room(), "lamp_room");
            island.finish();
        }
        // Something left at the pool, with the candle carried, or left there
        // too, after each number of visits that it lasts. Fetching the one
        // can burn away the other.
        for (name, word) in [
            ("iron_key", "key"),
            ("latchkey", "latchkey"),
            ("shell", "shell"),
        ] {
            for visits in 1..=3 {
                for leave_candle in [false, true] {
                    island.game.restore(&ready);
                    island.fetch("candle", "candle");
                    for _ in 0..visits {
                        island.go("cave_mouth");
                        island.go("underground_pool");
                    }
                    let burned = visits == 3;
                    assert_eq!(island.place("candle") == "nowhere", burned);
                    island.say(&format!("drop {word}"));
                    assert_eq!(island.place(name), "underground_pool");
                    if leave_candle && !burned {
                        island.say("drop candle");
                        assert_eq!(island.place("candle"), "underground_pool");
                    }
                    island.go("beach");
                    island.finish();
                }
            }
        }
        // The doors shut and locked again, with the keys left outside.
        island.game.restore(&ready);
        island.say("drop key");
        island.say("lock door with latchkey");
        island.say("drop latchkey");
        island.finish();
    }

    #[test]
    fn tutorial_chapter_11_opens_the_chest_once() {
        // What the chest held stays where the player has taken it, whatever
        // calls the chest's method again.
        use super::super::sim::Machine;
        let game = chapter(
            "11-under-lock-and-key",
            "verb force { grammar = \"force\"; default { chest.open(); door.open(); } }\n",
        );
        let item = |name: &str| 1 + game.managed.iter().position(|o| o.name == name).unwrap();
        let (latchkey, logbook) = (item("latchkey"), item("logbook"));
        let resources = lowered(&game).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        game.settle();
        game.walk(2);
        game.walk(2);
        game.take();
        assert!(!game.type_line("force"));
        let printed = game.printed();
        assert_eq!(printed.len(), 3, "{printed:?}");
        assert!(printed[1].starts_with("The lid creaks open."));
        says(&mut game, &[("take latchkey", &["Taken."])]);
        says(&mut game, &[("take book", &["Taken."])]);
        game.walk(4);
        game.take();
        says(&mut game, &[("drop book", &["Dropped."])]);
        let places = (game.items[latchkey], game.items[logbook]);
        assert_eq!(places, (255, game.room()));
        assert!(!game.type_line("force"));
        assert_eq!(game.printed(), [""; 0]);
        assert_eq!((game.items[latchkey], game.items[logbook]), places);
    }

    #[test]
    fn tutorial_chapter_11_opens_the_lighthouse() {
        // Chapter 11 gives the chest and the lighthouse's door a trait. This
        // plays the route its README describes.
        use super::super::sim::Machine;
        let game = chapter("11-under-lock-and-key", "");
        let item = |name: &str| 1 + game.managed.iter().position(|o| o.name == name).unwrap();
        let (shut, open) = (item("shut_chest"), item("open_chest"));
        let (latchkey, logbook) = (item("latchkey"), item("logbook"));
        let resources = lowered(&game).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        const RIGHT: u8 = 2;
        const LEFT: u8 = 4;
        // Each line's messages start as given, and there are no others.
        let play = |game: &mut Machine, lines: &[(&str, &[&str])]| {
            for (line, starts) in lines {
                assert!(!game.type_line(line), "{line}");
                let printed = game.printed();
                assert_eq!(printed.len(), starts.len(), "{line}: {printed:?}");
                for (text, start) in printed.iter().zip(*starts) {
                    assert!(text.starts_with(start), "{line}: {text}");
                }
            }
        };
        // The same for a line that takes `ego` to another room, whose first
        // message is given.
        let go = |game: &mut Machine, line: &str, start: &str| {
            let from = game.room();
            assert!(game.type_line(line), "{line}");
            game.settle();
            assert_ne!(game.room(), from, "{line}");
            let printed = game.printed();
            assert!(printed[0].starts_with(start), "{line}: {printed:?}");
        };

        game.settle();
        game.take();
        let beach = game.room();
        play(
            &mut game,
            &[
                (
                    "look",
                    &["The sand curves round to the headland, where a path"],
                ),
                ("examine door", &["It is a stout oak door"]),
                ("climb lighthouse", &["You climb the path"]),
                ("enter door", &["You climb the path"]),
                ("climb boat", &["You can't go there."]),
                ("examine lamp", ABSENT),
                ("examine boat", &["You look under the seat"]),
                ("take key", &["Taken."]),
                // The key opens the chest, and not the door.
                ("unlock door with key", &["That doesn't work."]),
                ("unlock door with latchkey", NOT_CARRIED),
            ],
        );

        game.walk(RIGHT);
        game.walk(RIGHT);
        game.take();
        let mouth = game.room();
        assert_eq!((game.items[shut], game.items[open]), (mouth, 0));
        play(
            &mut game,
            &[
                ("look", &["An old sea chest stands where"]),
                ("examine chest", &["It is an old sea chest"]),
                (
                    "unlock chest with key",
                    // What every lock does, and then what only the chest does.
                    &["The key grates in the lock", "The lid creaks open."],
                ),
            ],
        );
        assert_eq!((game.items[shut], game.items[open]), (0, mouth));
        assert_eq!((game.items[latchkey], game.items[logbook]), (mouth, mouth));
        play(
            &mut game,
            &[
                ("open chest with key", &["It is open already."]),
                ("look", &["An old sea chest stands open"]),
                ("examine chest", &["Its lid is up."]),
                ("take latchkey", &["Taken."]),
                ("examine latchkey", &["It is small and bright."]),
                ("unlock chest with latchkey", &["That doesn't work."]),
                ("take book", &["Taken."]),
                ("read book", &["The last page says", "For whoever keeps"]),
            ],
        );

        game.walk(LEFT);
        game.walk(LEFT);
        game.take();
        assert_eq!(game.room(), beach);
        // Opening the chest has not opened the door.
        play(
            &mut game,
            &[
                ("examine door", &["It is a stout oak door"]),
                ("climb lighthouse", &["You climb the path"]),
            ],
        );
        let before = game.save();
        play(
            &mut game,
            &[
                ("open door with latchkey", &["The key grates in the lock"]),
                ("open door with latchkey", &["It is open already."]),
                ("examine door", &["It stands open."]),
            ],
        );
        go(
            &mut game,
            "climb lighthouse",
            "You climb the winding stairs",
        );
        assert_eq!((game.objects[0].x, game.objects[0].y), (46, 146));
        play(
            &mut game,
            &[
                ("look", &["You can see the whole of Gull Island"]),
                ("examine lamp", &["There is no oil left in it"]),
                ("examine steps", &["They wind down"]),
                ("climb lamp", &["You can't go there."]),
                ("examine door", ABSENT),
            ],
        );
        go(&mut game, "go down stairs", "You are back on the beach");
        assert_eq!(game.room(), beach);
        assert_eq!((game.objects[0].x, game.objects[0].y), (138, 126));
        go(&mut game, "enter the door", "You climb the winding stairs");

        // In a game saved in between, the chest is open and the door is not.
        game.restore(&before);
        game.take();
        play(
            &mut game,
            &[
                ("examine door", &["It is a stout oak door"]),
                ("go up lighthouse", &["You climb the path"]),
            ],
        );
        game.walk(RIGHT);
        game.walk(RIGHT);
        game.take();
        assert_eq!((game.items[shut], game.items[open]), (0, mouth));
        play(&mut game, &[("examine chest", &["Its lid is up."])]);
    }

    #[test]
    fn area_lifetimes_with_saving_and_restarting() {
        let (north, east, south, west) = (1, 2, 3, 4);
        let mut game = machine("b2");
        assert_eq!(
            game.printed(),
            ["enter outer", "enter inner", "snap 0", "visits 1", "b2"]
        );
        // `$n` is 11 after entering `b2`.
        let saved = game.save();
        game.walk(south);
        game.walk(west);
        game.walk(west);
        assert_eq!(game.room(), 1);
        game.take();
        // Restoring runs no handlers, and brings back the area chain and
        // its bindings.
        game.restore(&saved);
        assert_eq!(game.room(), 4);
        assert!(game.printed().is_empty());
        game.walk(south);
        assert_eq!(game.printed(), ["b1"]);
        game.walk(west);
        assert_eq!(game.printed(), ["exit inner n 11", "exit inner", "a1"]);
        // Restarting runs the starting room's whole chain again, even from
        // a room in the same areas.
        game.walk(east);
        game.walk(north);
        game.take();
        game.restart();
        assert_eq!(
            game.printed(),
            ["enter outer", "enter inner", "snap 0", "visits 1", "b2"]
        );
        // A top-level starting room enters no areas.
        let mut game = machine("top");
        assert_eq!(game.printed(), ["top"]);
    }

    #[test]
    fn keys_are_mapped_once_however_often_the_game_restarts() {
        use super::super::sim::Machine;
        let text = "object ego { location = r; } room r { on enter { print(\"r\"); } }";
        let logics = compile(text, &[]).unwrap().logics;
        let mut game = Machine::new(logics.clone());
        game.settle();
        let keys = [[0, 0x2C, 1], [0, 0x3F, 2], [0, 0x41, 3], [0, 0x43, 4]];
        assert_eq!(game.keys, keys);
        // The interpreter keeps its key map when the game restarts, and
        // ignores `set.key` once the map is full, so mapping the keys again
        // on every restart would fill it.
        for _ in 0..20 {
            game.take();
            game.restart();
            assert_eq!(game.printed(), ["r"]);
        }
        assert_eq!(game.keys, keys);
        // A saved game holds the key map, and restoring it replaces the map,
        // whether the game restarted since saving or not.
        let saved = game.save();
        game.restore(&saved);
        assert_eq!(game.keys, keys);
        game.restart();
        game.restore(&saved);
        assert_eq!(game.keys, keys);
        // Restoring into a game that has not mapped its keys yet maps them,
        // and restoring into one that has started does not map them again.
        let mut fresh = Machine::new(logics.clone());
        fresh.restore(&saved);
        assert_eq!(fresh.keys, keys);
        let mut started = Machine::new(logics);
        started.settle();
        started.restore(&saved);
        assert_eq!(started.keys, keys);
    }

    #[test]
    fn decorative_objects() {
        let text = "object ego { location = r; }\n\
                    view v { file = \"v.agv\"; }\n\
                    view w { file = \"w.agv\"; }\n\
                    unmanaged object a { view = w; }\n\
                    unmanaged object b { view = v; }\n\
                    unmanaged object c { view = v; }\n\
                    let $top = 40;\n\
                    room r { on enter { b.show(10, $top + 10); a.show(20, 60); \
                    b.show(30, 70); if false { c.show(1, 5); } } }\n\
                    room s { }";
        let three = cels_view(&[(2, 2), (3, 2), (2, 3)]);
        let resources =
            compile(text, &[("v.agv", three.clone()), ("w.agv", DOT.to_vec())]).unwrap();
        // Both views are used, and numbered in declaration order.
        assert_eq!(resources.views, [three, DOT.to_vec()]);
        let (code, _) = decode(&resources.logics[1]);
        // Each object the handler shows is set up on entry, in declaration
        // order, starting at its object number modulo its loop's cels: `a`
        // is object 1, with one cel, and `b` object 2, with three. Then
        // each `show` places its object, and showing `b` again moves it.
        assert!(contains(
            &code,
            &[
                Instr::AnimateObj(1),
                Instr::LoadView(1),
                Instr::SetView(1, 1),
                Instr::SetCel(1, 0),
                Instr::IgnoreObjs(1),
                Instr::IgnoreHorizon(1),
                Instr::AnimateObj(2),
                Instr::LoadView(0),
                Instr::SetView(2, 0),
                Instr::SetCel(2, 2),
                Instr::IgnoreObjs(2),
                Instr::IgnoreHorizon(2),
                Instr::Erase(2),
                Instr::Position(2, 10, 50),
                Instr::Draw(2),
                Instr::Erase(1),
                Instr::Position(1, 20, 60),
                Instr::Draw(1),
                Instr::Erase(2),
                Instr::Position(2, 30, 70),
                Instr::Draw(2),
            ]
        ));
        // `c` is only shown where it never can be, so it is not set up.
        assert!(!contains(&code, &[Instr::AnimateObj(3)]));
        // A room that shows nothing sets nothing up.
        let (code, _) = decode(&resources.logics[2]);
        assert!(!contains(&code, &[Instr::IgnoreObjs(1)]));
    }

    #[test]
    fn objects_need_a_shown_picture() {
        // No pictures, and `ego` has no view, but the crab is shown: the
        // interpreter puts no object on the screen until a picture has been
        // shown, so every room draws and shows the black picture, which also
        // clears the crab from the screen in the other room.
        let text = "object ego { location = a; }\n\
                    view v { file = \"v.agv\"; }\n\
                    unmanaged object crab { view = v; }\n\
                    room a { east = b; on enter { crab.show(104, 128); } }\n\
                    room b { west = a; }";
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        assert_eq!(resources.pictures, [BLACK_PICTURE]);
        let black = [
            Instr::AssignN(PICTURE_VAR, 0),
            Instr::LoadPic(PICTURE_VAR),
            Instr::DrawPic(PICTURE_VAR),
            Instr::DiscardPic(PICTURE_VAR),
            Instr::ShowPic,
        ];
        let (code, _) = decode(&resources.logics[1]);
        let mut shown = black.to_vec();
        shown.push(Instr::AnimateObj(1));
        assert!(contains(&code, &shown));
        let (code, _) = decode(&resources.logics[2]);
        assert!(contains(&code, &black));
    }

    #[test]
    fn rooms_are_numbered_by_area() {
        let text = "object ego { location = a; }\n\
                    room a {}\n\
                    area outer { room b {} area inner { room c {} } room d {} }\n\
                    room e {}\n\
                    area outer { area inner { room f {} } room g {} }";
        let file = crate::source::SourceFile::new("t.qv", text);
        let program = crate::parser::parse_source(file).unwrap();
        let (game, diagnostics) = crate::check::check(&program, &mut |_, _: &str| unreachable!());
        let game = game.unwrap_or_else(|| panic!("{diagnostics:?}"));
        // The game's rooms are in the order of their first declarations.
        let names: Vec<&str> = game.rooms.iter().map(|room| room.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d", "e", "f", "g"]);
        // Each area's rooms are numbered together, where the area is first
        // declared: `inner` is c and f, and `outer` b to g, before e.
        assert_eq!(room_numbers(&game), [1, 2, 3, 5, 7, 4, 6]);
    }

    #[test]
    fn reopened_areas_are_entered_and_left_once() {
        // `shore` is reopened after `b`, which is not in it, but its rooms
        // are numbered together, so walking between them stays in it.
        let text = "object ego { location = a; }\n\
                    area shore { \
                        on enter { print(\"enter shore\"); } \
                        on exit { print(\"exit shore\"); } \
                        room a { east = b; } \
                    }\n\
                    room b { west = a; east = c; on enter { print(\"room b\"); } }\n\
                    area shore { \
                        on enter { print(\"enter shore again\"); } \
                        room c { west = b; north = a; on enter { print(\"room c\"); } } \
                    }";
        let resources = compile(text, &[]).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        assert_eq!(game.room(), 1);
        assert_eq!(game.printed(), ["enter shore", "enter shore again"]);
        game.walk(2);
        assert_eq!(game.room(), 3);
        assert_eq!(game.printed(), ["exit shore", "room b"]);
        game.walk(2);
        assert_eq!(game.room(), 2);
        assert_eq!(
            game.printed(),
            ["enter shore", "enter shore again", "room c"]
        );
        game.walk(1);
        assert_eq!(game.room(), 1);
        assert!(game.printed().is_empty());
    }

    #[test]
    fn reopened_rooms_run_every_handler_in_order() {
        use super::super::sim::Event::{Picture, Print, ShowPic};
        // The last `on draw` to assign a picture chooses it, and each
        // handler's locals are its own. The third `on draw` assigns only
        // once `$dark` has been raised, on the next entry.
        let text = "var $dark = 0;\n\
                    object ego { location = r; }\n\
                    picture pa { file = \"a.agp\"; }\n\
                    picture pb { file = \"b.agp\"; }\n\
                    room r { \
                        var $visits = 0; \
                        on draw { picture = pa; } \
                        on enter { var $n = 1; $visits += $n; print(\"first $visits\"); } \
                    }\n\
                    room r { \
                        let $initial = $visits; \
                        on draw { picture = pb; } \
                        on enter { var $n = 10; print(\"second $initial $n\"); } \
                    }\n\
                    room r { \
                        east = r; \
                        on draw { if $dark > 5 { picture = pa; } } \
                        on enter { $dark += 10; } \
                    }";
        let files = [
            ("a.agp", vec![0xF0, 1, 0xFF]),
            ("b.agp", vec![0xF0, 2, 0xFF]),
        ];
        let resources = compile(text, &files).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        let print = |text: &str| Print(text.into());
        assert_eq!(
            game.take(),
            [Picture(1), ShowPic, print("first 1"), print("second 0 10")]
        );
        // Walking out of the east edge enters the room again, which shows
        // only the picture the last handler chose.
        game.walk(2);
        assert_eq!(
            game.take(),
            [Picture(0), ShowPic, print("first 1"), print("second 0 10")]
        );
    }

    #[test]
    fn quitting_in_one_handler_runs_no_later_handler() {
        // `quit(1)` ends the interpreter at once (`QuitGame` calls `Quit`,
        // which calls `exit`, in Sierra's `MAIN.C`), so no later handler
        // of a reopened room runs.
        let text = "object ego { location = r; }\n\
                    room r { on enter { print(\"first\"); quit(); } }\n\
                    room r { on enter { print(\"second\"); } }";
        let resources = compile(text, &[]).unwrap();
        // The second handler's code follows the first's `quit(1)`.
        let (code, messages) = decode(&resources.logics[1]);
        let first = 1 + messages.iter().position(|m| m == b"first").unwrap() as u8;
        let second = 1 + messages.iter().position(|m| m == b"second").unwrap() as u8;
        let at = |instrs: &[Instr]| {
            let wanted = logic::encode(instrs).unwrap();
            code.windows(wanted.len())
                .position(|w| w == wanted)
                .unwrap()
        };
        assert!(at(&[Instr::Print(first), Instr::Quit(1)]) < at(&[Instr::Print(second)]));
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        assert_eq!(game.printed(), ["first"]);
    }

    #[test]
    fn nested_reopened_areas_are_entered_and_left_by_their_rooms() {
        // `island` and `caves` are each reopened after `mainland`. The
        // rooms are numbered beach 1, entrance 2, pool 3, harbor 4 and
        // town 5, and each exit leads east.
        let text = "object ego { location = beach; }\n\
                    area island { \
                        var $island = 0; \
                        on enter { $island += 1; print(\"enter island $island\"); } \
                        on exit { print(\"exit island\"); } \
                        room beach { east = entrance; } \
                        area caves { \
                            var $caves = 0; \
                            on enter { $caves += 1; print(\"enter caves $caves\"); } \
                            on exit { print(\"exit caves\"); } \
                            room entrance { \
                                east = pool; \
                                on enter { $island += 10; $caves += 10; print(\"entrance\"); } \
                            } \
                        } \
                    }\n\
                    area mainland { \
                        on enter { print(\"enter mainland\"); } \
                        on exit { print(\"exit mainland\"); } \
                        room town { east = pool; on enter { print(\"town\"); } } \
                    }\n\
                    area island { \
                        area caves { \
                            room pool { \
                                east = harbor; \
                                on enter { print(\"pool $island $caves\"); } \
                            } \
                        } \
                        room harbor { east = town; on enter { print(\"harbor $island\"); } } \
                    }";
        let resources = compile(text, &[]).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        assert_eq!(game.room(), 1);
        assert_eq!(game.printed(), ["enter island 1"]);
        // Into the caves, staying on the island.
        game.walk(2);
        assert_eq!(game.room(), 2);
        assert_eq!(game.printed(), ["enter caves 1", "entrance"]);
        // Within the caves, into the later fragment: no area changes, and
        // both areas keep their bindings.
        game.walk(2);
        assert_eq!(game.room(), 3);
        assert_eq!(game.printed(), ["pool 11 11"]);
        // Out of the caves, but not off the island.
        game.walk(2);
        assert_eq!(game.room(), 4);
        assert_eq!(game.printed(), ["exit caves", "harbor 11"]);
        // Off the island, onto the mainland.
        game.walk(2);
        assert_eq!(game.room(), 5);
        assert_eq!(game.printed(), ["exit island", "enter mainland", "town"]);
        // Back into the caves: both areas are entered afresh, outermost
        // first.
        game.walk(2);
        assert_eq!(game.room(), 3);
        assert_eq!(
            game.printed(),
            [
                "exit mainland",
                "enter island 1",
                "enter caves 1",
                "pool 1 1"
            ]
        );
    }

    #[test]
    fn areas_with_nothing_to_run_are_not_tested() {
        // An area with nothing to initialize and no entry handler, such as
        // one that only organizes rooms or holds known `let` bindings,
        // needs no test of the previous room, and so no temporary: the room
        // can use every variable.
        let vars: String = (0..218).map(|i| format!("var $v{i} = {i};")).collect();
        let text = format!(
            "object ego {{ location = r; }}\n\
             area org {{ let $k = 5; on exit {{}} \
                 area inner {{ on enter {{}} room r {{ {vars} on enter {{ $v0 = $k; }} }} }} \
             }}"
        );
        let resources = compile(&text, &[]).unwrap();
        let (code, _) = decode(&resources.logics[1]);
        let tests_previous_room = |code: &[u8]| {
            code.windows(3)
                .any(|w| w[0] == 0x04 && w[2] == PREVIOUS_ROOM_VAR)
        };
        assert!(!tests_previous_room(&code));
        // An area with something to run is still tested.
        let resources = compile(
            "object ego { location = r; } area a { var $n = 1; room r {} }",
            &[],
        )
        .unwrap();
        assert!(tests_previous_room(&decode(&resources.logics[1]).0));
    }

    #[test]
    fn each_area_pass_is_left_out_when_empty() {
        // Initializing an area's bindings and running its `on enter` are
        // tested for separately, and each test is left out when it has
        // nothing to run.
        let tests = |area: &str| {
            let text = format!("object ego {{ location = r; }} area a {{ {area} room r {{}} }}");
            let resources = compile(&text, &[]).unwrap();
            let (code, _) = decode(&resources.logics[1]);
            code.windows(3)
                .filter(|w| w[0] == 0x04 && w[2] == PREVIOUS_ROOM_VAR)
                .count()
        };
        assert_eq!(tests("let $k = 5; on enter {}"), 0);
        assert_eq!(tests("var $n = 1;"), 1);
        assert_eq!(tests("on enter { print(\"in\"); }"), 1);
        assert_eq!(tests("var $n = 1; on enter { print(\"in\"); }"), 2);
    }

    #[test]
    fn objects_shown_by_areas() {
        // Objects shown by an area's handlers are set up in every room
        // logic that may run them: on entering the area, or leaving it by
        // an exit. Showing one needs the black picture, as in a room.
        let text = "object ego { location = a; }\n\
                    view v { file = \"v.agv\"; }\n\
                    unmanaged object crab { view = v; }\n\
                    unmanaged object gull { view = v; }\n\
                    area shore { \
                        on enter { crab.show(104, 128); } \
                        on exit { gull.show(10, 20); } \
                        room a { east = b; } \
                        room b { west = a; east = c; } \
                    }\n\
                    room c { west = b; }";
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        assert_eq!(resources.pictures, [BLACK_PICTURE]);
        let setup = |object| Instr::IgnoreObjs(object);
        let logic = |room: usize| decode(&resources.logics[room]).0;
        // Room `a` can enter the area, so it sets up the crab, but cannot
        // leave it.
        assert!(contains(&logic(1), &[setup(1)]));
        assert!(!contains(&logic(1), &[setup(2)]));
        // Room `b` can enter it and leave it.
        assert!(contains(
            &logic(2),
            &[Instr::IgnoreHorizon(1), Instr::AnimateObj(2)]
        ));
        assert!(contains(
            &logic(2),
            &[
                Instr::Erase(2),
                Instr::Position(2, 10, 20),
                Instr::Draw(2),
                Instr::NewRoom(3)
            ]
        ));
        // Room `c` is in no area.
        assert!(!contains(&logic(3), &[Instr::AnimateObj(1)]));
        // The area's entry is tested with the previous room number: the
        // area's rooms are 1 and 2.
        let temp = 32;
        assert!(contains(
            &logic(1),
            &[
                Instr::AssignV(temp, PREVIOUS_ROOM_VAR),
                Instr::SubN(temp, 1),
            ]
        ));
        let entry = logic::encode(&[Instr::If(
            Cond::GreaterN(temp, 1),
            vec![
                Instr::Erase(1),
                Instr::Position(1, 104, 128),
                Instr::Draw(1),
            ],
        )])
        .unwrap();
        assert!(logic(2).windows(entry.len()).any(|w| w == entry));
    }

    #[test]
    fn views_ego_is_given_are_warned_about() {
        // `ego`'s own view is fine, but `wide`, which it is given, walks
        // with cels of different widths. Its warnings name where `ego` is
        // first given it.
        let text = "object ego { location = r; view = e; x = 80; y = 140; }\n\
                    view e { file = \"e.agv\"; }\nview wide { file = \"w.agv\"; }\n\
                    room r { east = r; on enter { ego.set_view(wide); ego.set_view(e); \
                    ego.set_view(wide); } }";
        let file = crate::source::SourceFile::new("t.qv", text);
        let program = crate::parser::parse_source(file).unwrap();
        let files = [
            ("e.agv", DOT.to_vec()),
            ("w.agv", cels_view(&[(3, 4), (4, 4)])),
        ];
        let mut read = |_, path: &str| match files.iter().find(|(name, _)| *name == path) {
            Some((_, data)) => Ok(data.clone()),
            None => Err(std::io::Error::other("no such file")),
        };
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let game = game.unwrap();
        let views: Vec<_> = game.views.iter().map(|v| view::check(v).ok()).collect();
        let found = warnings(&game, &views);
        let at = |span: Option<Span>| span.map(|span| &text[span.start..span.end]);
        let summary: Vec<_> = found
            .iter()
            .map(|d| (d.message.as_str(), at(d.span)))
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "`ego` walks with cels of different widths, which can stop it near \
                     obstacles on AGI",
                    Some("wide")
                ),
                (
                    "`ego` may be unable to walk off the right edge of the screen on AGI",
                    Some("east")
                ),
            ]
        );
        assert_eq!(
            &text[found[0].span.unwrap().start - 13..][..18],
            "ego.set_view(wide)"
        );
        assert_eq!(
            found[1].notes[0].message,
            "the cels of loop 0 of view `wide`, given to `ego` by `ego.set_view`, which the \
             interpreter shows as `ego` walks right, are from 3 to 4 pixels wide"
        );
        assert_eq!(at(found[1].notes[1].span), Some("wide"));
    }

    /// Checks `text`, whose views are all `DOT` but for those in `files`,
    /// returning the game and the views as `compile_v2` checks them.
    fn checked_game(text: &str, files: &[(&str, Vec<u8>)]) -> (Game, Vec<Option<view::Checked>>) {
        let file = crate::source::SourceFile::new("t.qv", text);
        let program = crate::parser::parse_source(file).unwrap();
        let mut read = |_, path: &str| {
            Ok(match files.iter().find(|(name, _)| *name == path) {
                Some((_, data)) => data.clone(),
                None => DOT.to_vec(),
            })
        };
        let (game, diagnostics) = crate::check::check(&program, &mut read);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let game = game.unwrap();
        let views = game.views.iter().map(|v| view::check(v).ok()).collect();
        (game, views)
    }

    #[test]
    fn a_game_can_use_at_most_256_views() {
        let game_of = |count: usize| {
            let mut text =
                String::from("object ego { location = r; view = v0; x = 80; y = 140; }\n");
            let mut calls = String::new();
            for n in 0..count {
                text += &format!("view v{n} {{ file = \"v{n}.agv\"; }}\n");
                calls += &format!("ego.set_view(v{n}); ");
            }
            text += &format!("room r {{ on enter {{ {calls} }} }}");
            text
        };
        // 256 views are numbered. Loading them all in one room is too much
        // for its script buffer, which is reported, but the views fit.
        let text = game_of(256);
        let (game, views) = checked_game(&text, &[]);
        let messages: Vec<String> = lower(&game, &views)
            .unwrap_err()
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert_eq!(messages, ["room `r` may load too many views for AGI"]);
        // The 257th is an error at its path, not a panic.
        let text = game_of(257);
        let (game, views) = checked_game(&text, &[]);
        let errors = lower(&game, &views).unwrap_err();
        let error = errors
            .iter()
            .find(|e| e.message == "too many views for AGI")
            .unwrap();
        let span = error.span.unwrap();
        assert_eq!(&text[span.start..span.end], "\"v256.agv\"");
        assert_eq!(
            error.notes[0].message,
            "this is view 257 of the 257 the game uses, in declaration order"
        );
    }

    #[test]
    fn every_view_that_cannot_reach_the_right_edge_is_named() {
        // `ego`'s own view and two it is given walk right with cels of
        // different widths; one more it is given does not.
        let uneven = cels_view(&[(3, 4), (4, 4)]);
        let text = "object ego { location = r; view = e; x = 80; y = 140; }\n\
                    view e { file = \"u.agv\"; } view a { file = \"u.agv\"; }\n\
                    view b { file = \"b.agv\"; } view c { file = \"u.agv\"; }\n\
                    room r { east = r; on enter { ego.set_view(a); ego.set_view(b); \
                    ego.set_view(c); } }";
        let (game, views) = checked_game(text, &[("u.agv", uneven)]);
        let found = warnings(&game, &views);
        let east: Vec<_> = found
            .iter()
            .filter(|d| d.message.contains("right edge"))
            .collect();
        assert_eq!(east.len(), 1);
        let notes: Vec<(&str, Option<&str>)> = east[0]
            .notes
            .iter()
            .map(|n| {
                (
                    n.message.as_str(),
                    n.span.map(|span| &text[span.start..span.end]),
                )
            })
            .take(5)
            .collect();
        assert_eq!(
            notes,
            [
                (
                    "the cels of loop 0 of `ego`'s view, which the interpreter shows as `ego` \
                     walks right, are from 3 to 4 pixels wide",
                    None
                ),
                (
                    "the cels of loop 0 of view `a`, given to `ego` by `ego.set_view`, which \
                     the interpreter shows as `ego` walks right, are from 3 to 4 pixels wide",
                    None
                ),
                ("`ego` is given the view here", Some("a")),
                (
                    "the cels of loop 0 of view `c`, given to `ego` by `ego.set_view`, which \
                     the interpreter shows as `ego` walks right, are from 3 to 4 pixels wide",
                    None
                ),
                ("`ego` is given the view here", Some("c")),
            ]
        );
        // Each uneven view also has its own walking warning.
        assert_eq!(found.len(), 4);
    }

    /// A game whose `ego` is given views: `keeper`, its own, is view 0,
    /// `diver` view 1 and `gull` view 2. `ego` starts in `r`, is given
    /// `diver` on entering `s`, east of `r`, and `gull` by `t`'s `on draw`,
    /// east of `s`.
    const GIVEN: &str = "object ego { location = r; view = keeper; x = 80; y = 140; }\n\
        view keeper { file = \"v.agv\"; } view diver { file = \"v.agv\"; }\n\
        view gull { file = \"v.agv\"; }\n\
        room r { east = s; }\n\
        room s { west = r; east = t; on enter { ego.set_view(diver); } }\n\
        room t { west = s; on draw { ego.set_view(gull); } }";

    #[test]
    fn set_view_code() {
        let resources = compile(GIVEN, &[("v.agv", DOT.to_vec())]).unwrap();
        // A new game starts `ego` with its own view.
        let (main, _) = decode(&resources.logics[0]);
        assert!(contains(
            &main,
            &[Instr::Set(PLACE_EGO_FLAG), Instr::AssignN(EGO_VIEW_VAR, 0)]
        ));
        // Every room loads and sets the view `ego` has.
        let entry = [
            Instr::AnimateObj(EGO),
            Instr::LoadViewV(EGO_VIEW_VAR),
            Instr::SetViewV(EGO, EGO_VIEW_VAR),
        ];
        for logic in &resources.logics[1..] {
            assert!(contains(&decode(logic).0, &entry));
        }
        // Outside `on draw`, the view is shown at once.
        let (s, _) = decode(&resources.logics[2]);
        assert!(contains(
            &s,
            &[
                Instr::AssignN(EGO_VIEW_VAR, 1),
                Instr::LoadView(1),
                Instr::SetView(EGO, 1)
            ]
        ));
        // In `on draw`, it is only chosen, before `ego` is set up.
        let (t, _) = decode(&resources.logics[3]);
        assert!(contains(
            &t,
            &[Instr::AssignN(EGO_VIEW_VAR, 2), Instr::LoadPic(PICTURE_VAR)]
        ));
        assert!(!contains(&t, &[Instr::LoadView(2)]));
        assert!(!contains(&t, &[Instr::SetView(EGO, 2)]));
    }

    #[test]
    fn ego_keeps_the_view_it_is_given() {
        use super::super::sim::Machine;
        let resources = compile(GIVEN, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = Machine::new(resources.logics);
        game.settle();
        let view = |game: &Machine| (game.room(), game.objects[0].view);
        assert_eq!(view(&game), (1, Some(0)));
        // Entering `s` gives `ego` the diver's view, which it keeps on
        // going back to `r`.
        game.walk(2);
        assert_eq!(view(&game), (2, Some(1)));
        game.walk(4);
        assert_eq!(view(&game), (1, Some(1)));
        // It is saved with the game; restarting gives `ego` its own view
        // again, and restoring the diver's.
        let saved = game.save();
        game.restart();
        assert_eq!(view(&game), (1, Some(0)));
        game.restore(&saved);
        assert_eq!(view(&game), (1, Some(1)));
        assert_eq!(game.vars[usize::from(EGO_VIEW_VAR)], 1);
        // `t`'s `on draw` chooses the gull's view, which `ego` enters with.
        game.walk(2);
        game.walk(2);
        assert_eq!(view(&game), (3, Some(2)));
        game.walk(4);
        assert_eq!(view(&game), (2, Some(1)));
    }

    /// The start of a game whose `ego` has a view and can be steered, with
    /// `rooms` after it.
    fn controlled(rooms: &str) -> String {
        format!(
            "object ego {{ location = r; view = v; x = 80; y = 140; }}\n\
             view v {{ file = \"v.agv\"; }}\n\
             object shell {{ name = \"a shell\"; words = \"shell\"; location = ego; \
             on drop {{ DROP }} }}\n{rooms}"
        )
    }

    /// Compiles [`controlled`]`(rooms)`, dropping the shell with `drop`,
    /// and lets it settle in its first room.
    fn play(rooms: &str, drop: &str) -> super::super::sim::Machine {
        let text = controlled(rooms).replace("DROP", drop);
        let resources = compile(&text, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = super::super::sim::Machine::with_items(resources.logics, &resources.items)
            .with_words(&resources.words)
            .with_views(&[&[1]]);
        game.settle();
        game
    }

    const F2_KEY: (u8, u8) = (0, 60);
    const F3_KEY: (u8, u8) = (0, 61);

    /// Prints whether the player has control.
    const TELL: &str = "if ego.has_control() { print(\"free\"); } else { print(\"held\"); }";

    #[test]
    fn control_is_only_kept_track_of_when_needed() {
        let game = |body: &str| {
            let text = controlled(&format!("room r {{ on key(F2) {{ {body} }} }}"));
            compile(&text.replace("DROP", ""), &[("v.agv", DOT.to_vec())]).unwrap()
        };
        let uses = |body: &str, instrs: &[Instr]| {
            let resources = game(body);
            resources
                .logics
                .iter()
                .any(|logic| contains(&decode(logic).0, instrs))
        };
        let hold = [Instr::Reset(code::HOLD_FLAG)];
        let facing = [Instr::AssignN(code::FACING_VAR, 3)];
        for (body, holds, faces) in [
            ("quit();", false, false),
            ("var $x = ego.x() + ego.y();", false, false),
            ("with ego.suspend_control {}", true, false),
            ("if false { with ego.suspend_control {} }", true, false),
            ("if ego.has_control() { quit(); }", true, false),
            ("if ego.is_facing(west) { quit(); }", false, true),
            (
                "with ego.suspend_control { if !ego.is_facing(west) { quit(); } }",
                true,
                true,
            ),
        ] {
            assert_eq!(uses(body, &hold), holds, "{body}");
            assert_eq!(uses(body, &facing), faces, "{body}");
        }
    }

    #[test]
    fn suspending_control_code() {
        let text = controlled(
            "room r { on key(F2) { with ego.suspend_control { quit(); } } on enter { \
             if ego.is_facing(west) { quit(); } } }",
        );
        let resources = compile(&text.replace("DROP", ""), &[("v.agv", DOT.to_vec())]).unwrap();
        let (room, _) = decode(&resources.logics[1]);
        assert!(contains(
            &room,
            &[
                Instr::Set(code::HOLD_FLAG),
                Instr::ProgramControl,
                Instr::AssignN(EGO_DIR_VAR, 0),
                Instr::Quit(1),
                Instr::Reset(code::HOLD_FLAG),
                Instr::PlayerControl,
            ]
        ));
        // Before each room's logic runs, a room change ends a hold, one still
        // there is enforced, and then
        // `ego`'s facing is updated.
        let (main, _) = decode(&resources.logics[0]);
        let face = |cond, way| Instr::If(cond, vec![Instr::AssignN(code::FACING_VAR, way)]);
        assert!(contains(
            &main,
            &[
                Instr::If(
                    Cond::IsSet(NEW_ROOM_FLAG),
                    vec![Instr::Reset(code::HOLD_FLAG)],
                ),
                Instr::If(
                    Cond::IsSet(code::HOLD_FLAG),
                    vec![Instr::ProgramControl, Instr::AssignN(EGO_DIR_VAR, 0)],
                ),
                face(Cond::EqualN(EGO_DIR_VAR, 1), 1),
                face(
                    Cond::All(vec![
                        Cond::GreaterN(EGO_DIR_VAR, 1),
                        Cond::LessN(EGO_DIR_VAR, 5)
                    ]),
                    3
                ),
                face(Cond::EqualN(EGO_DIR_VAR, 5), 5),
                face(Cond::GreaterN(EGO_DIR_VAR, 5), 7),
                Instr::CallV(ROOM_VAR),
            ]
        ));
    }

    #[test]
    fn control_is_suspended_for_the_block() {
        let rooms = format!(
            "room r {{ on key(F2) {{ {TELL} with ego.suspend_control {{ {TELL} }} {TELL} \
             with ego.suspend_control {{ {TELL} }} }} }}"
        );
        let mut game = play(
            &rooms,
            &format!("with ego.suspend_control {{ {TELL} }} {TELL}"),
        );
        // `ego` is walking left. The block stops it, and the player can
        // walk it again at once.
        game.steer(7);
        game.cycle();
        let x = game.objects[0].x;
        assert_eq!(x, 79);
        for _ in 0..2 {
            game.press(F2_KEY.0, F2_KEY.1);
            assert_eq!(game.printed(), ["free", "held", "free", "held"]);
            assert_eq!((game.objects[0].x, game.control), (x, true));
            assert!(!game.flags[usize::from(code::HOLD_FLAG)]);
            game.cycle();
            assert_eq!(game.objects[0].x, x);
        }
        game.steer(3);
        game.cycle();
        assert_eq!(game.objects[0].x, x + 1);
        // A command's handler does the same.
        game.type_line("drop shell");
        assert_eq!(game.printed(), ["held", "free"]);
        assert_eq!((game.objects[0].x, game.control), (x + 1, true));
    }

    #[test]
    fn the_default_action_runs_once_around_a_block() {
        // Whichever `default()` comes first drops the shell, the one in the
        // block or the one out of it, and the other does nothing. The locals must not share
        // the flag that records it.
        let block = format!(
            "with ego.suspend_control {{ let $in = ego.has_control(); default(); \
                             print(\"in $in\"); {TELL} }}"
        );
        let before = format!(
            "let $out = ego.has_control(); default(); {block} \
                              print(\"out $out\"); {TELL}"
        );
        let after = format!(
            "{block} let $out = ego.has_control(); default(); \
                             print(\"out $out\"); {TELL}"
        );
        for drop in [before, after] {
            let mut game = play("room r {}", &drop);
            assert_eq!(game.items[1], 255);
            // It works each time, so nothing is left over from the last.
            for _ in 0..2 {
                game.steer(7);
                game.cycle();
                game.type_line("drop shell");
                assert_eq!(
                    game.printed(),
                    ["Dropped.", "in false", "held", "out true", "free"],
                    "{drop}"
                );
                assert_eq!(game.items[1], game.room());
                assert!(game.control && !game.flags[usize::from(code::HOLD_FLAG)]);
                game.type_line("take shell");
                assert_eq!(game.printed(), ["Taken."]);
            }
        }
    }

    #[test]
    fn a_hold_keeps_the_arrow_keys_from_moving_ego() {
        // Nothing outlasts a block yet, so the hold is set by hand, as a
        // scripted walk or animation will leave it.
        let rooms = format!(
            "room r {{ on key(F2) {{ {TELL} if ego.is_facing(east) \
             {{ print(\"east\"); }} }} on key(F3) {{ with ego.suspend_control {{}} {TELL} }} }}"
        );
        let mut game = play(&rooms, "");
        game.flags[usize::from(code::HOLD_FLAG)] = true;
        // Even if the player had been given control, by a restore, and had
        // pressed an arrow key, `ego` neither moves nor turns.
        for _ in 0..3 {
            game.control = true;
            game.steer(7);
            game.press(F2_KEY.0, F2_KEY.1);
            assert_eq!(game.printed(), ["held", "east"]);
            assert_eq!((game.objects[0].x, game.control), (80, false));
        }
        // It is saved and restored.
        let saved = game.save();
        game.restart();
        assert!(game.control);
        game.press(F2_KEY.0, F2_KEY.1);
        assert_eq!(game.printed(), ["free", "east"]);
        game.restore(&saved);
        assert!(!game.control);
        game.press(F2_KEY.0, F2_KEY.1);
        assert_eq!(game.printed(), ["held", "east"]);
        // A block joins it, and ends it, as nothing is under way.
        game.press(F3_KEY.0, F3_KEY.1);
        assert_eq!(game.printed(), ["free"]);
        assert!(game.control);
    }

    #[test]
    fn a_room_change_gives_control_back() {
        // Leaving `r` in a block runs its area's `on exit`, whose own block
        // joins the hold, so the rest of that handler is still held. The
        // next room starts without one, from its `on draw`.
        let rooms = format!(
            "var $drawn = false; area a {{ on exit {{ {TELL} with ego.suspend_control {{ {TELL} }} {TELL} }}\n\
             room r {{ east = s; on key(F2) {{ with ego.suspend_control {{ ego.move_to(s); }} }} \
             on key(F3) {{ ego.move_to(s); }} }} }}\n\
             room s {{ on draw {{ if ego.has_control() {{ $drawn = true; }} }} \
             on enter {{ if $drawn {{ print(\"drawn free\"); }} {TELL} }} }}"
        );
        let held = ["held", "held", "held", "drawn free", "free"];
        let free = ["free", "held", "free", "drawn free", "free"];
        let start = || play(&rooms, "with ego.suspend_control { ego.move_to(s); }");
        let mut game = start();
        game.press(F2_KEY.0, F2_KEY.1);
        game.settle();
        assert_eq!(game.printed(), held);
        assert!(game.control);
        let mut game = start();
        game.press(F3_KEY.0, F3_KEY.1);
        game.settle();
        assert_eq!(game.printed(), free);
        // Walking out.
        let mut game = start();
        game.walk(2);
        assert_eq!(game.printed(), free);
        // From an object's handler, whose move this logic only learns of as
        // it runs, in a block and out of one.
        let mut game = start();
        game.type_line("drop shell");
        game.settle();
        assert_eq!(game.printed(), held);
        assert!(game.control && !game.flags[usize::from(code::HOLD_FLAG)]);
        let mut game = play(&rooms, "ego.move_to(s);");
        game.type_line("drop shell");
        game.settle();
        assert_eq!(game.printed(), free);
    }

    type Machine = super::super::sim::Machine;

    /// Prints that a walk has ended, and how, and whether the player has
    /// control.
    fn told(name: &str) -> String {
        format!(
            "if ego.walk_blocked() {{ print(\"{name} blocked\"); }} \
             else {{ print(\"{name} reached\"); }} {TELL}"
        )
    }

    /// Runs cycles until something is printed, and returns it and how many
    /// cycles it took.
    fn until_told(game: &mut Machine) -> (Vec<String>, usize) {
        for cycles in 1..=400 {
            assert!(!game.cycle(), "changed rooms");
            let printed = game.printed();
            if !printed.is_empty() {
                return (printed, cycles);
            }
        }
        panic!("the walk does not end");
    }

    fn whereabouts(game: &Machine) -> (u8, u8) {
        (game.objects[0].x, game.objects[0].y)
    }

    fn press(game: &mut Machine, key: (u8, u8)) {
        assert!(!game.press(key.0, key.1), "changed rooms");
    }

    #[test]
    fn a_walk_stops_less_than_a_step_from_its_target() {
        for (way, dx, dy) in [
            ("north", 0, -1),
            ("south", 0, 1),
            ("east", 1, 0),
            ("west", -1, 0),
        ] {
            for (distance, step) in [
                (0, 1),
                (1, 1),
                (8, 1),
                (8, 2),
                (9, 2),
                (1, 2),
                (3, 4),
                (15, 4),
                (20, 7),
            ] {
                // Worked out once, as it starts.
                let mut game = play(
                    &format!(
                        "var $d = {distance}; room r {{ on key(F2) {{ ego.walk({way}, $d, {step}); \
                         $d = 100; }} on walk_end(ego) {{ {} }} }}",
                        told("walk")
                    ),
                    "",
                );
                press(&mut game, F2_KEY);
                assert!(!game.control);
                let (printed, cycles) = until_told(&mut game);
                let case = format!("{way} {distance} {step}");
                // It had a hold of its own, which has ended.
                assert_eq!(printed, ["walk reached", "free"], "{case}");
                let steps = distance / step;
                // It ends in the cycle after its last step.
                assert_eq!(cycles, usize::try_from(steps.max(1)).unwrap(), "{case}");
                let moved = |from: u8, by: i32| u8::try_from(i32::from(from) + by).unwrap();
                let wanted = (moved(80, dx * steps * step), moved(140, dy * steps * step));
                assert_eq!(whereabouts(&game), wanted, "{case}");
                assert!(game.control);
                // Once only, and the player then moves it as usual.
                for _ in 0..3 {
                    game.cycle();
                }
                assert_eq!(
                    (game.printed(), whereabouts(&game)),
                    (vec![], wanted),
                    "{case}"
                );
                game.steer(3);
                game.cycle();
                assert_eq!(whereabouts(&game), (wanted.0 + 1, wanted.1), "{case}");
            }
        }
    }

    #[test]
    fn a_walk_never_takes_an_exit() {
        let game = |x: u8, y: u8, walk: &str| {
            let text = controlled(&format!(
                "room r {{ north = s; south = s; east = s; west = s;\n\
                 on key(F2) {{ ego.walk({walk}); }} on walk_end(ego) {{ {} }} }}\n\
                 room s {{ on enter {{ print(\"left\"); }} }}",
                told("walk")
            ))
            .replace("DROP", "")
            .replace("x = 80; y = 140;", &format!("x = {x}; y = {y};"));
            let resources = compile(&text, &[("v.agv", DOT.to_vec())]).unwrap();
            let mut game =
                Machine::with_items(resources.logics, &resources.items).with_views(&[&[1]]);
            game.settle();
            press(&mut game, F2_KEY);
            game
        };
        for (x, y, walk, to, result) in [
            // Exactly to each edge, and the horizon.
            (8, 100, "west, 8, 2", (0, 100), "reached"),
            (151, 100, "east, 8", (159, 100), "reached"),
            (80, 45, "north, 8, 4", (80, 37), "reached"),
            (80, 159, "south, 8", (80, 167), "reached"),
            // Past them, with steps they cut short or that fit.
            (5, 100, "west, 8, 2", (0, 100), "blocked"),
            (6, 100, "west, 8, 2", (0, 100), "blocked"),
            (157, 100, "east, 200, 4", (159, 100), "blocked"),
            (80, 40, "north, 255", (80, 37), "blocked"),
            (80, 160, "south, 255, 3", (80, 167), "blocked"),
            // The target is past the edge, but the last whole step is not.
            (4, 100, "west, 5, 2", (0, 100), "reached"),
            // A step cut short less than a step from the target.
            (3, 100, "west, 4, 2", (0, 100), "blocked"),
            // Starting there.
            (0, 100, "west, 4", (0, 100), "blocked"),
            (159, 100, "east, 4, 4", (159, 100), "blocked"),
            (80, 37, "north, 4", (80, 37), "blocked"),
            (80, 167, "south, 4", (80, 167), "blocked"),
            (0, 100, "west, 1, 2", (0, 100), "reached"),
            (80, 37, "north, 0", (80, 37), "reached"),
        ] {
            let mut game = game(x, y, walk);
            let (printed, _) = until_told(&mut game);
            assert_eq!(
                printed,
                [&format!("walk {result}"), "free"],
                "{x} {y} {walk}"
            );
            assert_eq!(whereabouts(&game), to, "{x} {y} {walk}");
            for _ in 0..3 {
                assert!(!game.cycle(), "{x} {y} {walk}");
            }
        }
        // The player still takes them.
        let mut game = game(0, 100, "west, 4");
        until_told(&mut game);
        game.steer(7);
        game.cycle();
        assert!(game.cycle());
    }

    #[test]
    fn a_walk_that_gets_no_nearer_is_blocked() {
        let start = |walk: &str| {
            let mut game = play(
                &format!(
                    "room r {{ on key(F2) {{ ego.walk({walk}); }} on walk_end(ego) {{ {} }} }}",
                    told("walk")
                ),
                "",
            );
            press(&mut game, F2_KEY);
            game
        };
        // Something in the way, met on the way or from the start.
        let mut game = start("east, 50, 2");
        game.cycle();
        assert_eq!(whereabouts(&game).0, 84);
        game.blocked = true;
        let (printed, cycles) = until_told(&mut game);
        assert_eq!(
            (printed, cycles),
            (vec!["walk blocked".into(), "free".into()], 3)
        );
        assert_eq!(whereabouts(&game).0, 84);
        // `ego` standing still for one cycle, again and again, is not.
        let mut game = start("east, 10");
        for step in 0..9 {
            game.blocked = true;
            game.cycle();
            game.blocked = false;
            game.cycle();
            assert_eq!((whereabouts(&game).0, game.printed().len()), (82 + step, 0));
        }
        assert_eq!(until_told(&mut game).0, ["walk reached", "free"]);
        assert_eq!(whereabouts(&game).0, 90);
        // A walk of less than a step reaches its target even then.
        let mut game = play(
            &format!(
                "room r {{ on key(F2) {{ ego.walk(east, 3, 4); }} on walk_end(ego) {{ {} }} }}",
                told("walk")
            ),
            "",
        );
        game.blocked = true;
        press(&mut game, F2_KEY);
        assert_eq!(
            until_told(&mut game),
            (vec!["walk reached".into(), "free".into()], 1)
        );
    }

    #[test]
    fn a_walk_allows_for_ego_being_moved() {
        let start = |walk: &str| {
            let mut game = play(
                &format!(
                    "room r {{ on key(F2) {{ ego.walk({walk}); }} on walk_end(ego) {{ {} }} }}",
                    told("walk")
                ),
                "",
            );
            press(&mut game, F2_KEY);
            game
        };
        let reached = ["walk reached", "free"];
        // Moved back once by a cel or a view, it walks the whole way again,
        // however slow it is, and in every direction.
        for (walk, by, to) in [
            ("east, 30", (-60, 0), (110, 140)),
            ("west, 30", (60, 0), (50, 140)),
            ("north, 30", (0, 20), (80, 110)),
            ("south, 20, 2", (0, -90), (80, 160)),
            // Aside, which does not matter.
            ("east, 30, 3", (0, -50), (110, 90)),
            // Forward, but not past the target.
            ("east, 30, 2", (10, 0), (110, 140)),
        ] {
            let mut game = start(walk);
            game.cycle();
            let ego = &mut game.objects[0];
            ego.x = ego.x.wrapping_add_signed(by.0);
            ego.y = ego.y.wrapping_add_signed(by.1);
            assert_eq!(until_told(&mut game).0, reached, "{walk}");
            assert_eq!(whereabouts(&game), to, "{walk}");
        }
        // Moved past its target, it stops at once.
        let mut game = start("east, 30");
        game.objects[0].x = 130;
        assert_eq!(until_told(&mut game).1, 1);
        assert_eq!(whereabouts(&game).0, 130);
        // A distance as long as can be, moved back, does not look short.
        let mut game = start("east, 255");
        game.objects[0].x = 0;
        let (printed, cycles) = until_told(&mut game);
        assert_eq!(printed, ["walk blocked", "free"]);
        assert_eq!((whereabouts(&game).0, cycles), (159, 161));
        // Moved back again and again, it ends.
        let mut game = start("east, 75");
        let mut cycles = 0;
        while game.printed().is_empty() {
            assert!(!game.cycle());
            if whereabouts(&game).0 >= 153 {
                game.objects[0].x = 149;
            }
            cycles += 1;
            assert!(cycles < 200, "it never ends");
        }
        assert!(game.control);
    }

    #[test]
    fn a_hold_lasts_until_walks_and_their_handlers_have_ended() {
        let rooms = |end: &str, more: &str| {
            format!(
                "var $n = 0; area a {{ on walk_end(ego) {{ $n += 1; print(\"area $n\"); {TELL} {end} }}\n\
                 room r {{ on walk_end(ego) {{ print(\"room $n\"); {TELL} }}\n\
                 on key(F2) {{ with ego.suspend_control {{ ego.walk(west, 4, 2); }} {TELL} }}\n\
                 on key(F3) {{ {TELL} {more} }} }} }}"
            )
        };
        // The end handlers are held, and a key pressed in the same moment is
        // not.
        let mut game = play(&rooms("", ""), "");
        press(&mut game, F2_KEY);
        assert_eq!(game.printed(), ["held"]);
        game.cycle();
        assert_eq!(game.printed(), [""; 0]);
        assert!(!game.control);
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["area 1", "held", "room 1", "held", "free"]);
        assert!(game.control);
        assert_eq!(whereabouts(&game).0, 76);

        // A handler that starts another walk keeps the hold, and the room's
        // does not run for the old one.
        let mut game = play(&rooms("if $n < 3 { ego.walk(east, 2, 2); }", ""), "");
        press(&mut game, F2_KEY);
        game.printed();
        for (n, x) in [(1, 78), (2, 80)] {
            assert_eq!(until_told(&mut game).0, [&format!("area {n}"), "held"]);
            assert!(!game.control);
            assert_eq!(whereabouts(&game).0, x);
        }
        assert_eq!(
            until_told(&mut game).0,
            ["area 3", "held", "room 3", "held"]
        );
        assert!(game.control);

        // `stop` in a handler discards the room's event, and the hold ends
        // after it. A block in one joins the hold.
        for end in ["ego.stop();", "with ego.suspend_control { ego.stop(); }"] {
            let mut game = play(&rooms(&format!("{end} {TELL}"), ""), "");
            press(&mut game, F2_KEY);
            game.printed();
            assert_eq!(until_told(&mut game).0, ["area 1", "held", "held"]);
            assert!(game.control);
        }

        // Stopping a walk from a shortcut ends the hold as the handler ends.
        let mut game = play(&rooms("", &format!("ego.stop(); {TELL}")), "");
        press(&mut game, F2_KEY);
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["held", "held", "held"]);
        assert!(game.control);
        let x = whereabouts(&game).0;
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["free", "free"]);
        assert_eq!(whereabouts(&game).0, x);

        // A block that begins during a walk waits for it, and does not stop
        // it. One that starts nothing ends at once.
        let more = format!("with ego.suspend_control {{ {TELL} }} {TELL}");
        let mut game = play(&rooms("", &more), "");
        press(&mut game, F2_KEY);
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["held"; 4]);
        assert_eq!(
            until_told(&mut game).0,
            ["area 1", "held", "room 1", "held"]
        );
        assert_eq!(whereabouts(&game).0, 76);
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["free", "held", "free"]);
    }

    #[test]
    fn each_handler_of_a_key_ends_the_hold_it_stops() {
        // Two fragments of the room handle the key and the walk's end. The
        // hold ends with the first's handler, and `stop` in the first
        // handler of the event keeps the second's from running.
        let rooms = format!(
            "room r {{ on key(F2) {{ with ego.suspend_control {{ ego.walk(west, 9); }} }}\n\
             on key(F3) {{ ego.stop(); {TELL} }} on walk_end(ego) {{ print(\"one\"); ego.stop(); }} }}\n\
             room r {{ on key(F3) {{ {TELL} }} on walk_end(ego) {{ print(\"two\"); }} }}"
        );
        let mut game = play(&rooms, "");
        press(&mut game, F2_KEY);
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["held", "free"]);
        press(&mut game, F2_KEY);
        assert_eq!(until_told(&mut game).0, ["one"]);
        assert!(game.control);
    }

    #[test]
    fn a_block_that_joins_a_hold_does_not_end_it() {
        // The second block stops the walk the first one waits for, from a
        // shortcut of the room or its area, or a command. The hold lasts
        // until that handler ends.
        let stop = format!("with ego.suspend_control {{ ego.stop(); {TELL} }} {TELL}");
        let rooms = format!(
            "area a {{ on key(F3) {{ {stop} }}\n\
             room r {{ on key(F1) {{ {stop} }}\n\
             on key(F2) {{ with ego.suspend_control {{ ego.walk(west, 40); }} }} }} }}"
        );
        type Stop = fn(&mut Machine) -> bool;
        let stops: [Stop; 3] = [
            |game| game.press(0, 0x3B),
            |game| game.press(F3_KEY.0, F3_KEY.1),
            |game| game.type_line("drop shell"),
        ];
        for stop_it in stops {
            let mut game = play(&rooms, &stop);
            press(&mut game, F2_KEY);
            game.cycle();
            game.printed();
            assert!(!stop_it(&mut game));
            assert_eq!(game.printed(), ["held", "held"]);
            assert!(game.control);
            assert!(!game.flags[usize::from(code::HOLD_FLAG)]);
            // With no hold to join, the block's own ends with it.
            press(&mut game, (0, 0x3B));
            assert_eq!(game.printed(), ["held", "free"]);
        }
    }

    #[test]
    fn stopping_a_walk_on_exit_does_not_end_the_blocks_hold() {
        // The block that moves `ego` is still running as the areas' `on exit`
        // do, whether it is in a shortcut or a command.
        let exit = format!("on exit {{ ego.stop(); {TELL} }}");
        let leave = "with ego.suspend_control { ego.move_to(s); }";
        let rooms = format!(
            "area a {{ {exit} area b {{ {exit} room r {{\n\
             on key(F2) {{ with ego.suspend_control {{ ego.walk(west, 40); }} }}\n\
             on key(F3) {{ {leave} }} }} }} }}\n\
             room s {{ on enter {{ {TELL} }} }}"
        );
        for command in [false, true] {
            let mut game = play(&rooms, leave);
            press(&mut game, F2_KEY);
            game.printed();
            assert!(if command {
                game.type_line("drop shell")
            } else {
                game.press(F3_KEY.0, F3_KEY.1)
            });
            game.settle();
            assert_eq!(game.printed(), ["held", "held", "free"], "{command}");
            assert!(game.control);
        }
    }

    #[test]
    fn a_walk_replaces_another() {
        let rooms = format!(
            "room r {{ on key(F2) {{ ego.walk(west, 40, 4); }} on key(F3) {{ ego.walk(east, 3); \
             {TELL} }} on walk_end(ego) {{ {} }} }}",
            told("walk")
        );
        let mut game = play(
            &rooms,
            "ego.stop(); if ego.walk_blocked() { print(\"b\"); }",
        );
        press(&mut game, F2_KEY);
        game.cycle();
        assert_eq!(whereabouts(&game).0, 72);
        // The step is the new walk's from its first.
        press(&mut game, F3_KEY);
        assert_eq!(
            (game.printed(), whereabouts(&game).0),
            (vec!["held".to_string()], 73)
        );
        assert!(!game.control);
        assert_eq!(until_told(&mut game).0, ["walk reached", "free"]);
        assert_eq!(whereabouts(&game).0, 75);
        // Stopped by a command, it has no event, and gives control back.
        press(&mut game, F2_KEY);
        game.type_line("drop shell");
        assert_eq!(game.printed(), [""; 0]);
        assert!(game.control);
        let x = whereabouts(&game).0;
        for _ in 0..3 {
            game.cycle();
        }
        assert_eq!((game.printed(), whereabouts(&game).0), (vec![], x));
        // `walk_blocked` lasts until the next walk.
        game.objects[0].x = 0;
        press(&mut game, F2_KEY);
        assert_eq!(until_told(&mut game).0, ["walk blocked", "free"]);
        press(&mut game, F3_KEY);
        game.type_line("take shell");
        game.printed();
        game.type_line("drop shell");
        assert_eq!(game.printed(), [""; 0]);
    }

    #[test]
    fn arrow_keys_do_nothing_during_a_walk() {
        let rooms = format!(
            "room r {{ on key(F2) {{ ego.walk(west, 10, 2); }} on key(F3) {{ if ego.is_facing(north) \
             {{ print(\"north\"); }} }} on walk_end(ego) {{ {TELL} }} }}"
        );
        let mut game = play(&rooms, "");
        game.steer(1);
        game.cycle();
        press(&mut game, F2_KEY);
        while game.printed().is_empty() {
            // Even if a restore had given the player control.
            game.control = true;
            game.steer(3);
            game.cycle();
        }
        assert_eq!(whereabouts(&game), (70, 139));
        // Neither they nor the walk have turned `ego`.
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["north"]);
        game.steer(3);
        game.cycle();
        assert_eq!(whereabouts(&game), (71, 139));
    }

    #[test]
    fn a_room_change_cancels_a_walk() {
        let rooms = format!(
            "area a {{ on walk_end(ego) {{ {} }} room r {{ on key(F2) {{ \
             with ego.suspend_control {{ ego.walk(west, 40, 4); }} }} \
             on key(F3) {{ ego.move_to(s); }} }}\n\
             room s {{ on enter {{ {TELL} if ego.walk_blocked() {{ print(\"b\"); }} }} \
             on key(F2) {{ ego.walk(east, 2); }} }} }}",
            told("walk")
        );
        for command in [false, true] {
            let mut game = play(&rooms, "ego.move_to(s);");
            press(&mut game, F2_KEY);
            game.cycle();
            assert!(if command {
                game.type_line("drop shell")
            } else {
                game.press(F3_KEY.0, F3_KEY.1)
            });
            game.settle();
            assert_eq!(game.printed(), ["free"]);
            let x = whereabouts(&game).0;
            for _ in 0..5 {
                game.cycle();
            }
            assert_eq!((game.printed(), whereabouts(&game).0), (vec![], x));
            // At its normal speed.
            game.steer(7);
            game.cycle();
            assert_eq!(whereabouts(&game).0, x - 1);
            press(&mut game, F2_KEY);
            assert_eq!(until_told(&mut game).0, ["walk reached", "free"]);
            assert_eq!(whereabouts(&game).0, x + 1);
        }
        // A handler may leave the room too, which discards the rest.
        let mut game = play(
            "area a { on walk_end(ego) { ego.move_to(s); }\n\
             room r { on key(F2) { ego.walk(west, 1); } on walk_end(ego) { print(\"r\"); } }\n\
             room s { on enter { print(\"s\"); } on walk_end(ego) { print(\"end\"); } } }",
            "",
        );
        press(&mut game, F2_KEY);
        assert!(game.cycle());
        game.settle();
        game.cycle();
        assert_eq!(game.printed(), ["s"]);
    }

    #[test]
    fn a_walk_is_saved_and_a_restart_forgets_it() {
        let rooms = format!(
            "room r {{ on key(F2) {{ with ego.suspend_control {{ ego.walk(west, 20, 2); }} }} \
             on key(F3) {{ {TELL} }} on walk_end(ego) {{ {} }} }}",
            told("walk")
        );
        let mut game = play(&rooms, "");
        press(&mut game, F2_KEY);
        for _ in 0..3 {
            game.cycle();
        }
        let saved = game.save();
        game.restart();
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["free"]);
        let start = whereabouts(&game);
        game.cycle();
        assert_eq!(whereabouts(&game), start);
        game.steer(3);
        game.restore(&saved);
        assert!(!game.control);
        assert_eq!(until_told(&mut game).0, ["walk reached", "held"]);
        assert_eq!(whereabouts(&game).0, 60);
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["free"]);
    }

    #[test]
    fn walks_start_in_every_handler() {
        // `on enter` starts one as the game does, and a command's handler
        // after the room's logic has run.
        let rooms = "area a { on enter { ego.walk(east, 2); }\n\
             room r { on walk_end(ego) { let $x = ego.x(); print(\"at $x\"); } } }";
        let mut game = play(rooms, "ego.walk(west, 6, 3);");
        assert_eq!(until_told(&mut game).0, ["at 82"]);
        game.type_line("drop shell");
        assert_eq!(whereabouts(&game).0, 79);
        assert_eq!(until_told(&mut game).0, ["at 76"]);
    }

    #[test]
    fn a_walks_step_is_known_and_at_least_1() {
        let errors = |walk: &str| {
            let text = controlled(&format!(
                "var $v = 2; let $two = 2; room r {{ on key(F2) {{ ego.walk({walk}); }} }}"
            ));
            match compile(&text.replace("DROP", ""), &[("v.agv", DOT.to_vec())]) {
                Ok(_) => Vec::new(),
                Err(errors) => errors.into_iter().map(|e| e.message).collect(),
            }
        };
        assert_eq!(errors("west, $v * 9, $two * 2"), [""; 0]);
        assert_eq!(errors("west, 255, 255"), [""; 0]);
        assert_eq!(
            errors("west, 4, $v"),
            ["the step given to `ego.walk` must be known when the game is compiled"]
        );
        assert_eq!(
            errors("west, 4, $two - 2"),
            ["the step given to `ego.walk` must be at least 1"]
        );
        assert_eq!(errors("west, 256").len(), 1);
        assert_eq!(errors("west, 4, 256").len(), 1);
    }

    #[test]
    fn only_games_with_walks_have_their_code() {
        let game = |body: &str| {
            let text = controlled(&format!("room r {{ on key(F2) {{ {body} }} }}"));
            compile(&text.replace("DROP", ""), &[("v.agv", DOT.to_vec())]).unwrap()
        };
        for (body, walks) in [
            ("with ego.suspend_control {}", false),
            ("ego.walk(west, 1);", true),
            ("ego.stop();", false),
            ("if ego.walk_blocked() { quit(); }", true),
        ] {
            let found = game(body)
                .logics
                .iter()
                .any(|logic| contains(&decode(logic).0, &[Instr::Reset(walk::WALK_END_FLAG)]));
            assert_eq!(found, walks, "{body}");
        }
        // They take 7 variables.
        let fits = |count: usize, body: &str| {
            let vars: String = (0..count).map(|i| format!("var $v{i} = 1;")).collect();
            let text = controlled(&format!("{vars} room r {{ on key(F2) {{ {body} }} }}"));
            compile(&text.replace("DROP", ""), &[("v.agv", DOT.to_vec())]).is_ok()
        };
        assert!(fits(218, "") && !fits(219, ""));
        assert!(fits(211, "ego.walk(west, 1);") && !fits(212, "ego.walk(west, 1);"));
    }

    #[test]
    fn on_walk_end_cannot_change_the_picture() {
        let text = "object ego { location = r; view = v; x = 80; y = 140; }\n\
             view v { file = \"v.agv\"; } picture p { file = \"p.agp\"; }\n\
             room r { on walk_end(ego) { picture = p; } }";
        let files = [("v.agv", DOT.to_vec()), ("p.agp", vec![0xFF])];
        let errors = compile(text, &files).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["`on walk_end` cannot change the picture on AGI"]);
    }

    #[test]
    fn ego_faces_the_way_the_player_walks_it() {
        let ask = "if ego.is_facing(north) { print(\"n\"); } if ego.is_facing(south) \
                   { print(\"s\"); } if ego.is_facing(east) { print(\"e\"); } \
                   if ego.is_facing(west) { print(\"w\"); }";
        let rooms = format!(
            "room r {{ west = s; on key(F2) {{ {ask} }} on key(F3) {{ with ego.suspend_control \
             {{ {ask} }} ego.set_view(v); }} }} room s {{ on enter {{ {ask} }} }}"
        );
        let mut game = play(&rooms, "");
        let facing = |game: &mut super::super::sim::Machine, key: (u8, u8)| {
            game.press(key.0, key.1);
            game.printed().concat()
        };
        assert_eq!(facing(&mut game, F2_KEY), "e");
        for (dir, way) in [
            (1, "n"),
            (2, "e"),
            (3, "e"),
            (4, "e"),
            (5, "s"),
            (6, "w"),
            (7, "w"),
            (8, "w"),
        ] {
            game.steer(dir);
            // At once, and it lasts once `ego` stops.
            assert_eq!(facing(&mut game, F2_KEY), way, "{dir}");
            game.steer(0);
            assert_eq!(facing(&mut game, F2_KEY), way, "{dir}");
        }
        // Neither suspending control nor another view changes it.
        game.steer(5);
        assert_eq!(facing(&mut game, F3_KEY), "s");
        assert_eq!(facing(&mut game, F2_KEY), "s");
        // It is kept from room to room, saved, and starts again.
        game.steer(7);
        game.walk(4);
        assert_eq!(game.printed(), ["w"]);
        let saved = game.save();
        game.restart();
        assert_eq!(facing(&mut game, F2_KEY), "e");
        game.restore(&saved);
        assert_eq!(game.vars[usize::from(code::FACING_VAR)], 7);
    }

    #[test]
    fn ego_position() {
        let tell = "let $x = ego.x(); let $y = ego.y(); print(\"NAME $x $y\");";
        let at = |name: &str| tell.replace("NAME", name);
        let rooms = format!(
            "var $gx = ego.x(); var $gy = ego.y(); var $dx = 0; var $dy = 0;\n\
             area a {{ var $ax = ego.x(); var $ay = ego.y();\n\
             on enter {{ print(\"global $gx $gy area $ax $ay\"); }}\n\
             room r {{ east = s; var $rx = ego.x(); on draw {{ $dx = ego.x(); $dy = ego.y(); }}\n\
             on enter {{ print(\"draw $dx $dy room $rx\"); {} }}\n\
             on key(F2) {{ {} if ego.x() + 1 == 80 && ego.y() > ego.x() {{ print(\"sum\"); }} \
             ego.move_to(s, 20, 60); }}\n\
             on key(F3) {{ ego.move_to(s); }} }} }}\n\
             room s {{ on draw {{ $dx = ego.x(); $dy = ego.y(); }}\n\
             on enter {{ print(\"draw $dx $dy\"); {} }} on key(F2) {{ ego.move_to(r); }} }}",
            at("enter"),
            at("key"),
            at("enter"),
        );
        let mut game = play(&rooms, "");
        // Everything sees the starting position, before `ego` is there too.
        let start = [
            "global 80 140 area 80 140",
            "draw 80 140 room 80",
            "enter 80 140",
        ];
        assert_eq!(game.printed(), start);
        // A move with a position.
        game.steer(7);
        game.cycle();
        game.steer(0);
        game.press(F2_KEY.0, F2_KEY.1);
        game.settle();
        assert_eq!(
            game.printed(),
            ["key 79 140", "sum", "draw 20 60", "enter 20 60"]
        );
        // One without keeps `ego`'s own, and so does the area's binding,
        // which is set again as it is entered.
        game.press(F2_KEY.0, F2_KEY.1);
        game.settle();
        assert_eq!(
            game.printed(),
            [
                "global 80 140 area 20 60",
                "draw 20 60 room 20",
                "enter 20 60"
            ]
        );
        // Walking in, at the opposite edge.
        game.walk(2);
        assert_eq!(game.printed(), ["draw 0 60", "enter 0 60"]);
        // Restarting puts it at its starting position, wherever it was.
        game.restart();
        assert_eq!(game.printed(), start);
    }

    /// A valid view whose loops have these numbers of 1 × 1 cels.
    fn loops_view(loops: &[u8]) -> Vec<u8> {
        let mut data = vec![1, 1, u8::try_from(loops.len()).unwrap(), 0, 0];
        let mut at = data.len() + 2 * loops.len();
        for &cels in loops {
            data.extend(u16::try_from(at).unwrap().to_le_bytes());
            at += 1 + 7 * usize::from(cels);
        }
        for &cels in loops {
            data.push(cels);
            for cel in 0..u16::from(cels) {
                data.extend((1 + 2 * u16::from(cels) + 5 * cel).to_le_bytes());
            }
            data.extend([1, 1, 0, 0x41, 0].repeat(usize::from(cels)));
        }
        assert_eq!(view::validate(&data), Ok(()));
        data
    }

    /// AGI's directions.
    const UP: u8 = 1;
    const RIGHT: u8 = 3;
    const DOWN: u8 = 5;
    const LEFT: u8 = 7;

    /// Compiles `text`, whose view files are `views`, which must be all its
    /// views, in declaration order, and starts it.
    fn walking(text: &str, views: &[(&str, &[u8])]) -> super::super::sim::Machine {
        let files: Vec<_> = views
            .iter()
            .map(|&(name, loops)| (name, loops_view(loops)))
            .collect();
        let resources = compile(text, &files).unwrap();
        let loops: Vec<&[u8]> = views.iter().map(|&(_, loops)| loops).collect();
        let mut game = super::super::sim::Machine::with_items(resources.logics, &resources.items)
            .with_views(&loops)
            .with_words(&resources.words);
        game.settle();
        game
    }

    /// The loop and cel shown after each of `cycles` cycles walking `dir`.
    fn steps(game: &mut super::super::sim::Machine, dir: u8, cycles: usize) -> Vec<(u8, u8)> {
        (0..cycles)
            .map(|_| {
                game.vars[usize::from(EGO_DIR_VAR)] = dir;
                assert!(!game.cycle(), "changed rooms");
                (game.objects[0].lp, game.objects[0].cel)
            })
            .collect()
    }

    fn cels(game: &mut super::super::sim::Machine, dir: u8, cycles: usize) -> Vec<u8> {
        let steps = steps(game, dir, cycles);
        steps.into_iter().map(|(_, cel)| cel).collect()
    }

    fn walker(walk_from: &str) -> String {
        format!(
            "object ego {{ location = r; view = v; x = 80; y = 100; }} room r {{}}\n\
             view v {{ file = \"v.agv\"; {walk_from} }}"
        )
    }

    #[test]
    fn walks_without_the_standing_cel() {
        let from_1 = walker("walk_from = 1;");
        let mut game = walking(&from_1, &[("v.agv", &[9, 9, 9, 9])]);
        assert_eq!(cels(&mut game, 0, 3), [0, 0, 0]);
        // Several revolutions each way, starting at cel 1, and stopping.
        for (dir, lp) in [(RIGHT, 0), (LEFT, 1), (DOWN, 2), (UP, 3)] {
            let wanted: Vec<(u8, u8)> = (0..20).map(|i| (lp, 1 + i % 8)).collect();
            assert_eq!(steps(&mut game, dir, 20), wanted);
            assert_eq!(steps(&mut game, 0, 2), [(lp, 0); 2]);
        }
        // Turning between loops of one length goes on with the walk.
        assert_eq!(cels(&mut game, RIGHT, 7), [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(steps(&mut game, LEFT, 3), [(1, 8), (1, 1), (1, 2)]);
        // Walking into something stands, and walking on starts again.
        game.blocked = true;
        assert_eq!(cels(&mut game, LEFT, 4)[1..], [0, 0, 0]);
        game.blocked = false;
        assert_eq!(cels(&mut game, UP, 3), [1, 2, 3]);
        // A saved game goes on where it was.
        let saved = game.save();
        assert_eq!(cels(&mut game, UP, 9), [4, 5, 6, 7, 8, 1, 2, 3, 4]);
        game.restore(&saved);
        assert_eq!(cels(&mut game, UP, 6), [5, 6, 7, 8, 1, 2]);
        game.restart();
        assert_eq!(cels(&mut game, 0, 2), [0, 0]);
        assert_eq!(cels(&mut game, RIGHT, 9), [1, 2, 3, 4, 5, 6, 7, 8, 1]);

        // One walking cel, one cel, and a view that never turns.
        for (loops, wanted) in [
            (&[2, 2][..], [1, 1, 1, 1]),
            (&[1], [0, 0, 0, 0]),
            (&[3], [1, 2, 1, 2]),
        ] {
            let mut game = walking(&from_1, &[("v.agv", loops)]);
            assert_eq!(cels(&mut game, RIGHT, 4), wanted, "{loops:?}");
            assert_eq!(cels(&mut game, 0, 1), [0]);
        }

        // By default, every cel is part of the walk.
        for walk_from in ["", "walk_from = 0;"] {
            let mut game = walking(&walker(walk_from), &[("v.agv", &[4, 4])]);
            assert_eq!(cels(&mut game, RIGHT, 6), [1, 2, 3, 0, 1, 2]);
        }
    }

    #[test]
    fn turning_between_loops_of_different_lengths_never_shows_the_standing_cel() {
        let text = walker("walk_from = 1;");
        let loops = [9, 2, 4, 1];
        let directions = [(RIGHT, 0), (LEFT, 1), (DOWN, 2), (UP, 3)];
        for (first, _) in directions {
            for (second, lp) in directions.into_iter().filter(|&(dir, _)| dir != first) {
                for before in 1..=10 {
                    let mut game = walking(&text, &[("v.agv", &loops)]);
                    steps(&mut game, first, before);
                    let last = loops[usize::from(lp)] - 1;
                    let wanted: Vec<(u8, u8)> = (0..10)
                        .map(|i| (lp, if last == 0 { 0 } else { 1 + i % last }))
                        .collect();
                    assert_eq!(steps(&mut game, second, 10), wanted, "{first} {second}");
                }
            }
        }
    }

    /// Directions in an order that turns between each kind, with stops.
    const WANDER: [u8; 16] = [3, 7, 1, 5, 2, 0, 6, 4, 8, 0, 1, 3, 5, 7, 0, 5];

    /// Runs `test` on machines that turn views of five or more loops
    /// themselves, as 2.936 does, and that do not, as ScummVM does not.
    fn on_both(
        text: &str,
        views: &[(&str, &[u8])],
        test: impl Fn(&mut super::super::sim::Machine),
    ) {
        for turns_all in [false, true] {
            let mut game = walking(text, views);
            game.turns_all = turns_all;
            test(&mut game);
        }
    }

    #[test]
    fn views_of_five_or_more_loops_turn_like_views_of_four() {
        // The same loops and cels in every cycle, however many cels the
        // other loops have, as a view of the first four loops alone, which
        // the interpreter turns.
        for walk_from in ["", "walk_from = 1;"] {
            let text = walker(walk_from);
            for four in [[4, 4, 4, 4], [6, 3, 5, 4], [9, 2, 4, 1]] {
                for more in [&[1][..], &[4, 4], &[9, 1, 2, 7]] {
                    let loops = [&four[..], more].concat();
                    for cycles in 1..=7 {
                        let wander = |game: &mut super::super::sim::Machine| {
                            WANDER.map(|dir| steps(game, dir, cycles))
                        };
                        let wanted = wander(&mut walking(&text, &[("v.agv", &four)]));
                        on_both(&text, &[("v.agv", &loops)], |game| {
                            assert_eq!(wander(game), wanted, "{walk_from} {loops:?} {cycles}");
                        });
                    }
                }
            }
        }
    }

    #[test]
    fn ego_turns_at_once_when_given_a_view_of_five_or_more_loops() {
        // The view of one loop shows loop 0 whichever way `ego` walks.
        let text = "object ego { location = r; view = one; x = 80; y = 100; }\n\
             view one { file = \"one.agv\"; }\n\
             view five { file = \"five.agv\"; }\n\
             view six { file = \"six.agv\"; walk_from = 1; }\n\
             managed object hat { location = ego; name = \"hat\"; words = \"hat\";\n\
                 on drop { default(); ego.set_view(six); } }\n\
             room r { east = s; west = s; north = s; south = s;\n\
                 on key(F1) { ego.set_view(one); } on key(F2) { ego.set_view(five); }\n\
                 on key(F3) { ego.set_view(six); } }\n\
             room s { on draw { ego.set_view(six); } }";
        let views: [(&str, &[u8]); 3] = [
            ("one.agv", &[4]),
            ("five.agv", &[4, 4, 4, 4, 1]),
            ("six.agv", &[5, 3, 4, 2, 7, 1]),
        ];
        type Change = fn(&mut super::super::sim::Machine);
        let changes: [Change; 3] = [
            |game| assert!(!game.press(0, 0x3C)),
            |game| assert!(!game.press(0, 0x3D)),
            |game| assert!(!game.type_line("drop hat")),
        ];
        for (dir, lp) in [
            (1, 3),
            (2, 0),
            (3, 0),
            (4, 0),
            (5, 2),
            (6, 1),
            (7, 1),
            (8, 1),
        ] {
            for change in changes {
                on_both(text, &views, |game| {
                    assert_eq!(steps(game, dir, 3).last().unwrap().0, 0);
                    change(game);
                    assert_eq!(game.objects[0].lp, lp, "{dir}");
                    assert!(steps(game, dir, 9).iter().all(|&(shown, _)| shown == lp));
                });
                // Standing, it keeps the loop until it walks, even the way it
                // faced before.
                on_both(text, &views, |game| {
                    steps(game, dir, 3);
                    steps(game, 0, 1);
                    change(game);
                    assert_eq!(steps(game, 0, 3), [(0, 0); 3]);
                    assert_eq!(steps(game, dir, 1)[0].0, lp, "{dir}");
                });
            }
        }
        // Entering a room, walking on. The edges are 1 to 4 clockwise from
        // the top.
        for (edge, dir, lp) in [(1, 1, 3), (2, 3, 0), (3, 5, 2), (4, 7, 1)] {
            on_both(text, &views, |game| {
                steps(game, dir, 3);
                game.walk(edge);
                assert_eq!((game.room(), game.objects[0].lp), (2, lp));
                let steps = steps(game, dir, 9);
                assert!(steps.iter().all(|&(shown, cel)| shown == lp && cel != 0));
            });
        }
        // The view of one loop still never turns, after the others.
        on_both(text, &views, |game| {
            game.press(0, 0x3D);
            steps(game, LEFT, 3);
            game.press(0, 0x3B);
            assert!(steps(game, UP, 3).iter().all(|&(lp, _)| lp == 0));
        });
    }

    #[test]
    fn a_view_of_five_or_more_loops_turns_after_restoring_and_restarting() {
        on_both(&walker(""), &[("v.agv", &[4, 4, 4, 4, 2])], |game| {
            steps(game, LEFT, 3);
            let saved = game.save();
            let wanted = steps(game, LEFT, 6);
            steps(game, UP, 2);
            game.restore(&saved);
            // Restoring runs a cycle.
            assert_eq!(steps(game, LEFT, 5), wanted[1..]);
            game.restart();
            assert_eq!(steps(game, DOWN, 1)[0].0, 2);
        });
    }

    #[test]
    fn a_scripted_walk_keeps_the_loop_shown() {
        // With views of one to six loops, `ego` turns with the player, and
        // then backs away in each direction in the same loop, stepping
        // through its cels.
        let text = |walk_from: &str| {
            format!(
                "object ego {{ location = r; view = v; x = 80; y = 100; }}\n\
                 view v {{ file = \"v.agv\"; {walk_from} }}\n\
                 managed object hat {{ location = ego; name = \"hat\"; words = \"hat\";\n\
                     on drop {{ default(); ego.walk(north, 20, 2); }} }}\n\
                 room r {{ on key(F1) {{ ego.walk(east, 20, 2); }}\n\
                     on key(F2) {{ ego.walk(west, 20, 2); }}\n\
                     on key(F3) {{ ego.walk(south, 20, 2); }} }}"
            )
        };
        type Start = fn(&mut Machine) -> bool;
        let starts: [Start; 4] = [
            |game| game.press(0, 0x3B),
            |game| game.press(0, 0x3C),
            |game| game.press(0, 0x3D),
            |game| game.type_line("drop hat"),
        ];
        for loops in [
            &[4][..],
            &[4, 4],
            &[4, 4, 4],
            &[4, 4, 4, 4],
            &[5, 3, 4, 2],
            &[4, 4, 4, 4, 1],
            &[5, 3, 4, 2, 7, 1],
        ] {
            for first in [0, u8::from(true)] {
                let text = text(if first == 1 { "walk_from = 1;" } else { "" });
                for dir in [UP, RIGHT, DOWN, LEFT] {
                    for start in starts {
                        for standing in [true, false] {
                            on_both(&text, &[("v.agv", loops)], |game| {
                                let (lp, _) = steps(game, dir, 3)[2];
                                if standing {
                                    steps(game, 0, 2);
                                }
                                assert!(!start(game));
                                let last = loops[usize::from(lp)] - 1;
                                let mut cel = game.objects[0].cel;
                                for _ in 0..8 {
                                    let case = format!("{loops:?} {dir} {first} {standing}");
                                    assert_eq!(game.objects[0].lp, lp, "{case}");
                                    assert!(cel >= first.min(last), "{case}");
                                    game.cycle();
                                    let next = game.objects[0].cel;
                                    let wanted = if cel == last {
                                        first.min(last)
                                    } else {
                                        cel + 1
                                    };
                                    assert_eq!(next, wanted, "{case}");
                                    cel = next;
                                }
                                // It ends standing in that loop, and turns
                                // when the player walks it.
                                for _ in 0..5 {
                                    game.cycle();
                                }
                                assert_eq!((game.objects[0].lp, game.objects[0].cel), (lp, 0));
                                if loops.len() > 1 {
                                    assert_eq!(steps(game, LEFT, 1)[0].0, 1);
                                    assert_eq!(steps(game, RIGHT, 1)[0].0, 0);
                                }
                            });
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn ego_turns_again_after_a_room_change_cancels_a_walk() {
        let text = "object ego { location = r; view = v; x = 80; y = 100; }\n\
             view v { file = \"v.agv\"; walk_from = 1; }\n\
             room r { on key(F1) { ego.walk(west, 40, 2); } on key(F2) { ego.move_to(s); } }\n\
             room s {}";
        for loops in [&[4, 4, 4, 4][..], &[5, 3, 4, 2, 7, 1]] {
            on_both(text, &[("v.agv", loops)], |game| {
                steps(game, RIGHT, 2);
                game.press(0, 0x3B);
                game.cycle();
                assert_eq!(game.objects[0].lp, 0);
                assert!(game.objects[0].fixed);
                assert!(game.press(0, 0x3C));
                game.settle();
                assert!(!game.objects[0].fixed);
                for (dir, lp) in [(LEFT, 1), (UP, 3), (RIGHT, 0), (DOWN, 2)] {
                    let turned = steps(game, dir, 2);
                    assert_eq!(turned[1].0, lp, "{loops:?} {dir}");
                }
            });
        }
    }

    #[test]
    fn a_walk_goes_on_when_the_view_changes() {
        // Facing left, `ego` is given views with and without its loop.
        let text = "object ego { location = r; view = four; x = 80; y = 100; }\n\
             view four { file = \"four.agv\"; walk_from = 1; }\n\
             view six { file = \"six.agv\"; } view one { file = \"one.agv\"; walk_from = 1; }\n\
             room r { on key(F1) { ego.walk(east, 20, 2); } on key(F2) { ego.set_view(six); }\n\
                 on key(F3) { ego.set_view(one); } on walk_end(ego) { print(\"end\"); } }";
        let views: [(&str, &[u8]); 3] = [
            ("four.agv", &[4, 4, 4, 4]),
            ("six.agv", &[4, 4, 4, 4, 2, 2]),
            ("one.agv", &[3]),
        ];
        for (scan, lp) in [(0x3C, 1), (0x3D, 0)] {
            on_both(text, &views, |game| {
                steps(game, LEFT, 2);
                game.press(0, 0x3B);
                game.cycle();
                game.press(0, scan);
                assert!(!game.control);
                while game.printed().is_empty() {
                    assert_eq!(game.objects[0].lp, lp);
                    game.cycle();
                }
                assert_eq!(game.objects[0].x, 98);
                assert!(game.control);
            });
        }
    }

    #[test]
    fn only_games_with_a_view_of_five_or_more_loops_choose_the_loop() {
        let main = |text: &str, views: &[(&str, &[u8])]| {
            let files: Vec<_> = views.iter().map(|&(n, l)| (n, loops_view(l))).collect();
            decode(&compile(text, &files).unwrap().logics[0]).0
        };
        let chosen = [Instr::CurrentLoop(EGO, LAST_X_VAR)];
        let counted = [Instr::NumberOfLoops(EGO, LAST_X_VAR)];
        for loops in [&[2][..], &[2, 2], &[2, 2, 2], &[2, 2, 2, 2]] {
            let main = main(&walker(""), &[("v.agv", loops)]);
            assert!(!contains(&main, &chosen) && !contains(&main, &counted));
        }
        let five: &[u8] = &[2; 5];
        let alone = main(&walker(""), &[("v.agv", five)]);
        assert!(contains(&alone, &chosen) && !contains(&alone, &counted));
        // With another kind of view, it tests which kind `ego` has.
        let text = "object ego { location = r; view = v; x = 80; y = 100; }\n\
             view v { file = \"v.agv\"; } view w { file = \"w.agv\"; }\n\
             room r { on key(F1) { ego.set_view(w); } }";
        let mixed = main(text, &[("v.agv", five), ("w.agv", &[2])]);
        assert!(contains(&mixed, &chosen) && contains(&mixed, &counted));
        let both = main(text, &[("v.agv", five), ("w.agv", five)]);
        assert!(contains(&both, &chosen) && !contains(&both, &counted));
        // A view of five loops only an unmanaged object has does not count.
        let text = "object ego { location = r; view = v; x = 80; y = 100; }\n\
             view v { file = \"v.agv\"; } view w { file = \"w.agv\"; }\n\
             unmanaged object box { view = w; }\n\
             room r { on enter { box.show(9, 100); } }";
        assert!(!contains(
            &main(text, &[("v.agv", &[2]), ("w.agv", five)]),
            &chosen
        ));
    }

    #[test]
    fn views_given_while_walking_keep_their_own_cycles() {
        // `long`, `short` and `uneven` walk from cel 1; `whole` walks with
        // every cel, and `dot` has one.
        let text = |event: &str| {
            format!(
                "object ego {{ location = r; view = long; x = 80; y = 100; }}\n\
                 view long {{ file = \"long.agv\"; walk_from = 1; }}\n\
                 view short {{ file = \"short.agv\"; walk_from = 1; }}\n\
                 view uneven {{ file = \"uneven.agv\"; walk_from = 1; }}\n\
                 view whole {{ file = \"whole.agv\"; }}\n\
                 view dot {{ file = \"dot.agv\"; walk_from = 1; }}\n{event}"
            )
        };
        let views: [(&str, &[u8]); 5] = [
            ("long.agv", &[9, 9, 9, 9]),
            ("short.agv", &[3, 3]),
            ("uneven.agv", &[6, 3, 5, 4]),
            ("whole.agv", &[4, 4]),
            ("dot.agv", &[1]),
        ];
        let keys = "room r { on key(F1) { ego.set_view(long); } on key(F2) { ego.set_view(short); }\n\
                    on key(F3) { ego.set_view(uneven); } on key(F4) { ego.set_view(whole); }\n\
                    on key(F6) { ego.set_view(dot); } }";
        let scans = [0x3B, 0x3C, 0x3D, 0x3E, 0x40];
        let mut game = walking(&text(keys), &views);
        for dir in [RIGHT, LEFT, UP, DOWN] {
            for from in 0..scans.len() {
                for to in 0..scans.len() {
                    for before in 0..10 {
                        (game.objects[0].x, game.objects[0].y) = (80, 100);
                        steps(&mut game, 0, 1);
                        game.press(0, scans[from]);
                        steps(&mut game, dir, before + 1);
                        game.press(0, scans[to]);
                        let mut shown = vec![(game.objects[0].lp, game.objects[0].cel)];
                        shown.extend(steps(&mut game, dir, 12));
                        let case = format!("{dir} {from} {to} {before}: {shown:?}");
                        for pair in shown.windows(2) {
                            let ((lp, cel), (next_lp, next)) = (pair[0], pair[1]);
                            assert_eq!(lp, next_lp, "{case}");
                            let last = views[to].1[usize::from(lp)] - 1;
                            let first = u8::from(views[to].0 != "whole.agv").min(last);
                            assert!((first..=last).contains(&cel), "{case}");
                            assert_eq!(next, if cel == last { first } else { cel + 1 }, "{case}");
                        }
                        // Given the view standing, it stands.
                        steps(&mut game, 0, 1);
                        game.press(0, scans[from]);
                        assert_eq!(game.objects[0].cel, 0);
                    }
                }
            }
        }

        // A command's handler gives a view after the room's logic has run,
        // and `on draw` as `ego` arrives, still walking.
        let world = "managed object hat { location = ego; name = \"hat\"; words = \"hat\";\n\
                         on drop { default(); ego.set_view(uneven); } }\n\
                     room r { east = s; }\n\
                     room s { west = r; on draw { ego.set_view(uneven); } }";
        for before in 1..=9 {
            let mut game = walking(&text(world), &views);
            steps(&mut game, LEFT, before);
            game.type_line("drop hat");
            assert_eq!((game.objects[0].lp, game.objects[0].cel), (1, 1));
            assert_eq!(cels(&mut game, LEFT, 4), [2, 1, 2, 1]);

            let mut game = walking(&text(world), &views);
            steps(&mut game, DOWN, before);
            game.walk(2);
            assert_eq!(game.room(), 2);
            let first = game.objects[0].cel;
            assert_ne!(first, 0);
            assert!(!cels(&mut game, DOWN, 10).contains(&0));
        }
    }

    #[test]
    fn redraws_after_a_view_change_never_show_the_standing_cel() {
        // Handlers that give `ego` a view and then draw an object, which
        // redraws `ego`, before a message leaves it on the screen.
        let text = "object ego { location = r; view = long; x = 80; y = 100; }\n\
             view long { file = \"long.agv\"; walk_from = 1; }\n\
             view short { file = \"short.agv\"; walk_from = 1; }\n\
             view uneven { file = \"uneven.agv\"; walk_from = 1; }\n\
             view two { file = \"two.agv\"; walk_from = 1; }\n\
             unmanaged object box { view = long; }\n\
             managed object hat { location = ego; name = \"hat\"; words = \"hat\";\n\
                 on drop { ego.set_view(uneven); box.show(80, 100); print(\"hat\"); } }\n\
             managed object cap { location = ego; name = \"cap\"; words = \"cap\";\n\
                 on drop { ego.set_view(short); box.show(80, 100); print(\"cap\"); } }\n\
             area a {\n\
                 on key(F1) { ego.set_view(short); box.show(80, 100); print(\"short\"); }\n\
                 on key(F2) { ego.set_view(uneven); box.show(80, 100); print(\"uneven\"); }\n\
                 on key(F3) { ego.set_view(two); box.show(80, 100); print(\"two\"); }\n\
                 room r { east = s; north = t; }\n\
                 room s { west = r; on draw { ego.set_view(short); } }\n\
                 room t { on draw { ego.set_view(uneven); } }\n\
             }";
        let views: [(&str, &[u8]); 4] = [
            ("long.agv", &[9, 9, 9, 9]),
            ("short.agv", &[3, 3, 3, 3]),
            ("uneven.agv", &[6, 3, 5, 4]),
            ("two.agv", &[2, 2, 2, 2]),
        ];
        type Change = fn(&mut super::super::sim::Machine);
        // Each change, and the number of cels of loop 1 in the view given.
        let changes: [(Change, u8); 7] = [
            (|game| assert!(!game.press(0, 0x3B)), 3),
            (|game| assert!(!game.press(0, 0x3C)), 3),
            (|game| assert!(!game.press(0, 0x3D)), 2),
            (|game| assert!(!game.type_line("drop hat")), 3),
            (|game| assert!(!game.type_line("drop cap")), 3),
            (|game| game.walk(2), 3),
            (|game| game.walk(1), 3),
        ];
        for (i, (change, count)) in changes.into_iter().enumerate() {
            for before in 1..=9 {
                let mut game = walking(text, &views);
                steps(&mut game, LEFT, before);
                game.redrawn.clear();
                change(&mut game);
                // Away from the edge it may have come in at.
                game.objects[0].x = 80;
                game.vars[usize::from(code::EGO_EDGE_VAR)] = 0;
                assert!(!game.redrawn.is_empty(), "{i}");
                assert!(
                    !game.redrawn.contains(&0),
                    "{i} {before}: {:?}",
                    game.redrawn
                );
                // The walk goes on without a gap.
                let cel = game.objects[0].cel;
                assert_ne!(cel, 0, "{i} {before}");
                let wanted: Vec<u8> = (0..4).map(|n| 1 + (cel + n) % (count - 1)).collect();
                assert_eq!(cels(&mut game, LEFT, 4), wanted, "{i} {before}");
            }
            // Standing, or walking into something, `ego` keeps standing.
            for dir in [0, LEFT] {
                let mut game = walking(text, &views);
                steps(&mut game, LEFT, 4);
                game.blocked = true;
                steps(&mut game, dir, 3);
                game.redrawn.clear();
                change(&mut game);
                assert!(game.redrawn.iter().all(|&cel| cel == 0), "{i} {dir}");
            }
        }
        // At the start, it stands.
        let game = walking(text, &views);
        assert!(game.redrawn.iter().all(|&cel| cel == 0));
    }

    #[test]
    fn a_pending_restart_belongs_to_the_last_view_given() {
        // `whole` walks with every cel. Each change gives it after a view
        // that asks for the walk to start again, `uneven` always and `short`
        // when it lacks `ego`'s cel, before the cycle ends. The box is drawn
        // last, which records the cel the interpreter then advances.
        let text = "object ego { location = r; view = long; x = 80; y = 100; }\n\
             view long { file = \"long.agv\"; walk_from = 1; }\n\
             view short { file = \"short.agv\"; walk_from = 1; }\n\
             view uneven { file = \"uneven.agv\"; walk_from = 1; }\n\
             view whole { file = \"whole.agv\"; }\n\
             unmanaged object box { view = whole; }\n\
             managed object hat { location = ego; name = \"hat\"; words = \"hat\";\n\
                 on drop { ego.set_view(uneven); ego.set_view(whole); box.show(9, 100); } }\n\
             area a {\n\
                 on key(F1) { ego.set_view(uneven); ego.set_view(whole); box.show(9, 100); }\n\
                 on key(F2) { ego.set_view(short); ego.set_view(whole); box.show(9, 100); }\n\
                 on key(F3) { ego.set_view(uneven); ego.move_to(s); }\n\
                 on key(F4) { ego.set_view(short); ego.move_to(s); }\n\
                 on key(F6) { ego.set_view(whole); ego.set_view(uneven); box.show(9, 100); }\n\
                 room r { }\n\
                 room s { on draw { ego.set_view(uneven); ego.set_view(whole); }\n\
                     on enter { box.show(9, 100); } }\n\
             }";
        let views: [(&str, &[u8]); 4] = [
            ("long.agv", &[9, 9, 9, 9]),
            ("short.agv", &[3, 3, 3, 3]),
            ("uneven.agv", &[6, 3, 5, 4]),
            ("whole.agv", &[8, 8, 8, 8]),
        ];
        type Change = fn(&mut super::super::sim::Machine);
        let changes: [Change; 5] = [
            |game| assert!(!game.press(0, 0x3B)),
            |game| assert!(!game.press(0, 0x3C)),
            |game| assert!(!game.type_line("drop hat")),
            |game| {
                assert!(game.press(0, 0x3D));
                game.settle();
            },
            |game| {
                assert!(game.press(0, 0x3E));
                game.settle();
            },
        ];
        for (i, change) in changes.into_iter().enumerate() {
            for before in 1..=9 {
                let mut game = walking(text, &views);
                steps(&mut game, LEFT, before);
                change(&mut game);
                assert_eq!(game.objects[0].view, Some(3));
                let cel = *game.redrawn.last().unwrap();
                assert_eq!(game.objects[0].cel, (cel + 1) % 8, "{i} {before}");
                let wanted: Vec<u8> = (2..12).map(|n| (cel + n) % 8).collect();
                assert_eq!(cels(&mut game, LEFT, 10), wanted, "{i} {before}");
            }
        }
        // The other way round, the last view starts its walk again.
        for before in 1..=9 {
            let mut game = walking(text, &views);
            steps(&mut game, LEFT, before);
            game.press(0, 0x40);
            assert_eq!(game.objects[0].cel, 1);
            assert_eq!(cels(&mut game, LEFT, 3), [2, 1, 2]);
        }
    }

    #[test]
    fn only_games_given_a_view_that_walks_from_1_use_the_restart_flag() {
        // `ego`'s own view walks from cel 1, but the one it is given does
        // not, so the flag may hold a binding, and is never touched.
        let game = |walk_from: &str| {
            let text = format!(
                "object ego {{ location = r; view = v; x = 80; y = 100; }}\n\
                 view v {{ file = \"v.agv\"; walk_from = 1; }}\n\
                 view w {{ file = \"v.agv\"; {walk_from} }}\n\
                 room r {{ on key(F1) {{ ego.set_view(w); }} }}"
            );
            let resources = compile(&text, &[("v.agv", loops_view(&[3, 3]))]).unwrap();
            resources
                .logics
                .iter()
                .any(|logic| contains(&decode(logic).0, &[Instr::Reset(code::RESTART_WALK_FLAG)]))
        };
        assert!(!game(""));
        assert!(game("walk_from = 1;"));
    }

    #[test]
    fn only_games_that_need_it_test_the_cel() {
        let main = |text: &str, loops: &[u8]| {
            let resources = compile(text, &[("v.agv", loops_view(loops))]).unwrap();
            decode(&resources.logics[0]).0
        };
        let current = [Instr::CurrentCel(EGO, LAST_X_VAR)];
        let default = main(&walker(""), &[3, 3]);
        assert!(!contains(&default, &current));
        // It is the last thing logic 0 does before remembering `ego`'s
        // position.
        let wrap = |more: Vec<Instr>| {
            let mut body = vec![
                Instr::CurrentCel(EGO, LAST_X_VAR),
                Instr::LastCel(EGO, LAST_Y_VAR),
                Instr::If(
                    Cond::EqualV(LAST_X_VAR, LAST_Y_VAR),
                    vec![Instr::SetCel(EGO, 0)],
                ),
            ];
            body.extend(more);
            let mut end = vec![Instr::If(
                Cond::Not(Box::new(Cond::IsSet(STILL_FLAG))),
                body,
            )];
            end.extend(remember());
            end.push(Instr::Return);
            logic::encode(&end).unwrap()
        };
        let text = walker("walk_from = 1;");
        assert!(main(&text, &[3, 3]).ends_with(&wrap(vec![])));
        // Only loops of different lengths start again on turning.
        assert!(main(&text, &[3, 4]).ends_with(&wrap(vec![
            Instr::If(
                Cond::Not(Box::new(Cond::EqualV(EGO_DIR_VAR, LAST_DIR_VAR))),
                vec![Instr::SetCel(EGO, 0)]
            ),
            Instr::If(Cond::IsSet(NEW_ROOM_FLAG), vec![Instr::SetCel(EGO, 0)]),
        ])));
        // A view `ego` never has does not matter.
        let other = "object ego { location = r; view = v; x = 80; y = 100; }\n\
                     view v { file = \"v.agv\"; } view w { file = \"v.agv\"; walk_from = 1; }\n\
                     unmanaged object o { view = w; }\n\
                     room r { on enter { o.show(10, 100); } }";
        assert!(!contains(&main(other, &[3, 3]), &current));
    }

    #[test]
    fn views_ego_is_given_fill_the_script_buffer() {
        // A room with no picture records its logic and the black picture,
        // 4 entries. Giving `ego` 46 views, its own among them, fills the
        // other 46 of the script buffer's 50: `ego` enters with one of
        // them, so it adds nothing. One more view `ego` can have, given
        // anywhere else, could be the one it enters with: 51.
        let calls: String = (0..46).map(|n| format!("ego.set_view(v{n}); ")).collect();
        let game = |elsewhere: &str| {
            let mut text =
                String::from("object ego { location = r; view = v0; x = 80; y = 140; }\n");
            for n in 0..47 {
                text += &format!("view v{n} {{ file = \"v.agv\"; }}\n");
            }
            text + &format!("room r {{ east = s; on enter {{ {calls} }} }}\n{elsewhere}")
        };
        let files = [("v.agv", DOT.to_vec())];
        let resources = compile(&game("room s { west = r; }"), &files).unwrap();
        let mut machine = super::super::sim::Machine::new(resources.logics);
        machine.settle();
        assert_eq!(machine.most_script, SCRIPT_SIZE);
        // Given in another room, or by an object's handler, which counts in
        // every room.
        for elsewhere in [
            "room s { west = r; on enter { ego.set_view(v46); } }",
            "room s { west = r; }\n\
             object shell { name = \"a shell\"; words = \"shell\"; location = s;\n\
                 on take { ego.set_view(v46); } }",
        ] {
            let errors = compile(&game(elsewhere), &files).unwrap_err();
            let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
            assert_eq!(
                messages,
                ["room `r` may load too many views for AGI"],
                "{elsewhere}"
            );
            assert_eq!(
                errors[0].notes[1].message,
                "a visit to this room may record 51: 3 for each of the 0 picture changes its \
                 handlers and its areas' handlers can make, and the rest for its logic, its \
                 first picture and its views: 47 for the views it may load, including those \
                 `ego` may be given"
            );
        }
    }

    #[test]
    fn only_games_that_change_ego_view_reserve_a_variable() {
        // 218 integer bindings fit in a game that never changes `ego`'s
        // view, and 217 in one that does, which keeps it in `v206`.
        let game = |count: usize, set_view: &str| {
            let vars: String = (0..count).map(|i| format!("var $v{i} = 1;")).collect();
            format!(
                "object ego {{ location = r; view = v; x = 80; y = 140; }}\n\
                 view v {{ file = \"v.agv\"; }}\n{vars}\n\
                 room r {{ on enter {{ {set_view} }} }}"
            )
        };
        let files = [("v.agv", DOT.to_vec())];
        let fits = |count, set_view| compile(&game(count, set_view), &files).is_ok();
        assert!(fits(218, ""));
        assert!(!fits(219, ""));
        assert!(fits(217, "ego.set_view(v);"));
        let errors = compile(&game(218, "ego.set_view(v);"), &files).unwrap_err();
        assert_eq!(
            errors[0].message,
            "not enough AGI variables for this integer"
        );
        assert!(
            errors[0].notes[0]
                .message
                .starts_with("Questive can use 217 of")
        );
        // Without `set_view`, `v206` holds a binding; with it, none does.
        let uses_v206 = |set_view: &str| {
            let resources =
                compile(&game(218, set_view).replace("var $v217 = 1;", ""), &files).unwrap();
            let (main, _) = decode(&resources.logics[0]);
            contains(&main, &[Instr::AssignN(EGO_VIEW_VAR, 1)])
        };
        assert!(uses_v206(""));
        assert!(!uses_v206("ego.set_view(v);"));
    }

    #[test]
    fn starting_positions_suit_the_views_on_draw_gives_ego() {
        // `ego`'s own view is one pixel, `wide` is 10 pixels wide, and
        // `tall` 60 pixels high. `ego` starts at column 155, row 50.
        let game = |start: &str, other: &str| {
            format!(
                "object ego {{ location = r; view = dot; x = 155; y = 50; }}\n\
                 view dot {{ file = \"dot.agv\"; }} view wide {{ file = \"wide.agv\"; }}\n\
                 view tall {{ file = \"tall.agv\"; }}\n\
                 room r {{ east = s; {start} }}\nroom s {{ west = r; {other} }}"
            )
        };
        let files = [
            ("dot.agv", DOT.to_vec()),
            ("wide.agv", cel_view(10, 4)),
            ("tall.agv", cel_view(2, 60)),
        ];
        let errors = |text: &str| -> Vec<(String, Option<String>, Vec<String>)> {
            match compile(text, &files) {
                Ok(_) => Vec::new(),
                Err(errors) => errors
                    .into_iter()
                    .map(|e| {
                        let notes = e
                            .notes
                            .iter()
                            .map(|n| match n.span {
                                Some(span) => {
                                    format!("{} at {}", n.message, &text[span.start..span.end])
                                }
                                None => n.message.clone(),
                            })
                            .collect();
                        (e.message, e.label, notes)
                    })
                    .collect(),
            }
        };
        // Views given anywhere but the starting room's `on draw` are not
        // checked against the starting position.
        let fine = "on enter { ego.set_view(wide); ego.set_view(tall); }";
        assert!(errors(&game(fine, "")).is_empty());
        assert!(
            errors(&game(
                "",
                &format!("on draw {{ ego.set_view(wide); }} {fine}")
            ))
            .is_empty()
        );
        // In the starting room's `on draw`, even where it can never run,
        // `wide` does not fit at column 155, and `tall` not at row 50.
        let text = game(
            "on draw { if false { ego.set_view(wide); } else { ego.set_view(tall); } }",
            "",
        );
        assert_eq!(
            errors(&text),
            [
                (
                    "`x` is out of range for AGI".to_string(),
                    Some("must be from 0 to 150".to_string()),
                    vec![
                        "on AGI, `x` is the column of `ego`'s left edge, and the screen is 160 \
                         pixels wide"
                            .to_string(),
                        "`ego` is first drawn with cel 0 of loop 0 of view `wide`, which is 10 \
                         by 4 pixels"
                            .to_string(),
                        "the starting room's `on draw` can give `ego` view `wide` here at \
                         ego.set_view(wide)"
                            .to_string(),
                    ]
                ),
                (
                    "`y` is out of range for AGI".to_string(),
                    Some("must be from 59 to 167".to_string()),
                    vec![
                        "on AGI, `y` is the row of `ego`'s bottom edge, and the screen is 168 \
                         pixels high"
                            .to_string(),
                        "`ego` is first drawn with cel 0 of loop 0 of view `tall`, which is 2 \
                         by 60 pixels"
                            .to_string(),
                        "the starting room's `on draw` can give `ego` view `tall` here at \
                         ego.set_view(tall)"
                            .to_string(),
                    ]
                ),
            ]
        );
        // A coordinate that does not suit `ego`'s own view either is
        // reported once, for its own view.
        let text = game("on draw { ego.set_view(wide); }", "").replace("x = 155", "x = 160");
        let found = errors(&text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.as_deref(), Some("must be from 0 to 159"));
        assert_eq!(found[0].2.len(), 2);
    }

    #[test]
    fn ego_and_objects_share_view_numbering() {
        // The crab's view is declared before `ego`'s, so it is view 0 and
        // `ego`'s is view 1.
        let text = "view crab_view { file = \"c.agv\"; }\n\
                    view ego_view { file = \"e.agv\"; }\n\
                    object ego { location = r; view = ego_view; x = 80; y = 140; }\n\
                    unmanaged object crab { view = crab_view; }\n\
                    room r { on enter { crab.show(10, 20); } }";
        let crab = cels_view(&[(2, 2), (3, 3)]);
        let resources = compile(text, &[("c.agv", crab.clone()), ("e.agv", DOT.to_vec())]).unwrap();
        assert_eq!(resources.views, [crab, DOT.to_vec()]);
        let (code, _) = decode(&resources.logics[1]);
        assert!(contains(
            &code,
            &[
                Instr::AnimateObj(0),
                Instr::LoadView(1),
                Instr::SetView(0, 1)
            ]
        ));
        assert!(contains(
            &code,
            &[
                Instr::AnimateObj(1),
                Instr::LoadView(0),
                Instr::SetView(1, 0),
                Instr::SetCel(1, 1),
            ]
        ));
    }

    #[test]
    fn show_positions_are_checked_against_every_cel() {
        // Loop 0's widest cel is 5 pixels wide and its tallest 4 pixels
        // high, in different cels.
        let data = cels_view(&[(5, 2), (1, 4)]);
        let errors = |shows: &str| -> Vec<(String, Option<String>)> {
            let text = format!(
                "object ego {{ location = r; }}\nview v {{ file = \"v.agv\"; }}\n\
                 unmanaged object o {{ view = v; }}\nroom r {{ on enter {{ {shows} }} }}"
            );
            match compile(&text, &[("v.agv", data.clone())]) {
                Ok(_) => Vec::new(),
                Err(errors) => errors.into_iter().map(|e| (e.message, e.label)).collect(),
            }
        };
        assert!(errors("o.show(155, 3); o.show(0, 167); o.show(10, 20);").is_empty());
        let column = |label: &str| {
            (
                "the column given to `show` is out of range for AGI".to_string(),
                Some(label.to_string()),
            )
        };
        let row = |label: &str| {
            (
                "the row given to `show` is out of range for AGI".to_string(),
                Some(label.to_string()),
            )
        };
        assert_eq!(errors("o.show(156, 3);"), [column("must be from 0 to 155")]);
        assert_eq!(errors("o.show(0, 2);"), [row("must be from 3 to 167")]);
        // Above the horizon is fine, but not off the bottom of the screen,
        // and positions are checked even where they can never be used.
        assert_eq!(
            errors("if false { o.show(200, 168); }"),
            [
                column("must be from 0 to 155"),
                row("must be from 3 to 167")
            ]
        );
    }

    #[test]
    fn placed_positions_are_checked_against_every_cel() {
        let data = cels_view(&[(5, 2), (1, 4)]);
        let errors = |declared: &str, moves: &str| -> Vec<(String, Option<String>)> {
            let text = format!(
                "object ego {{ location = r; }}\nview v {{ file = \"v.agv\"; }}\n\
                 object o {{ view = v; {declared} }}\nroom r {{ on enter {{ {moves} }} }}"
            );
            match compile(&text, &[("v.agv", data.clone())]) {
                Ok(_) => Vec::new(),
                Err(errors) => errors.into_iter().map(|e| (e.message, e.label)).collect(),
            }
        };
        let error = |message: &str, label: &str| (message.to_string(), Some(label.to_string()));
        assert!(errors("x = 155; y = 3;", "o.move_to(r, 0, 167);").is_empty());
        assert_eq!(
            errors("x = 156; y = 2;", ""),
            [
                error("`x` is out of range for AGI", "must be from 0 to 155"),
                error("`y` is out of range for AGI", "must be from 3 to 167"),
            ]
        );
        assert_eq!(
            errors("", "if false { o.move_to(r, 10, 168); }"),
            [error(
                "the row given to `move_to` is out of range for AGI",
                "must be from 3 to 167"
            )]
        );
        let unknown = errors("", "var $x = 1; o.move_to(r, $x, 10);");
        assert_eq!(
            unknown[0].0,
            "the position given to `move_to` must be known when the game is compiled"
        );
    }

    /// A game whose lamp and boat are drawn where they are: the gull is
    /// animated object 1, the lamp 2 and the boat 3.
    const PLACEMENT: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        unmanaged object gull { view = v; }\n\
        object lamp { name = \"a lamp\"; view = v; location = beach; x = 10; y = 50; }\n\
        object boat { view = v; x = 30; y = 60; }\n\
        object rock { location = cove; }\n\
        var $visits = 0;\n\
        room beach {\n\
            east = cove;\n\
            on enter {\n\
                $visits += 1;\n\
                gull.show(5, 20);\n\
                if $visits == 2 { boat.move_to(beach, 40, 70); lamp.move_to(ego); }\n\
            }\n\
        }\n\
        room cove {\n\
            west = beach;\n\
            on draw { if $visits == 2 { lamp.move_to(cove, 20, 80); } }\n\
            on enter { if $visits == 1 { lamp.move_to(beach, 11, 51); boat.move_to(cove); } }\n\
        }";

    #[test]
    fn a_placed_object_alone_gets_the_black_picture() {
        use super::super::sim::{Event, Machine};
        // No imported picture, no view for `ego` and no unmanaged object:
        // only the lamp needs the black picture, shown after it is drawn,
        // for it to be seen.
        let text = "object ego { location = r; }\nview v { file = \"v.agv\"; }\n\
                    object lamp { view = v; location = r; x = 10; y = 50; }\nroom r {}";
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        assert_eq!(resources.pictures, [BLACK_PICTURE.to_vec()]);
        let mut game = Machine::with_items(resources.logics, &resources.items);
        game.settle();
        assert_eq!(
            game.take(),
            [Event::Picture(0), Event::Draw(1), Event::ShowPic]
        );
        assert!(game.objects[1].drawn);
        // A managed object with a view that is never in a room needs none.
        let text = text.replace("view = v; location = r; ", "view = v; ");
        let resources = compile(&text, &[("v.agv", DOT.to_vec())]).unwrap();
        assert!(resources.pictures.is_empty());
    }

    #[test]
    fn placed_objects_are_drawn_where_they_are() {
        use super::super::sim::Machine;
        let (east, west) = (2, 4);
        let resources = compile(PLACEMENT, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = Machine::with_items(resources.logics, &resources.items);
        // Where the gull, lamp and boat are drawn, if they are.
        let drawn = |game: &Machine| {
            game.objects[1..4]
                .iter()
                .map(|object| object.drawn.then_some((object.x, object.y)))
                .collect::<Vec<_>>()
        };
        game.settle();
        assert_eq!(drawn(&game), [Some((5, 20)), Some((10, 50)), None]);
        // In the cove, the lamp moves within the beach, unseen, and the
        // boat appears where it was declared.
        game.walk(east);
        assert_eq!(drawn(&game), [None, None, Some((30, 60))]);
        // Back on the beach, the lamp is drawn where it was moved, and then
        // the boat arrives and the lamp is taken.
        game.walk(west);
        assert_eq!(game.items[1..3], [255, 1]);
        assert_eq!(drawn(&game), [Some((5, 20)), None, Some((40, 70))]);
        let saved = game.save();
        // `on draw` moves the lamp to the cove before it is drawn there.
        game.walk(east);
        assert_eq!(drawn(&game), [None, Some((20, 80)), None]);
        // Restarting puts every object back, and restoring returns them.
        game.restart();
        assert_eq!(drawn(&game), [Some((5, 20)), Some((10, 50)), None]);
        game.restore(&saved);
        assert_eq!(drawn(&game), [Some((5, 20)), None, Some((40, 70))]);
        game.walk(east);
        assert_eq!(drawn(&game), [None, Some((20, 80)), None]);
    }

    #[test]
    fn the_vocabulary_has_the_commands_and_the_objects_words() {
        let text = "object ego { location = r; }\nroom r {}\n\
                    object shell { words = \"Shell\", \"seashell\"; }\n\
                    object pebble {}\n\
                    object candle { name = \"a candle\"; words = \"candle\"; }";
        let resources = compile(text, &[]).unwrap();
        let words: Vec<(&str, u16)> = resources
            .words
            .iter()
            .map(|(word, group)| (word.as_str(), *group))
            .collect();
        assert_eq!(
            words,
            [
                ("a", 0),
                ("an", 0),
                ("candle", 6),
                ("drop", 3),
                ("get", 2),
                ("i", 4),
                ("inventory", 4),
                ("seashell", 5),
                ("shell", 5),
                ("take", 2),
                ("the", 0),
            ]
        );
        // A portable object is enough to have commands, but a game without
        // one or any words keeps the empty vocabulary.
        let portable = "object ego { location = r; }\nroom r {}\nobject o { name = \"o\"; }";
        assert_eq!(compile(portable, &[]).unwrap().words.len(), 8);
        let none = "object ego { location = r; }\nroom r {}\nobject o {}";
        assert!(compile(none, &[]).unwrap().words.is_empty());
    }

    /// A game whose one object has `words`, given as string literals.
    fn worded_game(words: &[String]) -> String {
        let list: Vec<String> = words.iter().map(|word| format!("\"{word}\"")).collect();
        format!(
            "object ego {{ location = r; }}\nroom r {{}}\nobject o {{ words = {}; }}",
            list.join(", ")
        )
    }

    /// The size of `WORDS.TOK` with the built-in words and `words`.
    fn vocabulary_size(words: &[String]) -> usize {
        let builtins = ["a", "an", "drop", "get", "i", "inventory", "take", "the"];
        let mut vocabulary: Vec<(String, u16)> = builtins
            .iter()
            .map(|word| word.to_string())
            .chain(words.iter().cloned())
            .map(|word| (word, 0))
            .collect();
        vocabulary.sort();
        v2::words_tok_size(&vocabulary)
    }

    /// Words of 30 letters, starting with `a` to `d`, that share at most
    /// their first two letters with the word before: 31 bytes each.
    fn filler(i: usize) -> String {
        let letter = |n: usize| char::from(b'a' + u8::try_from(n % 26).unwrap());
        format!(
            "{}{}{}{}",
            letter(i / 676),
            letter(i / 26),
            letter(i),
            "x".repeat(27)
        )
    }

    /// Words that, with the built-in words, make a `WORDS.TOK` of exactly
    /// `size` bytes: fillers, then one word starting with each of `tails`,
    /// the only words with those letters, whose lengths make up the rest.
    fn words_of_size(size: usize, tails: [char; 2]) -> Vec<String> {
        // A filler takes at most 33 bytes, so this many fit, and the rest
        // are added one at a time.
        let mut words: Vec<String> = (0..(size - 8 - vocabulary_size(&[])) / 33 - 1)
            .map(filler)
            .collect();
        while vocabulary_size(&words) + 33 <= size - 8 {
            words.push(filler(words.len()));
        }
        // Each tail is the first word of its letter, so its entry is its
        // length and 3 bytes.
        let rest = size - vocabulary_size(&words) - 6;
        let first = rest / 2;
        for (tail, length) in tails.into_iter().zip([first, rest - first]) {
            assert!((1..=33).contains(&length), "{length}");
            words.push(format!("{tail}{}", "q".repeat(length - 1)));
        }
        assert_eq!(vocabulary_size(&words), size);
        words
    }

    #[test]
    fn word_limits() {
        let one = |word: String| worded_game(&[word]);
        assert!(compile(&one("w".repeat(33)), &[]).is_ok());
        let long = "w".repeat(34);
        let text = one(long.clone());
        let errors = compile(&text, &[]).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            format!("word `{long}` is too long for AGI")
        );
        let span = errors[0].span.unwrap();
        assert_eq!(&text[span.start..span.end], format!("\"{long}\""));
        // Long words that share more than 255 letters are reported, and
        // left out of the vocabulary rather than encoded.
        let shared = "w".repeat(300);
        let text = worded_game(&[format!("{shared}a"), format!("{shared}b")]);
        let errors = compile(&text, &[]).unwrap_err();
        assert_eq!(errors.len(), 2);
        assert!(
            errors
                .iter()
                .all(|error| error.message.ends_with("is too long for AGI"))
        );
    }

    #[test]
    fn words_tok_size_limit() {
        // Up to 65,535 bytes fit, with the last letter's words at the end.
        for size in [0xFFFE, 0xFFFF] {
            let words = words_of_size(size, ['y', 'z']);
            let resources = compile(&worded_game(&words), &[]).unwrap();
            let file = v2::words_tok(&resources.words);
            assert_eq!(file.len(), size);
            // `z`'s offset points at its only word, which shares nothing
            // with the word before it.
            let offset = usize::from(u16::from_be_bytes([file[50], file[51]]));
            let z = words.last().unwrap();
            assert_eq!(offset, size - 1 - (z.len() + 3));
            assert_eq!(file[offset..offset + 2], [0, b'z' ^ 0x7F]);
        }
        // One more byte is the last word's error.
        let words = words_of_size(0x10000, ['y', 'z']);
        let text = worded_game(&words);
        let errors = compile(&text, &[]).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "too many words for AGI");
        let span = errors[0].span.unwrap();
        assert_eq!(&text[span.start + 1..span.end - 1], words.last().unwrap());
        assert_eq!(errors[0].notes[1].message, "this word does not fit");
    }

    #[test]
    fn words_tok_overflow_at_a_built_in_word() {
        // The object's words end with `r` and `s` words, so `take` and then
        // `the`, of 7 and 5 bytes, come last. At this size, the words up to
        // `take` fit, and `take` does not.
        let words = words_of_size(0xFFFF + 10, ['r', 's']);
        let text = worded_game(&words);
        let errors = compile(&text, &[]).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "too many words for AGI");
        let span = errors[0].span.unwrap();
        assert_eq!(&text[span.start + 1..span.end - 1], words.last().unwrap());
        assert_eq!(
            errors[0].notes[1].message,
            "the built-in word `take`, which comes after this word, does not fit"
        );
    }

    /// A game with every kind of object the built-in commands treat
    /// differently. Items: the shell 1, the lamp 2, the rock 3 and the
    /// candle 4. The beach is room 1 and the cove room 2. The lamp is
    /// animated object 1.
    const COMMANDS: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        object shell { name = \"a shell\"; words = \"shell\", \"seashell\"; location = beach; }\n\
        object lamp { name = \"a lamp\"; words = \"lamp\"; view = v; location = cove; x = 10; y = 50; }\n\
        object rock { words = \"rock\"; location = beach; }\n\
        object candle { name = \"a candle\"; location = ego; }\n\
        room beach { east = cove; }\n\
        room cove { west = beach; }";

    #[test]
    fn built_in_commands() {
        use super::super::sim::{Event, Machine};
        let (east, west) = (2, 4);
        let resources = compile(COMMANDS, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        game.settle();
        assert!(game.input);
        let mut says = |line: &str, expected: &[&str]| {
            assert!(!game.type_line(line), "{line}");
            assert_eq!(game.printed(), expected, "{line}");
        };
        says("take shell", &["Taken."]);
        says("take shell", &["You already have that."]);
        says("TAKE THE SeaShell!", &["You already have that."]);
        says("take rock", &["You can't take that."]);
        says("take lamp", &["You don't see that here."]);
        says("drop rock", &["You aren't carrying that."]);
        says("drop lamp", &["You aren't carrying that."]);
        says("drop the shell", &["Dropped."]);
        says("take xyzzy", &["I don't understand that word."]);
        says("take candle", &["I don't understand that word."]);
        says("rock", &["I don't understand."]);
        says("take", &["I don't understand."]);
        says("take shell rock", &["I don't understand."]);
        says("the", &[]);
        says("", &[]);
        assert_eq!(game.items[1..], [1, 2, 1, 255]);
        // The inventory, typed or with Tab, lists the items carried.
        for line in ["inventory", "i", "an i"] {
            assert!(!game.type_line(line));
            assert_eq!(game.take(), [Event::Inventory(vec![4])], "{line}");
        }
        assert!(!game.press(9, 0));
        assert_eq!(game.take(), [Event::Inventory(vec![4])]);

        // In the cove, the lamp is drawn; taking it erases it.
        game.walk(east);
        assert!(game.objects[1].drawn);
        assert!(!game.type_line("get lamp"));
        assert_eq!(game.printed(), ["Taken."]);
        assert!(!game.objects[1].drawn);
        // Dropped on the beach, it is drawn at `ego`'s feet, and drawn there
        // again when the player comes back.
        game.walk(west);
        assert!(!game.type_line("drop lamp"));
        assert_eq!(game.printed(), ["Dropped."]);
        assert_eq!(game.items[2], 1);
        let at_feet = |game: &Machine| {
            let (ego, lamp) = (game.objects[0], game.objects[1]);
            lamp.drawn && (lamp.x, lamp.y) == (ego.x, ego.y)
        };
        assert!(at_feet(&game));
        game.walk(east);
        assert!(!game.objects[1].drawn);
        game.walk(west);
        assert!(at_feet(&game));
        let saved = game.save();
        // Restarting puts everything back; restoring brings back the lamp
        // on the beach, and the input line.
        game.restart();
        assert_eq!(game.items[1..], [1, 2, 1, 255]);
        assert!(!game.objects[1].drawn);
        assert!(game.input);
        game.restore(&saved);
        assert!(at_feet(&game));
        assert!(!game.type_line("take lamp"));
        assert_eq!(game.printed(), ["Taken."]);
    }

    #[test]
    fn dropping_keeps_the_phase_and_loads_nothing() {
        use super::super::sim::Machine;
        let resources = compile(COMMANDS, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        game.settle();
        // The lamp starts in the cove, but every room sets it up on entry,
        // as it can be dropped there.
        game.walk(2);
        assert!(!game.type_line("take lamp"));
        assert_eq!(game.printed(), ["Taken."]);
        game.walk(4);
        let entered = game.most_script;
        // A cel the interpreter cycled to, which `set.cel` would reset.
        game.objects[1].cel = 3;
        for _ in 0..100 {
            assert!(!game.type_line("drop lamp"));
            assert!(!game.type_line("take lamp"));
            assert_eq!(game.printed(), ["Dropped.", "Taken."]);
        }
        assert!(!game.type_line("drop lamp"));
        assert_eq!(game.objects[1].cel, 3);
        assert_eq!(game.most_script, entered);
        let saved = game.save();
        game.restart();
        game.restore(&saved);
        assert!(game.objects[1].drawn);
        assert_eq!(game.most_script, entered);
    }

    /// A game that has settled, with its words.
    fn playing(text: &str) -> super::super::sim::Machine {
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = super::super::sim::Machine::with_items(resources.logics, &resources.items)
            .with_words(&resources.words);
        game.settle();
        game
    }

    /// Types each line, which does not change rooms, and checks what is
    /// printed.
    fn says(game: &mut super::super::sim::Machine, lines: &[(&str, &[&str])]) {
        for (line, expected) in lines {
            assert!(!game.type_line(line), "{line}");
            assert_eq!(game.printed(), *expected, "{line}");
        }
    }

    /// Two lamps and a crab with state of their own, and a gust of wind.
    const LAMPS: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        let $new = 3;\n\
        var $oil = 99;\n\
        verb light { grammar = \"light <object>\"; default { print(\"No.\"); } }\n\
        verb look { grammar = \"look\"; default {\n\
            let $lit = lantern.$lit; let $oil = lantern.$oil; let $left = torch.$oil;\n\
            print(\"$lit $oil $left ${start}\"); } }\n\
        verb gust { grammar = \"gust\"; default { lantern.$lit = false; crab.$scared += 1; } }\n\
        object lantern { words = \"lantern\"; location = ego; name = \"a lantern\";\n\
            var $lit = false; var $oil = $new;\n\
            on light { if $lit { print(\"Lit.\"); } else { $lit = true; $oil -= 1;\n\
                print(\"Oil $oil.\"); } } }\n\
        object torch { words = \"torch\"; location = cove; let $most = 9;\n\
            var $lit = true; var $oil = $most + 1; var $unused = 5;\n\
            on light { print(\"Burning: $lit.\"); } }\n\
        unmanaged object crab { view = v; var $scared = 0; }\n\
        room beach { east = cove; on enter { let $s = crab.$scared; print(\"Beach $s.\"); } }\n\
        room cove { west = beach; on enter { lantern.$oil += torch.$most; } }";

    #[test]
    fn objects_have_state_of_their_own() {
        const EAST: u8 = 2;
        const WEST: u8 = 4;
        // `$start` shows that a global initializer can use an object's.
        let text = LAMPS.replace("${start}", "$oil") + "\nvar $start = lantern.$oil;";
        let mut game = playing(&text);
        assert_eq!(game.printed(), ["Beach 0."]);
        says(
            &mut game,
            &[
                ("look", &["false 3 10 3"]),
                ("light lantern", &["Oil 2."]),
                ("light lantern", &["Lit."]),
                ("look", &["true 2 10 2"]),
                ("gust", &[]),
                ("light lantern", &["Oil 1."]),
            ],
        );
        // It outlasts the room.
        game.walk(EAST);
        says(
            &mut game,
            &[
                ("light torch", &["Burning: true."]),
                ("look", &["true 10 10 10"]),
            ],
        );
        let saved = game.save();
        game.walk(WEST);
        assert_eq!(game.printed(), ["Beach 1."]);
        game.restart();
        assert_eq!(game.printed(), ["Beach 0."]);
        says(&mut game, &[("look", &["false 3 10 3"])]);
        game.restore(&saved);
        game.take();
        says(&mut game, &[("look", &["true 10 10 10"])]);
    }

    /// Lamps made from traits, one of which has another, and the same game
    /// written out without them.
    const LAMP_TRAITS: [&str; 2] = [
        "trait Prop { location = ego; on look { print(\"Just a prop.\"); } }\n\
         trait Lamp : Prop { var $lit = false; var $oil = 2;\n\
             on light { if $lit { print(\"Lit.\"); } else { $lit = true; $oil -= 1;\n\
                 let $n = self.$oil; print(\"Oil $n.\"); } }\n\
             on use(self) { print(\"With itself.\"); }\n\
             on use(rock) { print(\"Sparks.\"); self.move_to(beach); } }\n\
         trait Bright : Lamp { $oil = 9; on look { print(\"Bright.\"); } }\n\
         object lantern : Lamp { words = \"lantern\"; name = \"a lantern\"; }\n\
         object torch : Lamp, Bright { words = \"torch\"; name = \"a torch\"; $lit = true;\n\
             on use { print(\"Not that.\"); } }\n\
         object candle : Lamp { words = \"candle\"; name = \"a candle\"; location = beach;\n\
             on light { default(); $lit = true; } }",
        "object lantern { var $lit = false; var $oil = 2;\n\
             words = \"lantern\"; name = \"a lantern\"; location = ego;\n\
             on light { if $lit { print(\"Lit.\"); } else { $lit = true; $oil -= 1;\n\
                 let $n = $oil; print(\"Oil $n.\"); } }\n\
             on use(lantern) { print(\"With itself.\"); }\n\
             on use(rock) { print(\"Sparks.\"); lantern.move_to(beach); }\n\
             on look { print(\"Just a prop.\"); } }\n\
         object torch { var $lit = true; var $oil = 9;\n\
             words = \"torch\"; name = \"a torch\"; location = ego;\n\
             on use { print(\"Not that.\"); }\n\
             on light { if $lit { print(\"Lit.\"); } else { $lit = true; $oil -= 1;\n\
                 let $n = $oil; print(\"Oil $n.\"); } }\n\
             on use(torch) { print(\"With itself.\"); }\n\
             on use(rock) { print(\"Sparks.\"); torch.move_to(beach); }\n\
             on look { print(\"Bright.\"); } }\n\
         object candle { var $lit = false;\n\
             words = \"candle\"; name = \"a candle\"; location = beach;\n\
             on light { default(); $lit = true; }\n\
             on use(candle) { print(\"With itself.\"); }\n\
             on use(rock) { print(\"Sparks.\"); candle.move_to(beach); }\n\
             on look { print(\"Just a prop.\"); } }",
    ];

    /// What the games made from `LAMP_TRAITS` have in common.
    const LAMP_WORLD: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        object rock { words = \"rock\"; location = beach; }\n\
        verb light { grammar = \"light <object>\"; default { print(\"No.\"); } }\n\
        verb look { grammar = \"look at <object>\"; default { print(\"Nothing.\"); } }\n\
        verb use { grammar = \"use <object> with <object>\"; default { print(\"No use.\"); } }\n\
        verb gust { grammar = \"gust\"; default { lantern.$lit = false; torch.$lit = false; } }\n\
        room beach {}\n";

    #[test]
    fn traits_give_each_object_its_own() {
        let mut game = playing(&format!("{LAMP_WORLD}{}", LAMP_TRAITS[0]));
        game.take();
        let first = [
            ("light lantern", &["Oil 1."][..]),
            ("light lantern", &["Lit."]),
            ("light torch", &["Lit."]),
            ("look at lantern", &["Just a prop."]),
            ("look at torch", &["Bright."]),
            ("light candle", &["No."]),
            ("use lantern with lantern", &["With itself."]),
            ("use torch with lantern", &["Not that."]),
            ("use lantern with torch", &["No use."]),
            ("gust", &[]),
            ("light torch", &["Oil 8."]),
        ];
        says(&mut game, &first);
        let saved = game.save();
        says(
            &mut game,
            &[
                ("gust", &[]),
                ("light torch", &["Oil 7."]),
                ("use torch with rock", &["Sparks."]),
                ("drop torch", NOT_CARRIED),
                ("drop lantern", &["Dropped."]),
            ],
        );
        game.restart();
        game.take();
        says(&mut game, &first);
        game.restore(&saved);
        game.take();
        says(
            &mut game,
            &[
                ("light torch", &["Lit."]),
                ("light lantern", &["Oil 0."]),
                ("drop torch", &["Dropped."]),
            ],
        );
    }

    #[test]
    fn traits_cost_what_they_give_written_out() {
        let [traits, written] = LAMP_TRAITS.map(|items| {
            let text = format!("{LAMP_WORLD}{items}");
            compile(&text, &[("v.agv", DOT.to_vec())]).unwrap()
        });
        // The variables are numbered in another order.
        let size = |logics: &[Vec<u8>]| logics.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(size(&traits.logics), size(&written.logics));
        assert_eq!(traits.words, written.words);
        assert_eq!(traits.items, written.items);
    }

    #[test]
    fn properties_cost_what_their_values_do() {
        let world = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
             view v { file = \"v.agv\"; }\n\
             unmanaged object gull { view = v; }\n\
             object brass { words = \"brass\"; name = \"a brass key\"; location = ego; }\n\
             object iron { words = \"iron\"; name = \"an iron key\"; location = ego; }\n\
             verb look { grammar = \"look at <object>\"; default { print(\"Nothing.\"); } }\n\
             verb use { grammar = \"use <object> with <object>\"; default { print(\"No use.\"); } }\n\
             room beach {}\n";
        let traits = "trait Lock { property key : object; property bird : object = gull;\n\
                 property text : string = \"Shut.\"; property tries : integer = 1;\n\
                 property at : room = beach; property icon : view = v;\n\
                 location = self.at; view = self.icon; x = self.tries; y = 100;\n\
                 var $left = self.tries * 2;\n\
                 on look { if $left > self.tries { print(self.text); }\n\
                     else { self.bird.show(self.tries + 9, 90); print(\"Open.\"); } }\n\
                 on use(self.key) { $left -= 1; self.key.move_to(self.at);\n\
                     if self.key.is_in(self.at) { print(\"Click.\"); } } }\n\
             trait Rusty : Lock { text = \"Rust.\"; tries = 2; }\n\
             object chest : Lock { words = \"chest\"; key = brass; }\n\
             object locker : Rusty { words = \"locker\"; key = iron; tries = 3; }";
        let written = |name: &str, key: &str, text: &str, tries: u8| {
            format!(
                "object {name} {{ words = \"{name}\"; location = beach; view = v; x = {tries};\n\
                 y = 100; var $left = {tries} * 2;\n\
                 on look {{ if $left > {tries} {{ print(\"{text}\"); }}\n\
                     else {{ gull.show({tries} + 9, 90); print(\"Open.\"); }} }}\n\
                 on use({key}) {{ $left -= 1; {key}.move_to(beach);\n\
                     if {key}.is_in(beach) {{ print(\"Click.\"); }} }} }}\n"
            )
        };
        let written =
            written("chest", "brass", "Shut.", 1) + &written("locker", "iron", "Rust.", 3);
        let files = |items: &str| {
            let text = format!("{world}{items}");
            let files = compile(&text, &[("v.agv", DOT.to_vec())]).unwrap();
            (files.logics, files.words, files.items)
        };
        let expected = files(&written);
        let with_traits = files(traits);
        // The variables may be numbered in another order.
        let size = |logics: &[Vec<u8>]| logics.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(size(&with_traits.0), size(&expected.0));
        assert_eq!((with_traits.1, with_traits.2), (expected.1, expected.2));

        let mut game = playing(&format!("{world}{traits}"));
        game.take();
        says(
            &mut game,
            &[
                ("look at chest", &["Shut."]),
                ("look at locker", &["Rust."]),
                ("use chest with iron", &["No use."]),
                ("use chest with brass", &["Click."]),
                ("look at chest", &["Open."]),
                ("use locker with iron", &["Click."]),
                ("look at locker", &["Rust."]),
            ],
        );
    }

    /// Lamps with methods, and the same game with every call written out as a
    /// block.
    const METHODS: [&str; 2] = [
        "trait Lamp { var $lit = false; var $oil = 2; property glow : string = \"It glows.\";\n\
             method light() { let $n = $oil;\n\
                 if $lit { print(\"Lit.\"); } else if $n > 0 {\n\
                     $lit = true; $oil -= 1; $uses += 1; print(self.glow); } }\n\
             method snuff() { $lit = false; }\n\
             on light { self.light(); } on look { self.snuff(); self.light(); } }\n\
         trait Bright : Lamp { method light() { print(\"Bright!\"); Lamp::light(); } }\n\
         object lantern : Lamp { words = \"lantern\"; location = beach; }\n\
         object torch : Lamp { words = \"torch\"; location = beach; glow = \"It flares.\";\n\
             method light() { print(\"A match.\"); Lamp::light(); } }\n\
         object candle : Bright { words = \"candle\"; location = beach; }\n\
         verb gust { grammar = \"gust\"; default { lantern.snuff(); torch.snuff(); } }\n\
         room beach { var $n = 7; on key(F6) { let $lit = 5; lantern.light(); torch.light();\n\
             print(\"$n $lit $uses\"); } }",
        "object lantern { var $lit = false; var $oil = 2; words = \"lantern\"; location = beach;\n\
             on light { { let $n = $oil; if $lit { print(\"Lit.\"); } else if $n > 0 {\n\
                 $lit = true; $oil -= 1; $uses += 1; print(\"It glows.\"); } } }\n\
             on look { { $lit = false; } { let $n = $oil; if $lit { print(\"Lit.\"); }\n\
                 else if $n > 0 {\n\
                 $lit = true; $oil -= 1; $uses += 1; print(\"It glows.\"); } } } }\n\
         object torch { var $lit = false; var $oil = 2; words = \"torch\"; location = beach;\n\
             on light { { print(\"A match.\"); { let $n = $oil; if $lit { print(\"Lit.\"); }\n\
                 else if $n > 0 {\n\
                 $lit = true; $oil -= 1; $uses += 1; print(\"It flares.\"); } } } }\n\
             on look { { $lit = false; } { print(\"A match.\"); { let $n = $oil;\n\
                 if $lit { print(\"Lit.\"); } else if $n > 0 {\n\
                 $lit = true; $oil -= 1; $uses += 1; print(\"It flares.\"); } } } } }\n\
         object candle { var $lit = false; var $oil = 2; words = \"candle\"; location = beach;\n\
             on light { { print(\"Bright!\"); { let $n = $oil; if $lit { print(\"Lit.\"); }\n\
                 else if $n > 0 {\n\
                 $lit = true; $oil -= 1; $uses += 1; print(\"It glows.\"); } } } }\n\
             on look { { $lit = false; } { print(\"Bright!\"); { let $n = $oil;\n\
                 if $lit { print(\"Lit.\"); } else if $n > 0 {\n\
                 $lit = true; $oil -= 1; $uses += 1; print(\"It glows.\"); } } } } }\n\
         verb gust { grammar = \"gust\"; default { lantern.$lit = false; torch.$lit = false; } }\n\
         room beach { var $n = 7; on key(F6) { let $lit = 5;\n\
             { let $n = lantern.$oil; if lantern.$lit { print(\"Lit.\"); } else if $n > 0 {\n\
                 lantern.$lit = true; lantern.$oil -= 1; $uses += 1; print(\"It glows.\"); } }\n\
             { print(\"A match.\"); { let $n = torch.$oil;\n\
                 if torch.$lit { print(\"Lit.\"); } else if $n > 0 {\n\
                 torch.$lit = true; torch.$oil -= 1; $uses += 1; print(\"It flares.\"); } } }\n\
             print(\"$n $lit $uses\"); } }",
    ];

    /// What the games made from `METHODS` have in common.
    const METHODS_WORLD: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        var $uses = 0;\n\
        verb light { grammar = \"light <object>\"; default { print(\"No.\"); } }\n\
        verb look { grammar = \"look at <object>\"; default { print(\"Nothing.\"); } }\n";

    #[test]
    fn methods_run_where_they_are_called() {
        for items in METHODS {
            let mut game = playing(&format!("{METHODS_WORLD}{items}"));
            game.take();
            says(
                &mut game,
                &[
                    ("light lantern", &["It glows."]),
                    ("light lantern", &["Lit."]),
                    // The trait's handler runs the object's own method.
                    ("light torch", &["A match.", "It flares."]),
                    ("light candle", &["Bright!", "It glows."]),
                    ("look at candle", &["Bright!", "It glows."]),
                    ("look at candle", &["Bright!"]),
                    ("gust", &[]),
                ],
            );
            let saved = game.save();
            // The room's variables are apart from the methods'.
            game.press_keys(&[F6]);
            assert_eq!(
                game.printed(),
                ["It glows.", "A match.", "It flares.", "7 5 6"]
            );
            game.restore(&saved);
            game.take();
            says(&mut game, &[("light torch", &["A match.", "It flares."])]);
        }
    }

    #[test]
    fn methods_cost_what_they_do_written_out() {
        let [methods, written] = METHODS.map(|items| {
            let text = format!("{METHODS_WORLD}{items}");
            compile(&text, &[("v.agv", DOT.to_vec())]).unwrap()
        });
        // The variables are numbered in another order.
        let size = |logics: &[Vec<u8>]| logics.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(size(&methods.logics), size(&written.logics));
        assert_eq!(
            (methods.words, methods.items),
            (written.words, written.items)
        );
        // One that nothing calls costs nothing.
        let unused = METHODS[0].replacen(
            "method snuff()",
            "var $spare = 1; method spare() { let $n = $oil; $spare += $n; ego.set_view(v); print(\"Spare.\"); }\n\
             method snuff()",
            1,
        );
        let unused = compile(
            &format!("{METHODS_WORLD}{unused}"),
            &[("v.agv", DOT.to_vec())],
        );
        assert_eq!(unused.unwrap().logics, methods.logics);
    }

    #[test]
    fn a_method_that_moves_ego_ends_its_caller() {
        let text = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
            view v { file = \"v.agv\"; }\n\
            var $open = false;\n\
            object door { method go() { ego.move_to(cove); print(\"never\"); }\n\
                method open() { if $open { self.go(); print(\"never\"); } print(\"Shut.\"); } }\n\
            room beach { on key(F6) { door.open(); $open = true; print(\"Still here.\"); } }\n\
            room cove { on enter { print(\"Cove.\"); } }";
        let mut game = playing(text);
        game.take();
        game.press_keys(&[F6]);
        assert_eq!(game.printed(), ["Shut.", "Still here."]);
        assert!(game.press_keys(&[F6]));
        game.settle();
        assert_eq!(game.printed(), ["Cove."]);
    }

    #[test]
    fn methods_change_pictures_only_where_their_callers_can() {
        let errors = |rest: &str| {
            let text = format!(
                "object ego {{ location = beach; view = v; x = 70; y = 100; }}\n\
                 view v {{ file = \"v.agv\"; }} picture p {{ file = \"p.agp\"; }}\n\
                 unmanaged object gull {{ view = v; }}\n\
                 verb look {{ grammar = \"look at <object>\"; default {{}} }}\n\
                 object a {{ words = \"a1\"; method m() {{ self.n(); }}\n\
                 method n() {{ picture = p; }} {rest}"
            );
            let files = [("v.agv", DOT.to_vec()), ("p.agp", vec![0xFF])];
            let errors = compile(&text, &files).err().unwrap_or_default();
            let called = |d: &Diagnostic| {
                let notes = d.notes.iter();
                let calls = notes.filter(|n| n.message == "the method is called here");
                let at = |span: Span| text[span.start..span.end].to_string();
                calls.map(|n| at(n.span.unwrap())).collect::<Vec<_>>()
            };
            let errors = errors.iter().map(|d| (d.message.clone(), called(d)));
            errors.collect::<Vec<_>>()
        };
        let cannot = |what: &str, calls: &[&str]| {
            let calls = calls.iter().map(|call| call.to_string()).collect();
            vec![(format!("{what} cannot change the picture on AGI"), calls)]
        };
        assert_eq!(errors("} room beach { on enter { a.m(); } }"), []);
        assert_eq!(
            errors("} room beach { on key(F6) { a.m(); } }"),
            cannot("`on key`", &["self.n()", "a.m()"])
        );
        assert_eq!(
            errors("} room beach { on look { a.n(); } }"),
            cannot("a room's or an area's handler for a command", &["a.n()"])
        );
        assert_eq!(
            errors("on look { self.m(); } } room beach {}"),
            cannot(
                "an object's handler for a command",
                &["self.n()", "self.m()"]
            )
        );
        // What is wrong wherever it is called is reported once.
        let far = errors(
            "method far() { gull.show(159, 200); print(\"\u{e9}\"); } }\n\
             room beach { on enter { a.far(); a.far(); } on key(F6) { a.far(); } }\n\
             room cove { on enter { a.far(); } }",
        );
        assert_eq!(far.len(), 2, "{far:?}");
    }

    /// The errors for a game with `items`, whose `ego` has a view of one loop,
    /// with another of five.
    fn method_errors(items: &str) -> Vec<(String, String)> {
        let text = format!(
            "object ego {{ location = beach; view = v; x = 70; y = 100; }}\n\
             view v {{ file = \"v.agv\"; }} view five {{ file = \"five.agv\"; }}\n\
             verb use {{ grammar = \"use <object>\"; default {{}} }}\n\
             unmanaged object gull {{ view = v; }}\n\
             object rock {{ words = \"rock\"; view = v; location = beach; x = 9; y = 90; }}\n\
             {items}"
        );
        let files = [("v.agv", DOT.to_vec()), ("five.agv", loops_view(&[1; 5]))];
        let errors = compile(&text, &files).err().unwrap_or_default();
        let at = |span: Span| text[span.start..span.end].to_string();
        let errors = errors.iter().filter(|d| d.is_error());
        errors
            .map(|d| (d.message.clone(), at(d.span.unwrap())))
            .collect()
    }

    #[test]
    fn unused_methods_have_the_errors_they_would_have() {
        for (body, expected) in [
            // `ego` may have a view that only the method gives it.
            (
                "ego.set_view(five); ego.play(4, 1); if ego.has_loop(4) {}",
                vec![],
            ),
            (
                "ego.set_view(five); ego.play(5, 1);",
                vec![("no view `ego` can have has loop 5", "5")],
            ),
            (
                "ego.play(1, 1);",
                vec![("no view `ego` can have has loop 1", "1")],
            ),
            ("gull.show(10, 90); rock.move_to(beach, 10, 90);", vec![]),
            (
                "gull.show(10, 200); gull.walk_to(200, 90, 1);",
                vec![
                    ("the row given to `show` is out of range for AGI", "200"),
                    (
                        "the column given to `walk_to` is out of range for AGI",
                        "200",
                    ),
                ],
            ),
            (
                "rock.move_to(beach, 10, 201); ego.move_to(beach, 10, 202);",
                vec![
                    ("the row given to `move_to` is out of range for AGI", "201"),
                    (
                        "the row given to `ego.move_to` is out of range for AGI",
                        "202",
                    ),
                ],
            ),
            (
                "if true { print(\"caf\u{e9}\"); }",
                vec![("character U+00E9 cannot be used in a message", "\u{e9}")],
            ),
        ] {
            let expected: Vec<_> = expected
                .into_iter()
                .map(|(message, at)| (message.to_string(), at.to_string()))
                .collect();
            let object = format!("object a {{ method m() {{ {body} }} }}");
            let in_trait = format!("trait T {{ method m() {{ {body} }} }}");
            let handler = format!("trait T {{ on use {{ {body} }} }}");
            for (what, items) in [
                ("unused", format!("{object} room beach {{}}")),
                (
                    "used",
                    format!("{object} room beach {{ on key(F6) {{ a.m(); a.m(); }} }}"),
                ),
                ("in a trait", format!("{in_trait} room beach {{}}")),
                ("in a trait's handler", format!("{handler} room beach {{}}")),
            ] {
                assert_eq!(method_errors(&items), expected, "{what}: {body}");
            }
        }
        // One method can give `ego` the view that another needs.
        let two = "object a { method m() { ego.set_view(five); } method n() { ego.play(4, 1); } }";
        assert_eq!(method_errors(&format!("{two} room beach {{}}")), []);
        // What each object gives a trait is not known.
        let given = "trait T { property n : integer; property o : object; property w : view;\n\
                     method m() { gull.show(self.n + 1, self.n); self.o.show(200, 200);\n\
                     self.show(200, 200); ego.set_view(self.w); ego.play(9, 1);\n\
                     ego.move_to(beach, self.n, self.n); } }";
        assert_eq!(method_errors(&format!("{given} room beach {{}}")), []);
    }

    #[test]
    fn a_trait_that_no_object_has_costs_nothing() {
        let files = |items: &str| {
            let text = format!("{LAMP_WORLD}{}{items}", LAMP_TRAITS[1]);
            let files = compile(&text, &[("v.agv", DOT.to_vec())]).unwrap();
            (files.logics, files.words, files.items)
        };
        let unused = "\ntrait Lamp { property n : integer; property o : object; property w : view = v;\n\
                      let $n = self.n; on look { self.o.remove(); ego.set_view(self.w); }\n\
                      var $lit = false; words = \"glim\"; on light { $lit = true;\n\
                      ego.set_view(v); print(\"Never $lit.\"); } }";
        assert_eq!(files(unused), files(""));
    }

    #[test]
    fn unused_object_bindings_cost_nothing() {
        let files = |text: &str| {
            let files = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
            (files.logics, files.words)
        };
        let text = LAMPS.replace("${start}", "");
        let without = text.replace("var $unused = 5;", "");
        assert_ne!(text, without);
        assert_eq!(files(&text), files(&without));
        // A `let` is its value.
        let inline = without
            .replace("let $most = 9;", "")
            .replace("torch.$most", "9")
            .replace("$most + 1", "10");
        assert_eq!(files(&inline), files(&without));
    }

    const UNKNOWN: &[&str] = &["I don't understand that word."];
    const MISUNDERSTOOD: &[&str] = &["I don't understand."];
    const ABSENT: &[&str] = &["You don't see that here."];
    const NOT_CARRIED: &[&str] = &["You aren't carrying that."];

    /// `VERBS` with a chest and a rock on the beach, a key and a lamp the
    /// player carries, and a gem in the cove.
    const VERBS: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        var $looks = 0;\n\
        object chest { words = \"chest\", \"box\"; location = beach; }\n\
        object rock { words = \"rock\"; view = v; location = beach; x = 9; y = 90; }\n\
        object key { name = \"a key\"; words = \"key\"; location = ego; }\n\
        object lamp { name = \"a lamp\"; words = \"lamp\", \"light\"; location = ego; }\n\
        object gem { name = \"a gem\"; words = \"gem\"; location = cove; }\n\
        object ghost { words = \"ghost\"; }\n\
        verb look { grammar = \"look\", \"look around\";\n\
            default { let $n = $looks + 1; $looks = $n; print(\"Look $n.\"); } }\n\
        verb examine { grammar = \"examine <object>\", \"look at <object>\", \"look <object>\";\n\
            default { print(\"Examined.\"); } }\n\
        verb unlock { grammar = \"unlock <object> with <held>\", \"open up <object> with <held>\";\n\
            default { print(\"Unlocked.\"); } }\n\
        verb put { grammar = \"put <held> on <object>\"; default { print(\"Put.\"); } }\n\
        verb light { grammar = \"light <held>\"; default { print(\"Lit.\"); } }\n\
        verb rest { grammar = \"take cover\", \"get in\"; default { print(\"Safe.\"); } }\n\
        verb go { grammar = \"go\"; default { print(\"Going.\"); ego.move_to(cove, 30, 60); } }\n\
        verb smash { grammar = \"smash <object>\"; default { rock.move_to(cove, 5, 80); } }\n\
        room beach { east = cove;\n\
            on key(F1) { chest.remove(); print(\"Gone.\"); }\n\
            on key(F2) { chest.move_to(beach); print(\"Back.\"); }\n\
            on key(F3) { key.move_to(cove); print(\"Stolen.\"); }\n\
            on key(F4) { key.move_to(ego); print(\"Returned.\"); }\n\
            on key(F6) { ego.move_to(cove); } }\n\
        room cove { west = beach; on enter { print(\"The cove.\"); } }";

    #[test]
    fn verbs_run_their_defaults() {
        use super::super::sim::Event;
        let mut game = playing(VERBS);
        assert!(game.input);
        says(
            &mut game,
            &[
                ("look", &["Look 1."]),
                ("Look around!", &["Look 2."]),
                ("look at the box", &["Examined."]),
                ("look chest", &["Examined."]),
                ("examine key", &["Examined."]),
                ("look gem", ABSENT),
                ("examine ghost", ABSENT),
                ("unlock the chest with a key", &["Unlocked."]),
                ("open up chest with light", &["Unlocked."]),
                ("unlock chest with rock", NOT_CARRIED),
                ("unlock chest with gem", NOT_CARRIED),
                // Every `<object>` is checked before any `<held>`.
                ("unlock gem with rock", ABSENT),
                ("put rock on gem", ABSENT),
                ("put rock on chest", NOT_CARRIED),
                ("put key on key", &["Put."]),
                // One word, as a verb and an object.
                ("light light", &["Lit."]),
                ("light rock", NOT_CARRIED),
                ("take cover", &["Safe."]),
                ("get in", &["Safe."]),
                // The built-in commands.
                ("take light", &["You already have that."]),
                ("get rock", &["You can't take that."]),
                ("take gem", ABSENT),
                ("drop key", &["Dropped."]),
                ("get key", &["Taken."]),
                // An unknown word comes first, wherever it is.
                ("examine xyzzy", UNKNOWN),
                ("xyzzy chest", UNKNOWN),
                ("look at chest xyzzy", UNKNOWN),
                ("look at", MISUNDERSTOOD),
                ("examine", MISUNDERSTOOD),
                ("examine around", MISUNDERSTOOD),
                ("examine chest key", MISUNDERSTOOD),
                ("unlock chest", MISUNDERSTOOD),
                ("unlock chest key", MISUNDERSTOOD),
                ("unlock with chest key", MISUNDERSTOOD),
                ("take in", MISUNDERSTOOD),
                ("get cover", MISUNDERSTOOD),
                ("chest", MISUNDERSTOOD),
                ("the", &[]),
                ("", &[]),
            ],
        );
        for line in ["i", "inventory"] {
            assert!(!game.type_line(line));
            assert_eq!(game.take(), [Event::Inventory(vec![3, 4])], "{line}");
        }
        // A command runs once.
        assert!(!game.type_line("look"));
        assert!(!game.cycle());
        assert_eq!(game.printed(), ["Look 3."]);
        // A `default` can move `ego`, and an object it draws in any room.
        assert!(!game.type_line("smash chest"));
        assert!(!game.objects[1].drawn);
        assert!(game.type_line("go"));
        game.settle();
        assert_eq!(game.printed(), ["Going.", "The cove."]);
        assert_eq!((game.objects[0].x, game.objects[0].y), (30, 60));
        assert!(game.objects[1].drawn);
        says(
            &mut game,
            &[("examine gem", &["Examined."]), ("look box", ABSENT)],
        );
        // Saving and restarting.
        let saved = game.save();
        game.restart();
        game.take();
        says(&mut game, &[("look", &["Look 1."])]);
        game.restore(&saved);
        game.take();
        says(&mut game, &[("look", &["Look 4."])]);
    }

    #[test]
    fn a_shortcut_runs_before_a_command_is_checked() {
        let mut game = playing(VERBS);
        let (f1, f2, f3, f4, f6) = (59, 60, 61, 62, 64);
        for (key, line, expected) in [
            (f1, "examine chest", ["Gone.", "You don't see that here."]),
            (f2, "examine chest", ["Back.", "Examined."]),
            (
                f3,
                "unlock chest with key",
                ["Stolen.", "You aren't carrying that."],
            ),
            (f4, "unlock chest with key", ["Returned.", "Unlocked."]),
            // These are about the line, whatever the shortcut does.
            (f1, "unlock chest", ["Gone.", "I don't understand."]),
            (
                f2,
                "unlock xyzzy",
                ["Back.", "I don't understand that word."],
            ),
        ] {
            assert!(!game.press_and_type(key, line), "{line}");
            assert_eq!(game.printed(), expected, "{line}");
        }
        // Leaving the room discards the command, whatever was typed.
        for line in ["look", "xyzzy", "chest"] {
            assert!(game.press_and_type(f6, line), "{line}");
            game.settle();
            assert!(!game.cycle());
            assert_eq!(game.printed(), ["The cove."], "{line}");
            game.walk(4);
        }
    }

    #[test]
    fn a_word_and_an_object_in_the_same_place() {
        let literal =
            "verb a { grammar = \"look around\", \"turn over\"; default { print(\"A\"); } }";
        let object =
            "verb b { grammar = \"look <object>\", \"turn <object>\"; default { print(\"B\"); } }";
        let literal2 =
            "verb c { grammar = \"open <object> with care\"; default { print(\"C\"); } }";
        let object2 =
            "verb d { grammar = \"open <object> with <object>\"; default { print(\"D\"); } }";
        for verbs in [
            [literal, object, literal2, object2],
            [object2, literal2, object, literal],
        ] {
            let mut game = playing(&format!(
                "object ego {{ location = r; }} room r {{}}\n\
                 object key {{ words = \"key\"; location = r; }}\n\
                 object box {{ words = \"box\"; location = r; }}\n{}",
                verbs.join("\n")
            ));
            says(
                &mut game,
                &[
                    ("look around", &["A"]),
                    ("look key", &["B"]),
                    ("look over", MISUNDERSTOOD),
                    ("turn over", &["A"]),
                    ("turn box", &["B"]),
                    ("turn around", MISUNDERSTOOD),
                    ("open box with care", &["C"]),
                    ("open box with key", &["D"]),
                    ("open box with around", MISUNDERSTOOD),
                    ("open care with key", MISUNDERSTOOD),
                ],
            );
        }
    }

    #[test]
    fn verbs_without_objects_to_name() {
        // A verb alone turns input on. A sentence for an object matches
        // nothing.
        let mut game = playing(
            "object ego { location = r; } room r {}\n\
             verb wait { grammar = \"wait\"; default { print(\"Time passes.\"); } }\n\
             verb eat { grammar = \"eat <object>\"; default { print(\"Yum.\"); } }",
        );
        says(
            &mut game,
            &[
                ("wait", &["Time passes."]),
                ("eat", MISUNDERSTOOD),
                ("eat wait", MISUNDERSTOOD),
                ("take wait", MISUNDERSTOOD),
                ("eat shoe", UNKNOWN),
            ],
        );
    }

    #[test]
    fn verbs_words_have_groups_of_their_own() {
        let resources = compile(VERBS, &[("v.agv", DOT.to_vec())]).unwrap();
        let group = |word: &str| {
            let found = resources.words.iter().find(|(known, _)| known == word);
            found.unwrap_or_else(|| panic!("{word}")).1
        };
        assert_eq!(group("the"), 0);
        // Synonyms share a group unless a sentence uses one of them.
        assert_eq!(group("chest"), group("box"));
        assert_ne!(group("lamp"), group("light"));
        assert_ne!(group("take"), group("get"));
        assert_eq!(group("i"), group("inventory"));
        let words = [
            "chest", "lamp", "light", "take", "get", "drop", "i", "look", "at", "with",
        ];
        let groups: BTreeSet<u16> = words.into_iter().map(group).collect();
        assert_eq!(groups.len(), words.len());
        assert!(resources.words.is_sorted());
    }

    #[test]
    fn verb_limits() {
        let game = |words: &str, sentence: &str| {
            let text = format!(
                "object ego {{ location = r; }} room r {{}}\n\
                 object o {{ words = {words}; location = r; }}\n\
                 verb v {{ grammar = \"{sentence}\"; default {{}} }}"
            );
            compile(&text, &[]).map(|_| ()).map_err(|errors| {
                errors
                    .into_iter()
                    .map(|error| error.message)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(game("\"o\"", "v b c d e f g h j <object>"), Ok(()));
        assert_eq!(
            game("\"o\"", "v b c d e f g h j k <object>"),
            Err(vec![
                "sentence `v b c d e f g h j k <object>` has too many words for AGI".into()
            ])
        );
        // 38 characters, even with the shortest possible word for an object:
        // whatever words the objects have, those are only warned about.
        let word = "w".repeat(33);
        let long = "w".repeat(31);
        for (sentence, fits) in [
            (format!("very {word}"), true),
            (format!("every {word}"), false),
            (format!("very {long} <object>"), true),
            (format!("every {long} <object>"), false),
            ("disassemble <object>".to_string(), true),
        ] {
            let expected = if fits {
                Ok(())
            } else {
                Err(vec![format!("sentence `{sentence}` is too long for AGI")])
            };
            assert_eq!(game(&format!("\"{word}\""), &sentence), expected);
        }
        let many = |count: usize| {
            let verbs: String = (0..count)
                .map(|n| format!("verb v{n} {{ grammar = \"v{n}\"; default {{}} }}\n"))
                .collect();
            compile(
                &format!("object ego {{ location = r; }} room r {{}}\n{verbs}"),
                &[],
            )
        };
        assert!(many(250).is_ok());
        let errors = many(251).unwrap_err();
        assert_eq!(errors[0].message, "too many verbs for AGI");
    }

    /// The `count`th of a series of three-letter words in order, from 0.
    fn series(count: usize) -> String {
        let letter = |n: usize| char::from(b"abcdefghijklmnopqrstuvwxyz"[n % 26]);
        // No word is ignored, as `the` and `an` are.
        let word: String = [count / 1296, count / 36 % 36, count % 36]
            .into_iter()
            .enumerate()
            .map(|(place, n)| {
                if place > 0 && n < 10 {
                    char::from(b'0' + u8::try_from(n).unwrap())
                } else {
                    letter(if place > 0 { n - 10 } else { n })
                }
            })
            .collect();
        if word == "the" {
            "zzzz".to_string()
        } else {
            word
        }
    }

    #[test]
    fn no_word_has_group_9999() {
        // Sentences of ten words, nine of them their own: about 10,000 words
        // in all, which fit a logic and `WORDS.TOK`.
        let words: Vec<String> = (0..10_080).map(series).collect();
        let sentences: Vec<String> = words
            .chunks(9)
            .map(|words| format!("\"v {}\"", words.join(" ")))
            .collect();
        let text = format!(
            "object ego {{ location = r; }} room r {{}}\n\
             verb v {{ grammar = {}; default {{ print(\"Yes.\"); }} }}",
            sentences.join(", ")
        );
        let resources = compile(&text, &[]).unwrap();
        let mut groups: Vec<u16> = resources.words.iter().map(|&(_, group)| group).collect();
        groups.sort_unstable();
        assert!(groups.last() > Some(&10_000));
        assert!(!groups.contains(&9999) && !groups.contains(&1));
        let at = |wanted: u16| {
            let found = resources.words.iter().find(|(_, group)| *group == wanted);
            words
                .iter()
                .position(|word| *word == found.unwrap().0)
                .unwrap()
        };
        assert_eq!(at(9998) + 1, at(10_000));
        // The sentences around there match only themselves.
        let mut game = playing(&text);
        for sentence in at(9998) / 9 - 1..=at(10_000) / 9 + 1 {
            let own = &words[sentence * 9..sentence * 9 + 9];
            says(&mut game, &[(&format!("v {}", own.join(" ")), &["Yes."])]);
            for place in 0..9 {
                let mut line = own.to_vec();
                line[place] = words[0].clone();
                says(
                    &mut game,
                    &[(&format!("v {}", line.join(" ")), MISUNDERSTOOD)],
                );
            }
        }
    }

    #[test]
    fn a_game_can_run_out_of_groups() {
        // 65,800 different words of four characters, seven to a sentence.
        let digit = |n: usize| char::from(b"0123456789abcdefghijklmnopqrstuvwxyz"[n % 36]);
        let word = |n: usize| {
            let first = digit(10 + n / 46_656);
            [first, digit(n / 1296), digit(n / 36), digit(n)]
                .iter()
                .collect::<String>()
        };
        let words: Vec<String> = (0..65_800).map(word).collect();
        let sentences: Vec<String> = words
            .chunks(7)
            .map(|words| format!("\"{}\"", words.join(" ")))
            .collect();
        let text = format!(
            "object ego {{ location = r; }} room r {{}}\n\
             verb v {{ grammar = {}; default {{}} }}",
            sentences.join(", ")
        );
        let errors = compile(&text, &[]).unwrap_err();
        assert_eq!(errors[0].message, "too many different words for AGI");
    }

    #[test]
    fn long_objects_do_not_break_verbs() {
        let long = "abcdefghijklmnopqrst";
        // The warnings for an `unlock` and a `look` sentence, in a game with
        // a chest, a key and `extra`.
        let warned = |extra: &str| -> Vec<(String, Vec<String>)> {
            let text = format!(
                "object ego {{ location = r; }} room r {{}}\n\
                 object chest {{ words = \"chest\"; location = r; }}\n\
                 object key {{ name = \"a key\"; words = \"key\"; location = ego; }}\n{extra}\n\
                 verb unlock {{ grammar = \"unlock <object> with <held>\"; default {{}} }}\n\
                 verb look {{ grammar = \"look <object>\"; default {{}} }}"
            );
            compile(&text, &[]).expect("the game compiles");
            let file = crate::source::SourceFile::new("t.qv", text.clone());
            let program = crate::parser::parse_source(file).unwrap();
            let mut read = |_, _: &str| Err(std::io::Error::other("no files"));
            let game = crate::check::check(&program, &mut read).0.unwrap();
            let warnings = warnings(&game, &[]);
            assert!(warnings.iter().all(|warning| !warning.is_error()));
            let notes = |warning: &Diagnostic| {
                warning
                    .notes
                    .iter()
                    .map(|note| note.message.clone())
                    .collect()
            };
            warnings
                .iter()
                .map(|w| (w.message.clone(), notes(w)))
                .collect()
        };
        assert_eq!(warned(""), []);
        // `unlock` ... `with key` leaves 22 characters for the first object.
        let scenery = |word: &str| format!("object o {{ words = \"{word}\"; location = r; }}");
        let portable =
            |words: &str| format!("object o {{ name = \"o\"; words = {words}; location = r; }}");
        assert_eq!(warned(&scenery(long)), []);
        assert_eq!(warned(&portable("\"abcdefghijklmnopqrst\"")), []);
        let found = warned(&scenery("abcdefghijklmnopqrstuvw"));
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].0,
            "`unlock <object> with <held>` is too long to type on AGI with some objects"
        );
        assert_eq!(
            found[0].1[0],
            "`unlock abcdefghijklmnopqrstuvw with key` has 39 characters, and the input line \
             takes 38 on ScummVM, and 40 on Sierra's interpreter"
        );
        // The longest two objects, and a shorter word for one of them.
        let two = |words: &str| {
            format!(
                "{}\n{}",
                scenery("abcdefghijklmno"),
                portable(words).replace("object o", "object p")
            )
        };
        assert_eq!(warned(&two("\"qrstuvwxyz\"")).len(), 0);
        assert_eq!(warned(&two("\"pqrstuvwxyz\"")).len(), 1);
        assert_eq!(warned(&two("\"pqrstuvwxyz\", \"pq\"")).len(), 0);
    }

    /// A chest that says which of its handlers responds, with two keys that
    /// have their own, and a stick that has none.
    const RESPONSES: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        var $count = 5;\n\
        object chest { words = \"chest\"; location = beach;\n\
            on unlock { print(\"Any.\"); }\n\
            on unlock(brass) { var $a = 7; default(); print(\"Brass $a.\"); default(); }\n\
            on open { brass.remove(); ego.move_to(cove); }\n\
            on examine { print(\"Before.\"); } }\n\
        object brass { name = \"brass\"; words = \"brass\"; location = ego; }\n\
        object iron { name = \"iron\"; words = \"iron\"; location = ego;\n\
            on unlock(iron) { print(\"Silly.\"); } }\n\
        object stick { name = \"stick\"; words = \"stick\"; location = ego; }\n\
        object chest { on unlock(iron) { print(\"Iron.\"); }\n\
            on examine { default(); print(\"After.\"); default(); }\n\
            on unlock { print(\"Any again.\"); } }\n\
        verb unlock { grammar = \"unlock <object> with <held>\";\n\
            default { var $b = $count; $count += 1; print(\"Default $b.\"); } }\n\
        verb examine { grammar = \"examine <object>\"; default { print(\"Nothing.\"); } }\n\
        verb open { grammar = \"open <object>\"; default { print(\"Shut.\"); } }\n\
        room beach { on key(F1) { chest.move_to(cove); } on key(F2) { chest.move_to(beach); }\n\
            on key(F3) { brass.move_to(cove); } on key(F4) { brass.move_to(ego); } }\n\
        room cove { on enter { print(\"The cove.\"); } }";

    #[test]
    fn the_most_specific_handler_responds() {
        let mut game = playing(RESPONSES);
        says(
            &mut game,
            &[
                // `default()` runs once, and its bindings are its own.
                ("unlock chest with brass", &["Default 5.", "Brass 7."]),
                ("unlock chest with iron", &["Iron."]),
                ("unlock chest with stick", &["Any.", "Any again."]),
                ("unlock iron with iron", &["Silly."]),
                ("unlock iron with brass", &["Default 6."]),
                ("unlock stick with iron", &["Default 7."]),
                ("examine chest", &["Before.", "Nothing.", "After."]),
                ("examine iron", &["Nothing."]),
                ("open iron", &["Shut."]),
                ("unlock chest with chest", NOT_CARRIED),
            ],
        );
        // The checks come first, and see what a shortcut did.
        for (key, line, expected) in [
            (59, "unlock chest with iron", ABSENT),
            (59, "examine chest", ABSENT),
            (60, "unlock chest with iron", &["Iron."][..]),
            (61, "unlock chest with brass", NOT_CARRIED),
            (62, "unlock chest with brass", &["Default 8.", "Brass 7."]),
        ] {
            assert!(!game.press_and_type(key, line), "{line}");
            assert_eq!(game.printed(), expected, "{line}");
        }
        // A handler can move `ego`, and an object the command named.
        assert!(game.type_line("open chest"));
        game.settle();
        assert_eq!(game.printed(), ["The cove."]);
        assert!(!game.cycle());
        says(&mut game, &[("examine brass", ABSENT)]);
    }

    #[test]
    fn a_default_does_not_end_a_hold_its_handler_goes_on_with() {
        for place in ["object rock {", "area world { room r {", "area world {"] {
            let mut game = playing(
                &"object ego { location = r; view = v; x = 70; y = 100; }\n\
             view v { file = \"v.agv\"; } area world { room r {} }\n\
             object rock { words = \"rock\"; location = r; }\n\
                 PLACE\n\
                 on poke { default(); if !ego.has_control() { print(\"Held.\"); }\n\
                     ego.walk(west, 20, 1); }\n\
                 on push { with ego.suspend_control { ego.walk(east, 20, 1); } }\n\
                 on kick { default(); } END\n\
             verb push { grammar = \"push <object>\"; default {} }\n\
             verb poke { grammar = \"poke <object>\"; default { ego.stop(); } }\n\
             verb kick { grammar = \"kick <object>\"; default { ego.stop(); } }"
                    .replace("PLACE", place)
                    .replace("END", &"}".repeat(place.matches('{').count())),
            );
            for (line, control, printed) in [
                ("push rock", false, vec![]),
                // Stops the walk and starts another, still within the hold.
                ("poke rock", false, vec!["Held."]),
                // Stops that one, so nothing is left to wait for.
                ("kick rock", true, vec![]),
            ] {
                assert!(!game.type_line(line));
                assert_eq!(game.printed(), printed, "{place}: {line}");
                assert_eq!(game.control, control, "{place}: {line}");
            }
        }
    }

    /// Nested areas and rooms that respond to commands, with objects that
    /// have their own handlers and objects that have none.
    const PLACES: &str = "object ego { location = hall; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        object chest { words = \"chest\"; location = hall; on open(key) { print(\"Click.\"); } }\n\
        object key { name = \"key\"; words = \"key\"; location = ego;\n\
            on examine { print(\"Brass.\"); } }\n\
        object coin { name = \"coin\"; words = \"coin\"; location = hall; view = v; x = 9; y = 99; }\n\
        object jar { words = \"jar\"; location = vault; }\n\
        object ring { name = \"ring\"; words = \"ring\"; location = hall;\n\
            on take { print(\"Stuck.\"); } on drop { print(\"Still stuck.\"); } }\n\
        verb look { grammar = \"look\"; default { print(\"Nothing.\"); } }\n\
        verb examine { grammar = \"examine <object>\"; default { print(\"Plain.\"); } }\n\
        verb open { grammar = \"open <object> with <held>\";\n\
            default { var $d = 3; print(\"Shut $d.\"); } }\n\
        verb leave { grammar = \"leave\"; default { print(\"How?\"); } }\n\
        area house { var $seen = 0;\n\
            on look { $seen += 1; print(\"House $seen.\"); }\n\
            on examine { print(\"House.\"); }\n\
            on take { print(\"House take.\"); default(); }\n\
            area cellar {\n\
                on examine { print(\"Cellar.\"); }\n\
                room vault { on look { print(\"Vault.\"); } on enter { print(\"In vault.\"); } } }\n\
            room hall { let $h = 40; var $n = 0;\n\
                on key(F1) { coin.remove(); } on key(F2) { coin.move_to(hall); }\n\
                on key(F3) { key.move_to(garden); } on key(F4) { key.move_to(ego); }\n\
                on examine { $n += 1; print(\"Hall $n.\"); default(); }\n\
                on open { var $x = $h + 2; default(); print(\"Hall open $x.\"); default(); }\n\
                on drop { print(\"Clink.\"); default(); default(); }\n\
                on leave { ego.move_to(vault); print(\"No.\"); } }\n\
            room hall { on examine { print(\"Again.\"); default(); } } }\n\
        room garden { }";

    #[test]
    fn rooms_and_areas_respond_for_objects_that_say_nothing() {
        let mut game = playing(PLACES);
        says(
            &mut game,
            &[
                // The object, then the room, then the innermost area.
                ("examine key", &["Brass."]),
                ("examine coin", &["Hall 1.", "Plain.", "Again."]),
                ("examine chest", &["Hall 2.", "Plain.", "Again."]),
                ("look", &["House 1."]),
                ("look", &["House 2."]),
                // Only for the second object the chest has a handler for.
                ("open chest with key", &["Click."]),
                ("open coin with key", &["Shut 3.", "Hall open 42."]),
                ("open coin with coin", NOT_CARRIED),
                // The built-in checks, and objects' own handlers, come first.
                ("take chest", &["You can't take that."]),
                ("take key", &["You already have that."]),
                ("take ring", &["Stuck."]),
                ("drop coin", NOT_CARRIED),
                ("take coin", &["House take.", "Taken."]),
                ("take coin", &["You already have that."]),
                ("open chest with coin", &["Shut 3.", "Hall open 42."]),
                ("drop coin", &["Clink.", "Dropped."]),
                ("examine sky", UNKNOWN),
                ("examine", MISUNDERSTOOD),
            ],
        );
        // A handler earlier in the same moment moves an object.
        for (key, line, expected) in [
            (59, "examine coin", ABSENT),
            (59, "take coin", ABSENT),
            (60, "examine coin", &["Hall 3.", "Plain.", "Again."][..]),
            (61, "open coin with key", NOT_CARRIED),
            (62, "open coin with key", &["Shut 3.", "Hall open 42."]),
        ] {
            assert!(!game.press_and_type(key, line), "{line}");
            assert_eq!(game.printed(), expected, "{line}");
        }
        // The move ends the handler, and the command does not run again in
        // the next room, which has its own.
        assert!(game.type_line("leave"));
        game.settle();
        assert_eq!(game.printed(), ["In vault."]);
        assert!(!game.cycle());
        assert!(game.printed().is_empty());
        says(
            &mut game,
            &[
                ("look", &["Vault."]),
                ("examine key", &["Brass."]),
                ("examine jar", &["Cellar."]),
                ("examine coin", ABSENT),
                ("leave", &["How?"]),
                ("drop key", &["Dropped."]),
                ("take key", &["House take.", "Taken."]),
                ("open key with key", &["Shut 3."]),
            ],
        );
    }

    /// Dropping and taking in a room that handles them does to the object
    /// what they do elsewhere.
    #[test]
    fn a_rooms_default_takes_and_drops_what_was_named() {
        let world = |handlers: &str| {
            playing(&format!(
                "object ego {{ location = r; view = v; x = 70; y = 100; }}\n\
                 view v {{ file = \"v.agv\"; }}\n\
                 object a {{ name = \"a1\"; words = \"red\"; location = r; view = v; x = 9; y = 99; }}\n\
                 object b {{ name = \"b1\"; words = \"blue\"; location = r; view = v; x = 40; y = 99; }}\n\
                 room r {{ {handlers} }}"
            ))
        };
        let mut plain = world("");
        let mut handled = world("on take { default(); } on drop { default(); }");
        for line in [
            "take blue",
            "drop red",
            "take red",
            "drop blue",
            "take blue",
            "drop red",
            "drop blue",
        ] {
            for game in [&mut plain, &mut handled] {
                assert!(!game.type_line(line));
            }
            assert_eq!(plain.printed(), handled.printed(), "{line}");
            for object in 1..=2 {
                assert_eq!(
                    plain.objects[object].drawn, handled.objects[object].drawn,
                    "{line}"
                );
                assert_eq!(
                    (plain.objects[object].x, plain.objects[object].y),
                    (handled.objects[object].x, handled.objects[object].y),
                    "{line}"
                );
            }
        }
    }

    #[test]
    fn a_handler_for_a_command_cannot_change_the_picture_in_a_room_or_an_area() {
        let text = "object ego { location = r; }\n\
            picture p { file = \"p.agp\"; }\n\
            object box { words = \"box\"; location = r; on poke { default(); } }\n\
            object cup { words = \"cup\"; location = r; }\n\
            verb look { grammar = \"look\"; default {} }\n\
            verb poke { grammar = \"poke <object>\"; default { picture = p; } }\n\
            area a { on look { picture = p; } room r { on poke { default(); } }\n\
                room s { on look { picture = p; } } }";
        let errors = compile(text, &[("p.agp", vec![0xFF])]).unwrap_err();
        let found: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(
            found,
            [
                "a room's or an area's handler for a command cannot change the picture on AGI",
                "a room's or an area's handler for a command cannot change the picture on AGI",
                "a verb's `default` cannot change the picture on AGI",
            ]
        );
    }

    #[test]
    fn sentences_added_to_take_and_drop_are_those_commands() {
        const WORLD: &str = "object ego { location = r; view = v; x = 70; y = 100; }\n\
            view v { file = \"v.agv\"; }\n\
            verb take { grammar = \"pick up <object>\", \"get hold of <object>\"; }\n\
            object cup { name = \"cup\"; words = \"cup\"; location = r; view = v; x = 9; y = 99; }\n\
            object rock { words = \"rock\"; location = r; }\n\
            object eel { name = \"eel\"; words = \"eel\"; location = r;\n\
                on take { print(\"Slippery.\"); default(); } }\n\
            verb drop { grammar = \"put <held> down\"; }\n\
            verb take { grammar = \"pick <object> up\"; }\n";
        // With no verb of the author's own, nor a handler in a room.
        let mut game = playing(&[WORLD, "room r {}"].concat());
        says(
            &mut game,
            &[
                ("put cup down", NOT_CARRIED),
                ("pick up the cup", &["Taken."]),
                ("pick up cup", &["You already have that."]),
                ("put the cup down", &["Dropped."]),
                ("get hold of cup", &["Taken."]),
                ("drop cup", &["Dropped."]),
                ("take cup", &["Taken."]),
                ("pick rock up", &["You can't take that."]),
                ("pick eel up", &["Slippery.", "Taken."]),
                ("pick up", MISUNDERSTOOD),
                ("put cup", MISUNDERSTOOD),
                ("hold cup", MISUNDERSTOOD),
                ("get cup", &["You already have that."]),
            ],
        );
        // A room's handlers answer them too, and other verbs can share words.
        let mut game = playing(
            &[
                WORLD,
                "verb put { grammar = \"put <held> on <object>\"; default { print(\"No.\"); } }\n\
                 room r { on take { print(\"Mine.\"); default(); } on drop { print(\"Bye.\"); } }",
            ]
            .concat(),
        );
        says(
            &mut game,
            &[
                ("pick cup up", &["Mine.", "Taken."]),
                ("get hold of eel", &["Slippery.", "Taken."]),
                ("put cup on rock", &["No."]),
                ("put cup down", &["Bye."]),
                ("drop eel", &["Bye."]),
            ],
        );
    }

    #[test]
    fn a_verb_cannot_change_the_picture() {
        let errors = compile(
            "object ego { location = r; } room r {} picture p { file = \"p.agp\"; }\n\
             verb v { grammar = \"v\"; default { picture = p; } }",
            &[("p.agp", vec![0xFF])],
        )
        .unwrap_err();
        assert_eq!(
            errors[0].message,
            "a verb's `default` cannot change the picture on AGI"
        );
    }

    const HANDLERS: &str = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
        view v { file = \"v.agv\"; }\n\
        var $count = 0;\n\
        object shell { name = \"a shell\"; words = \"shell\"; location = beach;\n\
            on take { var $k = 99; default(); $count += 1; print(\"Shell $count.\"); }\n\
            on drop { shell.move_to(cove); print(\"You throw it to the cove.\"); } }\n\
        object lantern { name = \"a lantern\"; words = \"lantern\"; location = ego;\n\
            on drop { print(\"You keep the lantern.\"); } }\n\
        object lamp { name = \"a lamp\"; words = \"lamp\"; view = v; location = cove;\n\
            x = 10; y = 50; on drop { lamp.move_to(beach, 20, 60); default(); } }\n\
        object stone { name = \"a stone\"; words = \"stone\"; location = beach;\n\
            on take { stone.remove(); default(); print(\"Got it anyway.\"); } }\n\
        unmanaged object gull { view = v; }\n\
        object stone { on take { default(); print(\"Second.\"); } }\n\
        object pebble { name = \"a pebble\"; words = \"pebble\"; location = beach;\n\
            on take { gull.show(30, 60); crab.move_to(beach); } }\n\
        object crab { view = v; x = 40; y = 60; }\n\
        area shore {\n\
            var $a = 7;\n\
            room beach { east = cove; on enter { print(\"a is $a.\"); } }\n\
            room cove { west = beach; }\n\
        }";

    #[test]
    fn object_handlers() {
        use super::super::sim::Machine;
        let (east, west) = (2, 4);
        let (beach, cove) = (1, 2);
        let resources = compile(HANDLERS, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        game.settle();
        assert_eq!(game.printed(), ["a is 7."]);
        let says = |game: &mut Machine, line: &str, expected: &[&str]| {
            assert!(!game.type_line(line), "{line}");
            assert_eq!(game.printed(), expected, "{line}");
        };
        // `default()` runs the default action where it is; a handler
        // without one replaces it.
        says(&mut game, "take shell", &["Taken.", "Shell 1."]);
        assert_eq!(game.items[1], 255);
        says(&mut game, "drop shell", &["You throw it to the cove."]);
        assert_eq!(game.items[1], cove);
        says(&mut game, "drop lantern", &["You keep the lantern."]);
        assert_eq!(game.items[2], 255);
        // The checks come first: no handler runs.
        says(&mut game, "take shell", &["You don't see that here."]);
        // Only the first `default()` to run does anything, across
        // fragments, and acts on the object wherever it is.
        says(
            &mut game,
            "take stone",
            &["Taken.", "Got it anyway.", "Second."],
        );
        assert_eq!(game.items[4], 255);
        // A handler can show an unmanaged object, which every room sets up,
        // and move an object into the room, which the room has set up.
        says(&mut game, "take pebble", &[]);
        assert_eq!(game.items[5], beach);
        let gull = game.objects[2];
        assert!(gull.drawn);
        assert_eq!((gull.x, gull.y), (30, 60));
        let crab = game.objects[3];
        assert!(crab.drawn);
        assert_eq!((crab.x, crab.y), (40, 60));
        // Moving an object into the room the player is in draws it, and
        // `default()` then drops it at `ego`'s feet.
        game.walk(east);
        assert!(game.objects[1].drawn);
        says(&mut game, "take lamp", &["Taken."]);
        assert!(!game.objects[1].drawn);
        says(&mut game, "take shell", &["Taken.", "Shell 2."]);
        game.walk(west);
        // The area's binding kept its value: handlers' locals come after it.
        assert_eq!(game.printed(), ["a is 7."]);
        says(&mut game, "drop lamp", &["Dropped."]);
        let (ego, lamp) = (game.objects[0], game.objects[1]);
        assert!(lamp.drawn);
        assert_eq!((lamp.x, lamp.y), (ego.x, ego.y));
        assert_eq!(game.items[3], beach);
    }

    /// The scan codes of F2, F6, F8 and F10.
    const F2: (u8, u8) = (0, 60);
    const F3: (u8, u8) = (0, 61);
    const F6: (u8, u8) = (0, 64);
    const F8: (u8, u8) = (0, 66);
    const F10: (u8, u8) = (0, 68);

    #[test]
    fn keys_run_their_handlers() {
        let text = "object ego { location = r; view = v; x = 80; y = 140; }
            view v { file = \"v.agv\"; }
            area a {
                var $n = 0;
                on key(F6) { $n += 1; print(\"a F6 $n\"); }
                on key(F10) { print(\"a F10\"); }
                room r {
                    east = s;
                    on key(F6) { let $m = $n * 2; print(\"r F6 $m\"); }
                    on key(F2) { print(\"r F2\"); }
                }
                room r { on key(F6) { print(\"r F6 again\"); } }
            }
            room s { west = r; on key(F2) { print(\"s F2\"); } }";
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        assert_eq!(game.printed(), Vec::<String>::new());
        // Each key the game handles is mapped once, after the standard
        // controls, to controllers 11 to 20.
        let mapped = [[0, 60, 12], [0, 64, 16], [0, 68, 20]];
        assert_eq!(game.keys[KEYS.len()..], mapped);
        // A key runs the areas' handlers, outermost first, then the
        // room's, each fragment's in order.
        let press = |game: &mut super::super::sim::Machine, keys: &[(u8, u8)]| {
            assert!(!game.press_keys(keys));
            game.printed()
        };
        assert_eq!(press(&mut game, &[F6]), ["a F6 1", "r F6 2", "r F6 again"]);
        assert_eq!(press(&mut game, &[F2]), ["r F2"]);
        assert_eq!(press(&mut game, &[F10]), ["a F10"]);
        assert_eq!(press(&mut game, &[F8]), Vec::<String>::new());
        // Keys pressed together run in ascending order.
        assert_eq!(
            press(&mut game, &[F6, F2]),
            ["r F2", "a F6 2", "r F6 4", "r F6 again"]
        );
        // Only the room the player is in, and its areas, handle a key.
        game.walk(2);
        game.printed();
        assert_eq!(press(&mut game, &[F6]), Vec::<String>::new());
        assert_eq!(press(&mut game, &[F2]), ["s F2"]);
        assert_eq!(press(&mut game, &[F10]), Vec::<String>::new());
        // Entering the area again initializes its bindings again.
        game.walk(4);
        game.printed();
        assert_eq!(press(&mut game, &[F6]), ["a F6 1", "r F6 2", "r F6 again"]);
        // Restoring runs no handler, and the keys work as before, with the
        // values saved.
        let saved = game.save();
        assert_eq!(press(&mut game, &[F6]), ["a F6 2", "r F6 4", "r F6 again"]);
        game.restore(&saved);
        assert_eq!(game.printed(), Vec::<String>::new());
        assert_eq!(press(&mut game, &[F6]), ["a F6 2", "r F6 4", "r F6 again"]);
        // Restarting keeps the key map, and maps nothing again.
        game.restart();
        game.printed();
        assert_eq!(game.keys[KEYS.len()..], mapped);
        assert_eq!(press(&mut game, &[F6]), ["a F6 1", "r F6 2", "r F6 again"]);
    }

    #[test]
    fn keys_move_ego() {
        let text = "object ego { location = r; view = v; x = 80; y = 140; }
            view v { file = \"v.agv\"; }
            area a {
                var $n = 0;
                on exit { print(\"exit a $n\"); }
                on key(F2) { $n += 1; ego.move_to(s); print(\"never\"); }
                room r {
                    east = s;
                    on enter { print(\"r\"); }
                    on key(F2) { print(\"never r\"); }
                    on key(F6) { ego.move_to(t); }
                }
                room t { on enter { print(\"t $n\"); } }
            }
            room s {
                on enter { print(\"s\"); }
                on key(F2) { ego.move_to(r); }
                on key(F3) { ego.move_to(s, 30, 120); }
            }";
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        assert_eq!(game.printed(), ["r"]);
        let at = |game: &super::super::sim::Machine| (game.objects[0].x, game.objects[0].y);
        let moved = |game: &mut super::super::sim::Machine, keys: &[(u8, u8)]| {
            assert!(game.press_keys(keys));
            game.settle();
            game.printed()
        };
        // Leaving the area runs its `on exit`, and nothing after the move
        // runs: not the rest of the handler, nor the room's. `ego` keeps
        // its position.
        assert_eq!(moved(&mut game, &[F2]), ["exit a 1", "s"]);
        assert_eq!((game.room(), at(&game)), (3, (80, 140)));
        // Moving to the room the player is in is a new visit, here to a
        // position, which is used once.
        assert_eq!(moved(&mut game, &[F3]), ["s"]);
        assert_eq!((game.room(), at(&game)), (3, (30, 120)));
        assert!(!game.flags[usize::from(ARRIVAL_FLAG)]);
        // Entering the area again initializes its bindings again, and `ego`
        // keeps the position it was given.
        assert_eq!(moved(&mut game, &[F2]), ["r"]);
        assert_eq!((game.room(), at(&game)), (1, (30, 120)));
        // Within the area, no area handler runs.
        assert_eq!(moved(&mut game, &[F6]), ["t 0"]);
        // Saving, restoring and restarting.
        let saved = game.save();
        game.restart();
        assert_eq!(game.printed(), ["r"]);
        assert_eq!((game.room(), at(&game)), (1, (80, 140)));
        game.restore(&saved);
        assert_eq!((game.room(), at(&game)), (2, (30, 120)));
        // An exit still puts `ego` at the opposite edge.
        assert_eq!(moved(&mut game, &[F2]), ["exit a 1", "s"]);
        assert_eq!(moved(&mut game, &[F2]), ["r"]);
        game.walk(2);
        assert_eq!(game.printed(), ["exit a 0", "s"]);
        assert_eq!(at(&game), (0, 120));
        // A move does not, even if `ego` touched an edge without an exit
        // in the same cycle.
        assert_eq!(moved(&mut game, &[F3]), ["s"]);
        assert!(game.press_keys_at_edge(&[F2], 4));
        assert_eq!(game.printed(), ["r"]);
        assert_eq!((game.room(), at(&game)), (1, (30, 120)));
        // Of keys pressed together, the first to move `ego` ends the rest:
        // F2 moves it, and F3 does not move it again.
        assert_eq!(moved(&mut game, &[F2]), ["exit a 1", "s"]);
        assert_eq!(moved(&mut game, &[F2, F3]), ["r"]);
        assert_eq!((game.room(), at(&game)), (1, (30, 120)));
        // Going back and forth never fills the script buffer.
        for _ in 0..100 {
            moved(&mut game, &[F2]);
            moved(&mut game, &[F3]);
            moved(&mut game, &[F2]);
        }
        assert!(game.most_script <= 50);
    }

    #[test]
    fn commands_move_ego() {
        // `pearl`'s handlers move `ego` out of the nested areas, after
        // `default()` or before it, `shell`'s to the room it is in or back
        // into the areas, and `bell`'s, which is never taken, to its room.
        let text = "object ego { location = r; view = v; x = 80; y = 140; }
            view v { file = \"v.agv\"; }
            object pearl { name = \"a pearl\"; words = \"pearl\"; location = r;
                on take { default(); ego.move_to(s); print(\"never\"); }
                on drop { ego.move_to(t, 20, 100); default(); } }
            object shell { name = \"a shell\"; words = \"shell\"; location = s;
                on take { default(); ego.move_to(s); }
                on drop { if ego.has(pearl) { ego.move_to(r); } else { default(); } } }
            object bell { name = \"a bell\"; words = \"bell\"; location = s;
                on take { ego.move_to(s); } }
            area outer {
                var $n = 1;
                on exit { print(\"exit outer $n\"); }
                area inner {
                    on exit { $n += 1; print(\"exit inner\"); }
                    room r { on enter { print(\"r\"); } }
                }
                room t { on enter { print(\"t $n\"); } }
            }
            room s { on enter { print(\"s\"); } }";
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = super::super::sim::Machine::with_items(resources.logics, &resources.items)
            .with_words(&resources.words);
        game.settle();
        assert_eq!(game.printed(), ["r"]);
        let at = |game: &super::super::sim::Machine| (game.objects[0].x, game.objects[0].y);
        let typed = |game: &mut super::super::sim::Machine, line: &str| {
            let moved = game.type_line(line);
            assert!(moved, "{line}: {:?} in {}", game.printed(), game.room());
            game.settle();
            game.printed()
        };
        // Taking the pearl takes it, then leaves both areas, innermost
        // first, while `r` is shown; nothing after the move runs.
        assert_eq!(
            typed(&mut game, "take pearl"),
            ["Taken.", "exit inner", "exit outer 2", "s"]
        );
        assert_eq!((game.room(), at(&game)), (3, (80, 140)));
        assert!(!game.flags[usize::from(ARRIVAL_FLAG)]);
        assert_eq!(game.vars[usize::from(DESTINATION_VAR)], 0);
        // Taking the shell moves to the room the player is in, which is a
        // new visit.
        assert_eq!(typed(&mut game, "take shell"), ["Taken.", "s"]);
        // Dropping the shell while carrying the pearl goes back into both
        // areas, whose bindings start again.
        assert_eq!(typed(&mut game, "drop shell"), ["r"]);
        // Dropping the pearl leaves only the inner area, to a position,
        // before `default()` could run: the pearl is still carried.
        assert_eq!(typed(&mut game, "drop pearl"), ["exit inner", "t 2"]);
        assert_eq!((game.room(), at(&game)), (2, (20, 100)));
        assert!(!game.flags[usize::from(ARRIVAL_FLAG)]);
        assert_eq!(game.items[1], 255);
        game.restart();
        game.settle();
        assert_eq!(game.printed(), ["r"]);
        // Saving and restoring after a move.
        assert_eq!(
            typed(&mut game, "take pearl"),
            ["Taken.", "exit inner", "exit outer 2", "s"]
        );
        let saved = game.save();
        game.restart();
        game.settle();
        game.printed();
        game.restore(&saved);
        assert_eq!((game.room(), at(&game)), (3, (80, 140)));
        // Going back and forth never fills the script buffer.
        for _ in 0..100 {
            assert_eq!(typed(&mut game, "take bell"), ["s"]);
        }
        assert!(game.most_script <= 50);
    }

    #[test]
    fn places_ego_only_when_a_move_gives_a_position() {
        let game = |key: &str| {
            format!(
                "object ego {{ location = r; view = v; x = 80; y = 140; }}\n\
                 view v {{ file = \"v.agv\"; }} room r {{ on key(F2) {{ {key} }} }}"
            )
        };
        let files = [("v.agv", DOT.to_vec())];
        // The arrival position is tested on entry only in a game that may
        // give one.
        let test = [Instr::If(
            Cond::IsSet(ARRIVAL_FLAG),
            vec![
                Instr::Reset(ARRIVAL_FLAG),
                Instr::PositionV(EGO, ARRIVAL_X_VAR, ARRIVAL_Y_VAR),
            ],
        )];
        let logic = |key: &str| compile(&game(key), &files).unwrap().logics[1].clone();
        assert!(!contains(&logic("ego.move_to(r);"), &test));
        let placing = logic("ego.move_to(r, 10, 100);");
        assert!(contains(&placing, &test));
        // `v2` is cleared just before `new.room`, after the position.
        assert!(contains(
            &placing,
            &[
                Instr::AssignN(EGO_EDGE_VAR, 0),
                Instr::AssignN(ARRIVAL_X_VAR, 10),
                Instr::AssignN(ARRIVAL_Y_VAR, 100),
                Instr::Set(ARRIVAL_FLAG),
                Instr::NewRoom(1),
            ]
        ));
    }

    #[test]
    fn moves_count_their_exit_handlers_picture_changes() {
        // An area's `on exit` changes the picture 16 times, which a visit
        // to `r` can only afford if it never runs there.
        let changes = "picture = p; ".repeat(16);
        let game = |key: &str| {
            format!(
                "object ego {{ location = r; }} picture p {{ file = \"p.agp\"; }}\n\
                 area a {{ on exit {{ {changes} }} room r {{ {key} }} room t {{}} }}\n\
                 room s {{}}"
            )
        };
        let files = [("p.agp", BLACK_PICTURE.to_vec())];
        assert!(compile(&game("on key(F2) { ego.move_to(t); }"), &files).is_ok());
        let errors = compile(&game("on key(F2) { ego.move_to(s); }"), &files).unwrap_err();
        assert_eq!(
            errors[0].message,
            "room `r` may change its picture too many times for AGI"
        );
        // So do an object's handler's moves, from any room.
        let object = "object o { name = \"o\"; words = \"o\"; on take { ego.move_to(s); } }";
        let errors = compile(&format!("{object} {}", game("")), &files).unwrap_err();
        assert_eq!(
            errors[0].message,
            "room `r` may change its picture too many times for AGI"
        );
    }

    #[test]
    fn keys_show_and_move_objects() {
        // A room sets up the objects its keys' handlers show or move to it,
        // so that they can be drawn.
        let text = "object ego { location = r; view = v; x = 80; y = 140; }
            view v { file = \"v.agv\"; }
            unmanaged object crab { view = v; }
            object shell { view = v; location = s; x = 20; y = 100; }
            area a {
                on key(F2) { crab.show(10, 100); }
                room r { east = s; on key(F6) { shell.move_to(r, 30, 120); } }
            }
            room s { west = r; }";
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game = super::super::sim::Machine::with_items(resources.logics, &resources.items);
        game.settle();
        let (crab, shell) = (1, 2);
        assert!(!game.objects[crab].drawn && !game.objects[shell].drawn);
        assert!(!game.press_keys(&[F2]));
        assert!(game.objects[crab].drawn);
        assert!(!game.press_keys(&[F6]));
        let object = game.objects[shell];
        assert!(object.drawn);
        assert_eq!((object.x, object.y), (30, 120));
    }

    #[test]
    fn ego_arrival_positions() {
        // `walk` starts with a 1 by 1 cel, then a 10 by 60 one; `wide` is
        // 12 by 4, and given to `ego` only by an object's `on take`.
        let mut walk = vec![
            1, 1, 1, 0, 0, 7, 0, 2, 5, 0, 10, 0, 1, 1, 0, 0x41, 0, 10, 60, 0,
        ];
        walk.extend([0x41, 0].repeat(60));
        assert_eq!(view::validate(&walk), Ok(()));
        let files = [("walk.agv", walk), ("wide.agv", cel_view(12, 4))];
        let game = |moves: &str, wide: bool| {
            format!(
                "object ego {{ location = r; view = walk; x = 80; y = 140; }}\n\
                 view walk {{ file = \"walk.agv\"; }} view wide {{ file = \"wide.agv\"; }}\n\
                 object pearl {{ name = \"a pearl\"; words = \"pearl\"; on take {{ {} }} }}\n\
                 room r {{ on key(F2) {{ {moves} }} }}",
                if wide { "ego.set_view(wide);" } else { "" }
            )
        };
        let errors = |text: &str| -> Vec<(String, Option<String>, Vec<String>)> {
            match compile(text, &files) {
                Ok(_) => Vec::new(),
                Err(errors) => errors
                    .into_iter()
                    .map(|e| {
                        (
                            e.message,
                            e.label,
                            e.notes.into_iter().map(|n| n.message).collect(),
                        )
                    })
                    .collect(),
            }
        };
        // Cel 0 fits at column 155, but cel 1 does not, and nor does it
        // fit at row 50.
        assert_eq!(
            errors(&game("ego.move_to(r, 155, 50);", false)),
            [
                (
                    "the column given to `ego.move_to` is out of range for AGI".to_string(),
                    Some("must be from 0 to 150".to_string()),
                    vec![
                        "on AGI, it is the column of `ego`'s left edge, and the screen is 160 \
                         pixels wide"
                            .to_string(),
                        "`ego` keeps its loop and cel when it moves, and may arrive with any \
                         view it can have: cel 1 of loop 0 of view `walk` is 10 pixels wide"
                            .to_string(),
                    ]
                ),
                (
                    "the row given to `ego.move_to` is out of range for AGI".to_string(),
                    Some("must be from 59 to 167".to_string()),
                    vec![
                        "on AGI, it is the row of `ego`'s bottom edge, and the screen is 168 \
                         pixels high"
                            .to_string(),
                        "`ego` keeps its loop and cel when it moves, and may arrive with any \
                         view it can have: cel 1 of loop 0 of view `walk` is 60 pixels high"
                            .to_string(),
                    ]
                ),
            ]
        );
        // The limits, which a view given anywhere narrows.
        assert!(errors(&game("ego.move_to(r, 150, 167);", false)).is_empty());
        let found = errors(&game("ego.move_to(r, 150, 59);", true));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.as_deref(), Some("must be from 0 to 148"));
        assert!(found[0].2[1].ends_with("cel 0 of loop 0 of view `wide` is 12 pixels wide"));
        // Above the horizon, for a short enough `ego`.
        let text = game("ego.move_to(r, 0, 36);", false).replace("view = walk", "view = wide");
        let text = text.replace("ego.set_view(wide)", "");
        let found = errors(&text);
        assert_eq!(found[0].1.as_deref(), Some("must be from 37 to 167"));
        assert_eq!(
            found[0].2[2],
            "the interpreter moves `ego` below the horizon, which is at row 36 when a room starts"
        );
        // A position worked out as the game runs is not supported.
        let found = errors(&game("var $x = 1; ego.move_to(r, $x, 100);", false));
        assert_eq!(
            found[0].0,
            "the position given to `ego.move_to` must be known when the game is compiled"
        );
    }

    #[test]
    fn views_given_by_keys_fill_the_script_buffer() {
        // As in `views_ego_is_given_fill_the_script_buffer`: a room's
        // logic and black picture, and 46 views given by its keys, fill
        // the buffer.
        let calls: String = (0..46).map(|n| format!("ego.set_view(v{n}); ")).collect();
        let game = |more: &str| {
            let mut text =
                String::from("object ego { location = r; view = v0; x = 80; y = 140; }\n");
            for n in 0..47 {
                text += &format!("view v{n} {{ file = \"v.agv\"; }}\n");
            }
            text + &format!("area a {{ room r {{ on key(F6) {{ {calls} }} }} {more} }}")
        };
        let files = [("v.agv", DOT.to_vec())];
        let resources = compile(&game(""), &files).unwrap();
        let mut machine = super::super::sim::Machine::new(resources.logics);
        machine.settle();
        assert!(!machine.press_keys(&[F6]));
        assert_eq!(machine.most_script, SCRIPT_SIZE);
        // One more, given by the area's key, does not fit.
        let errors = compile(&game("on key(F8) { ego.set_view(v46); }"), &files).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["room `r` may load too many views for AGI"]);
    }

    #[test]
    fn key_errors() {
        let found = |text: &str| -> Vec<(String, String, Vec<String>)> {
            let errors = compile(text, &[("p.agp", vec![0xF0, 1, 0xFF])]).unwrap_err();
            errors
                .into_iter()
                .map(|error| {
                    let span = error.span.expect("a span");
                    let notes = error.notes.into_iter().map(|note| note.message).collect();
                    (error.message, text[span.start..span.end].to_string(), notes)
                })
                .collect()
        };
        // The standard controls' keys.
        let text = "object ego { location = r; }\n\
                    area a { on key(F5) {} room r { on key(F7) {} on key(F9) {} on key(F6) {} } }";
        let errors = found(text);
        let keys: Vec<_> = errors
            .iter()
            .map(|(message, at, _)| (message.as_str(), at.as_str()))
            .collect();
        assert_eq!(
            keys,
            [
                ("`F5` cannot be handled on AGI", "F5"),
                ("`F7` cannot be handled on AGI", "F7"),
                ("`F9` cannot be handled on AGI", "F9"),
            ]
        );
        assert_eq!(
            errors[0].2,
            [
                "F5 saves the game: the standard controls use F5, F7 and F9",
                "on AGI, a game can handle F1 to F4, F6, F8 and F10",
            ]
        );
        // Picture changes, reported once for an area in two rooms.
        let text = "object ego { location = r; }\npicture p { file = \"p.agp\"; }\n\
                    area a { on key(F6) { if true { picture = p; } } room r {} room s {} }\n\
                    room t { on key(F2) { { picture = p; } } on enter { picture = p; } }";
        let errors = compile(text, &[("p.agp", vec![0xF0, 1, 0xFF])]).unwrap_err();
        let starts: Vec<_> = errors
            .iter()
            .map(|error| (error.message.as_str(), error.span.expect("a span").start))
            .collect();
        let message = "`on key` cannot change the picture on AGI";
        let first = text.find("picture = p; } } room r").unwrap();
        let second = text.find("picture = p; } } on enter").unwrap();
        assert_eq!(starts, [(message, first), (message, second)]);
    }

    #[test]
    fn object_handlers_cannot_change_the_picture() {
        let text = "object ego { location = r; }\n\
                    picture p { file = \"p.agp\"; }\n\
                    object shell { name = \"a shell\"; words = \"shell\"; location = r;\n\
                        on take { picture = p; } }\n\
                    room r { picture = p; }";
        let errors = compile(text, &[("p.agp", vec![0xF0, 1, 0xFF])]).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|error| error.message.as_str()).collect();
        assert_eq!(
            messages,
            ["an object's handler for a command cannot change the picture on AGI"]
        );
    }

    /// A game whose room `r` declares `room`, and whose portable object
    /// `shell` has the handlers `handlers`.
    fn handler_game(room: &str, handlers: &str) -> String {
        format!(
            "object ego {{ location = r; }}\n\
             object shell {{ name = \"a shell\"; words = \"shell\"; location = r; {handlers} }}\n\
             room r {{ {room} }}"
        )
    }

    #[test]
    fn object_handlers_use_storage_after_every_room() {
        // A handler's locals come after the bindings of the room with the
        // most, wherever the player is: 218 variables are free in all.
        let ints =
            |count: usize| -> String { (0..count).map(|i| format!("var $v{i} = 1;")).collect() };
        let handler = "on take { var $k = 2; default(); }";
        assert!(compile(&handler_game(&ints(217), handler), &[]).is_ok());
        assert!(compile(&handler_game(&ints(218), ""), &[]).is_ok());
        let errors = compile(&handler_game(&ints(218), handler), &[]).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|error| error.message.as_str()).collect();
        assert_eq!(messages, ["not enough AGI variables for this integer"]);
        // With more than one `default()`, a flag records that one has run:
        // 221 flags are free in all.
        let bools =
            |count: usize| -> String { (0..count).map(|i| format!("var $b{i} = true;")).collect() };
        let twice = "on take { default(); default(); }";
        assert!(compile(&handler_game(&bools(220), twice), &[]).is_ok());
        assert!(compile(&handler_game(&bools(221), "on take { default(); }"), &[]).is_ok());
        let errors = compile(&handler_game(&bools(221), twice), &[]).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|error| error.message.as_str()).collect();
        assert_eq!(
            messages,
            ["not enough AGI flags to run `default()` only once"]
        );
    }

    #[test]
    fn object_handler_messages_and_size_are_limited() {
        // Logic 0 holds the built-in commands' 8 responses and the handlers'
        // messages: at most 255 in all.
        let prints =
            |count: usize| -> String { (0..count).map(|i| format!("print(\"{i}\");")).collect() };
        let game = |count| handler_game("", &format!("on take {{ {} }}", prints(count)));
        assert!(compile(&game(247), &[]).is_ok());
        let errors = compile(&game(248), &[]).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|error| error.message.as_str()).collect();
        assert_eq!(
            messages,
            ["too many different messages in what commands run for AGI"]
        );
        // Each `print` of the same message is 2 bytes of code.
        let errors = compile(
            &handler_game(
                "",
                &format!("on drop {{ {} }}", "print(\"x\");".repeat(33_000)),
            ),
            &[],
        )
        .unwrap_err();
        let messages: Vec<_> = errors.iter().map(|error| error.message.as_str()).collect();
        assert_eq!(messages, ["the main logic is too large for AGI"]);
    }

    #[test]
    fn object_handlers_across_visits_saves_and_restarts() {
        use super::super::sim::Machine;
        let text = "object ego { location = beach; view = v; x = 70; y = 100; }\n\
            view v { file = \"v.agv\"; }\n\
            var $thrown = 0;\n\
            object shell { name = \"a shell\"; words = \"shell\"; view = v; location = beach;\n\
                x = 30; y = 60;\n\
                on drop { shell.move_to(cove, 50, 70); $thrown += 1; print(\"Thrown $thrown.\"); } }\n\
            room beach { east = cove; }\n\
            room cove { west = beach; }";
        let (east, west) = (2, 4);
        let (beach, cove) = (1, 2);
        let resources = compile(text, &[("v.agv", DOT.to_vec())]).unwrap();
        let mut game =
            Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
        game.settle();
        let says = |game: &mut Machine, line: &str, expected: &[&str]| {
            assert!(!game.type_line(line), "{line}");
            assert_eq!(game.printed(), expected, "{line}");
        };
        says(&mut game, "take shell", &["Taken."]);
        says(&mut game, "drop shell", &["Thrown 1."]);
        // Moved to another room, it is not drawn here, and is there on the
        // next visit, where it can be taken and thrown again.
        assert_eq!(game.items[1], cove);
        assert!(!game.objects[1].drawn);
        game.walk(east);
        let shell = game.objects[1];
        assert!(shell.drawn);
        assert_eq!((shell.x, shell.y), (50, 70));
        says(&mut game, "take shell", &["Taken."]);
        game.walk(west);
        game.walk(east);
        assert!(!game.objects[1].drawn);
        // Thrown into the room the player is in, it is drawn at once.
        says(&mut game, "drop shell", &["Thrown 2."]);
        assert!(game.objects[1].drawn);
        let saved = game.save();
        // Restarting undoes the handlers' effects; restoring brings them
        // back.
        game.restart();
        assert_eq!(game.items[1], beach);
        says(&mut game, "take shell", &["Taken."]);
        says(&mut game, "drop shell", &["Thrown 1."]);
        game.restore(&saved);
        assert_eq!(game.items[1], cove);
        assert!(game.objects[1].drawn);
        says(&mut game, "take shell", &["Taken."]);
        says(&mut game, "drop shell", &["Thrown 3."]);
    }

    #[test]
    fn builds_are_deterministic() {
        // Hash maps in the compiler are seeded differently each time, so
        // compiling twice in one process would show any order they leak.
        let files = [("v.agv", DOT.to_vec())];
        let first = compile(HANDLERS, &files).unwrap();
        for _ in 0..8 {
            assert_eq!(compile(HANDLERS, &files).unwrap(), first);
        }
        let first = compile(COMMANDS, &files).unwrap();
        assert_eq!(compile(COMMANDS, &files).unwrap(), first);
    }

    #[test]
    fn games_without_commands_have_no_input() {
        use super::super::sim::Machine;
        // No object has a `name` or `words`.
        let text = "object ego { location = r; }\nobject rock { location = r; }\nroom r {}";
        let resources = compile(text, &[]).unwrap();
        let mut game = Machine::with_items(resources.logics, &resources.items);
        game.settle();
        assert!(!game.input);
        assert!(resources.words.is_empty());
    }

    #[test]
    fn managed_objects_are_inventory_items() {
        // Rooms are numbered in the order of the area tree, so `s`, in the
        // area, is logic 2 and `t` logic 3.
        let text = "object ego { location = r; }\n\
                    room r {} area a { room s {} } room t {} area a { }\n\
                    object rock { location = t; }\n\
                    object shell { name = \"a seashell\"; location = s; }\n\
                    object candle { name = \"a stub of candle\"; location = ego; }\n\
                    object ghost { name = \"a ghost\"; }";
        let resources = compile(text, &[]).unwrap();
        assert_eq!(
            resources.items,
            [
                (Vec::new(), 3),
                (b"a seashell".to_vec(), 2),
                (b"a stub of candle".to_vec(), 255),
                (b"a ghost".to_vec(), 0),
            ]
        );
        // A game without managed objects has only the placeholder item.
        let resources = compile("object ego { location = r; } room r {}", &[]).unwrap();
        assert!(resources.items.is_empty());
    }

    /// A game that moves objects as the player walks between the beach
    /// and the cove, and reports where they are on each entry.
    const LOCATIONS: &str = "object ego { location = beach; }\n\
        object shell { name = \"a shell\"; location = cove; }\n\
        object candle { name = \"a candle\"; location = ego; }\n\
        object rock { location = beach; }\n\
        object ghost {}\n\
        var $had_candle = ego.has(candle);\n\
        let $shell_away = !shell.is_in(beach);\n\
        var $visits = 0;\n\
        room beach {\n\
            east = cove;\n\
            on draw { if $visits == 1 { ghost.move_to(beach); } }\n\
            on enter {\n\
                $visits += 1;\n\
                print(\"Visit $visits: had candle $had_candle, shell away $shell_away.\");\n\
                if ego.has(candle) { print(\"Carrying the candle.\"); }\n\
                if shell.is_in(ego) || shell.is_in(beach) { print(\"The shell is near.\"); }\n\
                if rock.is_in(beach) && !ghost.is_in(beach) { print(\"Only the rock.\"); }\n\
                else if ghost.is_in(beach) { print(\"A ghost!\"); }\n\
                var $gone = ghost.is_nowhere();\n\
                if $gone { print(\"No ghost.\"); }\n\
                if $visits == 2 { candle.remove(); ghost.remove(); }\n\
            }\n\
        }\n\
        room cove {\n\
            west = beach;\n\
            on enter { shell.move_to(ego); rock.move_to(cove); }\n\
        }";

    #[test]
    fn objects_move_and_are_tested_where_they_are() {
        use super::super::sim::Machine;
        let (east, west) = (2, 4);
        let resources = compile(LOCATIONS, &[]).unwrap();
        // shell, candle, rock and ghost: the beach is logic 1, the cove 2.
        assert_eq!(
            resources
                .items
                .iter()
                .map(|&(_, room)| room)
                .collect::<Vec<_>>(),
            [2, 255, 1, 0]
        );
        let mut game = Machine::with_items(resources.logics, &resources.items);
        game.settle();
        // Every object is where it starts before the global initializers
        // run.
        assert_eq!(
            game.printed(),
            [
                "Visit 1: had candle true, shell away true.",
                "Carrying the candle.",
                "Only the rock.",
                "No ghost.",
            ]
        );
        assert_eq!(game.items, [0, 2, 255, 1, 0]);
        // The cove takes the shell and the rock; `on draw` brings the ghost
        // to the beach before it is shown, which `on enter` sees.
        game.walk(east);
        assert_eq!(game.printed(), Vec::<String>::new());
        assert_eq!(game.items, [0, 255, 255, 2, 0]);
        game.walk(west);
        assert_eq!(
            game.printed(),
            [
                "Visit 2: had candle true, shell away true.",
                "Carrying the candle.",
                "The shell is near.",
                "A ghost!",
            ]
        );
        assert_eq!(game.items, [0, 255, 0, 2, 0]);
        let saved = game.save();

        // Restarting returns every object to where it starts.
        game.take();
        game.restart();
        assert_eq!(game.items, [0, 2, 255, 1, 0]);
        assert_eq!(
            game.printed()[0],
            "Visit 1: had candle true, shell away true."
        );

        // Restoring brings back where they were, without running a
        // handler.
        game.restore(&saved);
        assert_eq!(game.items, [0, 255, 0, 2, 0]);
        assert_eq!(game.printed(), Vec::<String>::new());
        game.walk(east);
        game.walk(west);
        assert_eq!(
            game.printed(),
            [
                "Visit 3: had candle true, shell away true.",
                "The shell is near.",
                "No ghost.",
            ]
        );
    }

    #[test]
    fn moves_and_queries_generate_item_commands() {
        let text = "object ego { location = r; }\n\
                    object key { name = \"a key\"; }\n\
                    room r { on enter {\n\
                        key.move_to(ego); key.move_to(s); key.remove();\n\
                        if ego.has(key) { quit(); }\n\
                        if key.is_in(s) { quit(); }\n\
                    } }\n\
                    room s {}";
        let resources = compile(text, &[]).unwrap();
        let (code, _) = decode(&resources.logics[1]);
        // Temporaries follow the logic's bindings, from v32.
        let tail = [
            0x5C, 1, // get(i1)
            0x03, 32, 2, 0x5F, 1, 32, // put(i1, v32), with v32 = 2
            0x5E, 1, // drop(i1)
            0xFF, 0x09, 1, 0xFF, 2, 0, 0x86, 1, // if (has(i1)) quit(1)
            0x03, 32, 2, 0xFF, 0x0A, 1, 32, 0xFF, 2, 0, 0x86, 1, // obj.in.room(i1, v32)
            0x00,
        ];
        assert!(code.ends_with(&tail), "{code:?}");
    }

    #[test]
    fn inventory_name_errors() {
        let explained = |name: &str| -> Vec<(String, String)> {
            let text = format!(
                "object ego {{ location = r; }} room r {{}} object key {{ name = \"{name}\"; }}"
            );
            compile(&text, &[])
                .unwrap_err()
                .into_iter()
                .map(|d| {
                    let span = d.span.unwrap();
                    (d.message, text[span.start..span.end].to_string())
                })
                .collect()
        };
        let one = |message: &str, at: &str| vec![(message.to_string(), at.to_string())];
        assert_eq!(
            explained("a clé"),
            one("character U+00E9 cannot be used in an inventory name", "é")
        );
        assert_eq!(
            explained("100% key"),
            one("`%` cannot be used in an AGI 2 inventory name", "%")
        );
        assert_eq!(
            explained(""),
            one("an inventory name cannot be empty", "\"\"")
        );
        assert_eq!(
            explained("   "),
            one("an inventory name cannot be only spaces", "\"   \"")
        );
        let long = "a very long old key";
        assert_eq!(
            explained(long),
            one(
                "this inventory name is 19 characters long, which is too long for AGI",
                &format!("\"{long}\"")
            )
        );
        // Eighteen characters fit, and every printable character but `%`.
        let text = "object ego { location = r; } room r {}\n\
                    object a { name = \"a long rusty key!~\"; }\n\
                    object b { name = \" !#&'()*+,-./0123\"; }";
        assert!(compile(text, &[]).is_ok());
    }

    #[test]
    fn item_limits() {
        let game = |rooms: usize, objects: &str| {
            let mut text = String::from("object ego { location = r0; }\n");
            for i in 0..rooms {
                text += &format!("room r{i} {{}}\n");
            }
            text + objects
        };
        let error = |text: &str| {
            let errors = compile(text, &[]).unwrap_err();
            assert_eq!(errors.len(), 1, "{errors:?}");
            let span = errors[0].span.unwrap();
            (
                errors[0].message.clone(),
                text[span.start..span.end].to_string(),
            )
        };
        // 255 rooms are allowed without managed objects, and 254 with them.
        assert!(compile(&game(255, ""), &[]).is_ok());
        assert!(compile(&game(254, "object o {}"), &[]).is_ok());
        assert_eq!(
            error(&game(255, "object o {}")),
            (
                "too many rooms for AGI in a game with managed objects".to_string(),
                "r254".to_string()
            )
        );
        // 255 managed objects are allowed.
        let objects = |n: usize| {
            (0..n)
                .map(|i| format!("object o{i} {{}}\n"))
                .collect::<String>()
        };
        assert!(compile(&game(1, &objects(255)), &[]).is_ok());
        assert_eq!(
            error(&game(1, &objects(256))),
            (
                "too many managed objects for AGI".to_string(),
                "o255".to_string()
            )
        );
        // 44 portable objects are allowed, among others that are not.
        let portable = |n: usize| {
            (0..n)
                .map(|i| {
                    format!(
                        "object o{i} {{}} object p{i} {{}} object p{i} {{ name = \"p{i}\"; }}\n"
                    )
                })
                .collect::<String>()
        };
        assert!(compile(&game(1, &portable(44)), &[]).is_ok());
        assert_eq!(
            error(&game(1, &portable(45))),
            (
                "too many portable objects for AGI".to_string(),
                // At the `name`, in the object's second fragment.
                "\"p44\"".to_string()
            )
        );
    }

    #[test]
    fn too_many_objects() {
        let objects: String = (0..16)
            .map(|i| format!("unmanaged object o{i} {{ view = v; }}\n"))
            .collect();
        let text = format!(
            "object ego {{ location = r; }}\nview v {{ file = \"v.agv\"; }}\n{objects}room r {{ }}"
        );
        let errors = compile(&text, &[("v.agv", DOT.to_vec())]).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "too many objects for AGI");
        let span = errors[0].span.unwrap();
        assert_eq!(&text[span.start..span.end], "o15");
        assert_eq!(
            errors[0].notes[1].message,
            "this is a limit of the AGI backend, not of the language"
        );
        // Managed objects with a view count too, in declaration order with
        // the unmanaged ones; those without a view do not.
        let objects: String = (0..15)
            .map(|i| {
                if i % 2 == 0 {
                    format!("object m{i} {{ view = v; }}\nobject n{i} {{}}\n")
                } else {
                    format!("unmanaged object o{i} {{ view = v; }}\n")
                }
            })
            .collect();
        let mixed = format!(
            "object ego {{ location = r; }}\nview v {{ file = \"v.agv\"; }}\n{objects}room r {{ }}"
        );
        assert!(compile(&mixed, &[("v.agv", DOT.to_vec())]).is_ok());
        let mixed = mixed.replace("room r", "object last { view = v; }\nroom r");
        let errors = compile(&mixed, &[("v.agv", DOT.to_vec())]).unwrap_err();
        assert_eq!(errors[0].message, "too many objects for AGI");
        let span = errors[0].span.unwrap();
        assert_eq!(&mixed[span.start..span.end], "last");
        // Fifteen fit.
        let fifteen = text.replace("unmanaged object o15 { view = v; }\n", "");
        assert!(compile(&fifteen, &[("v.agv", DOT.to_vec())]).is_ok());
    }

    #[test]
    fn hello_world() {
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("hello", vec![print("Hello, World!", 0), quit()])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let logics = lowered(&game).unwrap().logics;
        assert_eq!(logics.len(), 2);

        let (main, messages) = decode(&logics[0]);
        assert_eq!(
            main,
            [
                // A new game sets normal speed, binds Alt+Z, F5, F7 and F9
                // to controllers 1 to 4, and enters room 1.
                0xFF, 0xFD, 0x07, 200, 0xFF, 30, 0, //
                0x0C, 200, 0x03, 10, 2, //
                // Not after a restart, which keeps the key map.
                0xFF, 0xFD, 0x07, 6, 0xFF, 16, 0, //
                0x79, 0, 0x2C, 1, 0x79, 0, 0x3F, 2, 0x79, 0, 0x41, 3, 0x79, 0, 0x43, 4, //
                0x12, 1, //
                // Alt+Z quits, asking first.
                0xFF, 0x0C, 1, 0xFF, 2, 0, 0x86, 0, //
                // F5 saves, F7 restores and F9 restarts.
                0xFF, 0x0C, 2, 0xFF, 1, 0, 0x7D, //
                0xFF, 0x0C, 3, 0xFF, 1, 0, 0x7E, //
                0xFF, 0x0C, 4, 0xFF, 1, 0, 0x80, //
                0x17, 0, 0x00,
            ]
        );
        assert!(messages.is_empty());

        let (code, messages) = decode(&logics[1]);
        assert_eq!(code, [0xFF, 0x07, 5, 0xFF, 4, 0, 0x65, 1, 0x86, 1, 0x00]);
        assert_eq!(messages, [b"Hello, World!"]);
    }

    fn picture(name: &str, used: bool) -> Resource {
        Resource {
            name: name.to_string(),
            path: format!("{name}.agp"),
            path_span: Span::new(0, 0),
            data: vec![0xF0, name.len() as u8, 0xFF],
            frames: None,
            walk_from: 0,
            used,
        }
    }

    #[test]
    fn only_used_views_are_packaged() {
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![])],
            pictures: Vec::new(),
            views: vec![view(b"unused", false), view(DOT, true)],
            start_room: 0,
            ego_view: Some(1),
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: at(0, 37),
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        assert_eq!(lowered(&game).unwrap().views, [DOT]);
    }

    #[test]
    fn ego_is_drawn_at_its_starting_position() {
        let mut beach = room("beach", vec![print("Hi", 0)]);
        beach.picture = Some(0);
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("plain", vec![]), beach],
            pictures: vec![picture("p", true)],
            views: vec![view(DOT, true)],
            start_room: 1,
            ego_view: Some(0),
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: at(80, 140),
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let logics = lowered(&game).unwrap().logics;
        let (main, _) = decode(&logics[0]);
        assert_eq!(
            &main[..41],
            [
                0xFF, 0xFD, 0x07, 200, 0xFF, 32, 0, //
                0x0C, 200, 0x03, 10, 2, //
                // Not after a restart, which keeps the key map.
                0xFF, 0xFD, 0x07, 6, 0xFF, 16, 0, //
                0x79, 0, 0x2C, 1, 0x79, 0, 0x3F, 2, 0x79, 0, 0x41, 3, 0x79, 0, 0x43, 4, //
                0x0C, 201, 0x12, 2, //
                0xFF, 0x0C,
            ]
        );
        // After the room's logic, ego is shown standing while it is still.
        assert_eq!(
            &main[68..],
            [
                0x17, 0, // call.v(v0)
                0x27, 0, 201, 202, // get.posn(o0, v201, v202)
                0x0D, 202, // reset(f202)
                0xFF, 0x01, 6, 0, 0xFF, 2, 0, 0x0C, 202, // no direction
                0xFF, 0x02, 201, 203, 0x02, 202, 204, 0x02, 6, 205, 0xFF, 2, 0, 0x0C,
                202, // unchanged since last cycle
                0xFF, 0x07, 202, 0xFF, 5, 0, 0x46, 0, 0x2F, 0, 0, // stop, cel 0
                0xFF, 0xFD, 0x07, 202, 0xFF, 2, 0, 0x47, 0, // otherwise start
                0x04, 203, 201, 0x04, 204, 202, 0x04, 205, 6, // remember
                0x00,
            ]
        );
        let ego = [
            0x21, 0, 0x1E, 0, 0x29, 0, 0, //
            0xFF, 0x07, 201, 0xFF, 6, 0, 0x0D, 201, 0x25, 0, 80, 140, //
            0x23, 0,
        ];
        // Without a picture, in a game with pictures, ego is drawn on the
        // black picture, number 1.
        let (code, _) = decode(&logics[1]);
        assert_eq!(&code[..6], [0xFF, 0x07, 5, 0xFF, 31, 0]);
        assert_eq!(
            &code[6..15],
            [0x03, 200, 1, 0x18, 200, 0x19, 200, 0x1B, 200]
        );
        assert_eq!(&code[15..36], ego);
        assert_eq!(&code[36..], [0x1A, 0x00]);
        // With one, it is drawn after the picture, which is then shown, and
        // before `on enter` runs.
        let (code, _) = decode(&logics[2]);
        assert_eq!(
            &code[6..17],
            [0x03, 200, 0, 0x18, 200, 0x19, 200, 0x1B, 200, 0x21, 0]
        );
        assert_eq!(&code[15..36], ego);
        assert_eq!(&code[36..], [0x1A, 0x65, 1, 0x00]);
    }

    /// `ego`'s position errors with a view whose first cel is `width` by
    /// `height` pixels, as (message, label) pairs.
    fn position_errors(
        width: u8,
        height: u8,
        x: impl ToString,
        y: impl ToString,
    ) -> Vec<(String, String)> {
        let data = cel_view(width, height);
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![])],
            pictures: Vec::new(),
            views: vec![view(&data, true)],
            start_room: 0,
            ego_view: Some(0),
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: at(x, y),
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        errors_and_labels(&game)
    }

    fn errors_and_labels(game: &Game) -> Vec<(String, String)> {
        match lowered(game) {
            Ok(_) => Vec::new(),
            Err(errors) => errors
                .into_iter()
                .map(|e| (e.message, e.label.unwrap_or_default()))
                .collect(),
        }
    }

    #[test]
    fn ego_must_start_on_the_screen_below_the_horizon() {
        // The limits of a 1 by 1 cel.
        assert!(position_errors(1, 1, 0, 37).is_empty());
        assert!(position_errors(1, 1, 159, 167).is_empty());
        assert_eq!(
            position_errors(1, 1, 160, 168),
            [
                (
                    "`x` is out of range for AGI".to_string(),
                    "must be from 0 to 159".to_string()
                ),
                (
                    "`y` is out of range for AGI".to_string(),
                    "must be from 37 to 167".to_string()
                ),
            ]
        );
        // A wide cel must not run off the right edge.
        assert!(position_errors(20, 1, 140, 100).is_empty());
        assert_eq!(
            position_errors(20, 1, 141, 100)[0].1,
            "must be from 0 to 140"
        );
        // A tall cel must not run off the top, even below the horizon.
        assert!(position_errors(1, 100, 0, 99).is_empty());
        assert_eq!(
            position_errors(1, 100, 0, 98)[0].1,
            "must be from 99 to 167"
        );
        // Literals too large for any integer type are out of range, not
        // substituted.
        for huge in [
            "18446744073709551615",
            "18446744073709551616",
            "999999999999999999999999999999",
        ] {
            assert_eq!(
                position_errors(1, 1, huge, 50),
                [(
                    "`x` is out of range for AGI".to_string(),
                    "must be from 0 to 159".to_string()
                )]
            );
            assert_eq!(
                position_errors(1, 1, 0, huge)[0].1,
                "must be from 37 to 167"
            );
        }
    }

    #[test]
    fn positions_without_a_view_must_be_on_the_screen() {
        let game = |x: &str, y: &str| Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: at(x, y),
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        // Without a view, only the screen's bounds apply: no horizon.
        assert!(errors_and_labels(&game("0", "0")).is_empty());
        assert!(errors_and_labels(&game("159", "167")).is_empty());
        assert_eq!(
            errors_and_labels(&game("160", "168")),
            [
                (
                    "`x` is out of range for AGI".to_string(),
                    "must be from 0 to 159".to_string()
                ),
                (
                    "`y` is out of range for AGI".to_string(),
                    "must be from 0 to 167".to_string()
                ),
            ]
        );
        assert_eq!(errors_and_labels(&game("999999", "999999")).len(), 2);
        let errors = lowered(&game("18446744073709551616", "5")).unwrap_err();
        assert_eq!(errors[0].span, Some(Span::new(1000, 1001)));
        assert_eq!(
            errors[0].notes.len(),
            1,
            "no cel to describe: {:?}",
            errors[0].notes
        );
        // Nothing is drawn.
        let logics = lowered(&game("80", "140")).unwrap().logics;
        let (code, _) = decode(&logics[1]);
        assert_eq!(code, [0xFF, 0x07, 5, 0xFF, 0, 0, 0x00]);

        // With an invalid view, whose error is reported when it is checked,
        // the screen's bounds are still checked, but not the cel's.
        let invalid = Game {
            views: vec![view(b"not a view", true)],
            ego_view: Some(0),
            ego_view_span: None,
            ego_views: Vec::new(),
            ..game("160", "10")
        };
        assert_eq!(
            errors_and_labels(&invalid),
            [(
                "`x` is out of range for AGI".to_string(),
                "must be from 0 to 159".to_string()
            )]
        );
    }

    #[test]
    fn position_notes() {
        let data = cel_view(12, 30);
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![])],
            pictures: Vec::new(),
            views: vec![view(&data, true)],
            start_room: 0,
            ego_view: Some(0),
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: at(10, 36),
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let errors = lowered(&game).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].span, Some(Span::new(1003, 1005)));
        let notes: Vec<&str> = errors[0].notes.iter().map(|n| n.message.as_str()).collect();
        assert_eq!(
            notes,
            [
                "on AGI, `y` is the row of `ego`'s bottom edge, and the screen is 168 pixels high",
                "`ego` is first drawn with cel 0 of loop 0 of its view, which is 12 by 30 pixels",
                "the interpreter moves `ego` below the horizon, which is at row 36 when a room \
                 starts",
            ]
        );
    }

    #[test]
    fn rooms_draw_their_pictures() {
        let mut beach = room("beach", vec![print("Hi", 0)]);
        beach.picture = Some(2);
        let mut cove = room("cove", vec![]);
        cove.picture = Some(0);
        let game = Game {
            areas: Vec::new(),
            rooms: vec![beach, room("plain", vec![]), cove],
            pictures: vec![
                picture("a", true),
                picture("unused", false),
                picture("ccc", true),
            ],
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let resources = lowered(&game).unwrap();
        // Used pictures are numbered from 0 in declaration order, then the
        // black picture for the room without one.
        assert_eq!(
            resources.pictures,
            [
                vec![0xF0, 1, 0xFF],
                vec![0xF0, 3, 0xFF],
                BLACK_PICTURE.to_vec()
            ]
        );

        let (code, _) = decode(&resources.logics[1]);
        assert_eq!(
            code,
            [
                0xFF, 0x07, 5, 0xFF, 12, 0, // if (isset(f5)) {
                0x03, 200, 1, // assignn(v200, 1);
                0x18, 200, 0x19, 200, 0x1B, 200, 0x1A, // load, draw, discard, show
                0x65, 1, // print(m1);
                0x00,
            ]
        );
        let (code, _) = decode(&resources.logics[3]);
        assert_eq!(&code[6..9], &[0x03, 200, 0]);
        // A room without a picture shows the black one, so as not to show
        // the last room's picture.
        let (code, _) = decode(&resources.logics[2]);
        assert_eq!(
            code,
            [
                0xFF, 0x07, 5, 0xFF, 10, 0, //
                0x03, 200, 2, 0x18, 200, 0x19, 200, 0x1B, 200, 0x1A, //
                0x00,
            ]
        );
    }

    #[test]
    fn games_without_pictures_or_ego_need_no_black_picture() {
        // As in M1: no picture commands at all.
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("a", vec![]), room("b", vec![])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let resources = lowered(&game).unwrap();
        assert!(resources.pictures.is_empty());
        let (code, _) = decode(&resources.logics[1]);
        assert_eq!(code, [0xFF, 0x07, 5, 0xFF, 0, 0, 0x00]);
        // Without a view for ego, logic 0 has nothing to animate.
        let (main, _) = decode(&resources.logics[0]);
        assert_eq!(&main[main.len() - 3..], [0x17, 0, 0x00]);
        // With ego, the black picture is drawn and shown, so that ego is
        // shown, and is not left behind in the picture buffer from the last
        // room.
        let game = Game {
            views: vec![view(DOT, true)],
            ego_view: Some(0),
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: at(80, 140),
            globals: Vec::new(),
            ..game
        };
        let resources = lowered(&game).unwrap();
        assert_eq!(resources.pictures, [BLACK_PICTURE]);
        let (code, _) = decode(&resources.logics[1]);
        assert_eq!(&code[..6], [0xFF, 0x07, 5, 0xFF, 31, 0]);
        assert_eq!(
            &code[6..15],
            [0x03, 200, 0, 0x18, 200, 0x19, 200, 0x1B, 200]
        );
        assert_eq!(&code[36..], [0x1A, 0x00]);
    }

    #[test]
    fn exits_go_to_their_rooms() {
        let mut beach = room("beach", vec![]);
        beach.exits = vec![exit(Direction::East, 1), exit(Direction::North, 0)];
        let mut cove = room("cove", vec![]);
        cove.exits = vec![exit(Direction::West, 0), exit(Direction::South, 1)];
        let game = Game {
            areas: Vec::new(),
            rooms: vec![beach, cove],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let logics = lowered(&game).unwrap().logics;
        // After the entry block, every cycle: if ego has just walked into
        // an edge with an exit, go to its room (logics are numbered from 1).
        let (code, _) = decode(&logics[1]);
        assert_eq!(
            code,
            [
                0xFF, 0x07, 5, 0xFF, 0, 0, //
                0xFF, 0x01, 2, 2, 0xFF, 2, 0, 0x12, 2, // east: right edge
                0xFF, 0x01, 2, 1, 0xFF, 2, 0, 0x12, 1, // north: top edge
                0x00,
            ]
        );
        let (code, _) = decode(&logics[2]);
        assert_eq!(
            &code[6..24],
            [
                0xFF, 0x01, 2, 4, 0xFF, 2, 0, 0x12, 1, // west: left edge
                0xFF, 0x01, 2, 3, 0xFF, 2, 0, 0x12, 2, // south: bottom edge
            ]
        );
    }

    #[test]
    fn rooms_are_numbered_from_one_in_order() {
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("a", vec![]), room("b", vec![]), room("c", vec![])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 2,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let logics = lowered(&game).unwrap().logics;
        assert_eq!(logics.len(), 4);
        let (main, _) = decode(&logics[0]);
        assert_eq!(&main[35..37], &[0x12, 3]);
    }

    #[test]
    fn messages_are_shared_within_a_room() {
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![print("a", 0), print("b", 0), print("a", 0)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let (code, messages) = decode(&lowered(&game).unwrap().logics[1]);
        assert_eq!(messages, [b"a", b"b"]);
        assert_eq!(&code[6..12], &[0x65, 1, 0x65, 2, 0x65, 1]);
    }

    #[test]
    fn backslashes_are_escaped() {
        assert_eq!(escape("a\\b\\"), b"a\\\\b\\\\");
        assert_eq!(escape("plain"), b"plain");
    }

    #[test]
    fn percent_is_rejected() {
        for (text, index) in [("%v42", 0), ("100%", 3), ("a %x b %", 2)] {
            let game = Game {
                areas: Vec::new(),
                rooms: vec![room("r", vec![print(text, 10)])],
                pictures: Vec::new(),
                views: Vec::new(),
                start_room: 0,
                ego_view: None,
                ego_view_span: None,
                ego_views: Vec::new(),
                ego_position: None,
                globals: Vec::new(),
                objects: Vec::new(),
                managed: Vec::new(),
                verbs: Vec::new(),
                added: Vec::new(),
                unattached: Vec::new(),
                given: Vec::new(),
            };
            let errors = lowered(&game).unwrap_err();
            assert_eq!(errors.len(), 1, "{text}");
            assert_eq!(errors[0].message, "`%` cannot be used in an AGI 2 message");
            assert_eq!(errors[0].span, Some(Span::new(11 + index, 12 + index)));
        }
        // Both problems are reported.
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![print("é%", 0)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        assert_eq!(lowered(&game).unwrap_err().len(), 2);
    }

    #[test]
    fn unsupported_characters_are_source_located() {
        // The literal "café…" starts at offset 10, so `é` is at 14.
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![print("café…", 10)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let errors = lowered(&game).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "character U+00E9 cannot be used in a message"
        );
        assert_eq!(errors[0].span, Some(Span::new(14, 16)));
        assert_eq!(
            errors[0].notes[1].message,
            "this message contains 1 more unsupported character"
        );

        for text in ["tab\there", "\u{7f}"] {
            let game = Game {
                areas: Vec::new(),
                rooms: vec![room("r", vec![print(text, 0)])],
                pictures: Vec::new(),
                views: Vec::new(),
                start_room: 0,
                ego_view: None,
                ego_view_span: None,
                ego_views: Vec::new(),
                ego_position: None,
                globals: Vec::new(),
                objects: Vec::new(),
                managed: Vec::new(),
                verbs: Vec::new(),
                added: Vec::new(),
                unattached: Vec::new(),
                given: Vec::new(),
            };
            assert!(lowered(&game).is_err(), "{text:?}");
        }
    }

    #[test]
    fn messages_are_limited_in_length() {
        let game = |text: &str| Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![print(text, 0)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        // Without spaces, as the formatter writes the most bytes for those.
        assert!(lowered(&game(&"x".repeat(MAX_MESSAGE_CHARS))).is_ok());
        let long = "x".repeat(MAX_MESSAGE_CHARS + 1);
        let errors = lowered(&game(&long)).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].message, "message too long for AGI 2");
        assert_eq!(errors[0].span, Some(Span::new(0, long.len() + 2)));
        assert_eq!(
            errors[0].notes[0].message,
            "this message shows 570 characters, and an AGI 2 message can show at most 569"
        );
        // The limit is on the characters shown, not the bytes stored: each
        // backslash is stored as two.
        let backslashes = "\\".repeat(MAX_MESSAGE_CHARS);
        let resources = lowered(&game(&backslashes)).unwrap();
        let (_, messages) = decode(&resources.logics[1]);
        assert_eq!(messages, [b"\\".repeat(2 * MAX_MESSAGE_CHARS)]);
        let errors = lowered(&game(&"\\".repeat(MAX_MESSAGE_CHARS + 1))).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].notes[0].message,
            "this message shows 570 characters, and an AGI 2 message can show at most 569"
        );
        // A message that generates no code is checked too.
        let source = format!(
            "object ego {{ location = r; }} room r {{ on enter {{ if false {{ print(\"{long}\"); }} }} }}"
        );
        let errors = compile(&source, &[]).unwrap_err();
        assert_eq!(
            errors
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>(),
            ["message too long for AGI 2"]
        );
    }

    #[test]
    fn printable_ascii_is_accepted() {
        let all: String = (' '..='~').filter(|&c| c != '%').collect();
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", vec![print(&all, 0)])],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        assert!(lowered(&game).is_ok());
    }

    #[test]
    fn inlined_area_handlers_are_limited_like_rooms() {
        // An area's handlers are generated into each room logic that can
        // run them, and an `on exit` into every exit that leaves the area,
        // so a room's logic can outgrow AGI's limits through them. That is
        // reported at the room, as for a room's own code.
        let body = "$a += 1; ".repeat(6000);
        let text = format!(
            "object ego {{ location = r; }}\n\
             area big {{ var $a = 0; on exit {{ {body} }} \
                 room r {{ north = s; south = s; east = s; west = s; }} }}\n\
             room s {{}}"
        );
        let errors = compile(&text, &[]).unwrap_err();
        let messages: Vec<&str> = errors
            .iter()
            .filter(|d| d.is_error())
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(messages, ["room `r` is too large for an AGI logic"]);
        // One copy fits.
        let text = text.replace("north = s; south = s; east = s; ", "");
        compile(&text, &[]).unwrap();

        // Messages are counted per logic, and reported at the message in
        // the area's handler that does not fit, in each room it overflows.
        let prints: String = (0..256).map(|i| format!("print(\"m{i}\"); ")).collect();
        let text = format!(
            "object ego {{ location = r; }}\n\
             area chatty {{ on enter {{ {prints} }} room r {{}} room q {{}} }}"
        );
        let errors = compile(&text, &[]).unwrap_err();
        assert_eq!(errors.len(), 2);
        for error in &errors {
            assert_eq!(
                error.message,
                "too many different messages in one room for AGI"
            );
            let span = error.span.unwrap();
            assert_eq!(&text[span.start..span.end], "\"m255\"");
        }
    }

    #[test]
    fn too_many_messages() {
        let prints = (0..256).map(|n| print(&n.to_string(), 0)).collect();
        let game = Game {
            areas: Vec::new(),
            rooms: vec![room("r", prints)],
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        let errors = lowered(&game).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "too many different messages in one room for AGI"
        );
    }

    #[test]
    fn too_many_rooms() {
        let game = Game {
            areas: Vec::new(),
            rooms: (0..256).map(|n| room(&format!("r{n}"), vec![])).collect(),
            pictures: Vec::new(),
            views: Vec::new(),
            start_room: 0,
            ego_view: None,
            ego_view_span: None,
            ego_views: Vec::new(),
            ego_position: None,
            globals: Vec::new(),
            objects: Vec::new(),
            managed: Vec::new(),
            verbs: Vec::new(),
            added: Vec::new(),
            unattached: Vec::new(),
            given: Vec::new(),
        };
        assert_eq!(
            lowered(&game).unwrap_err()[0].message,
            "too many rooms for AGI"
        );
    }

    /// What a game whose only room has `on enter` `handler` shows, with
    /// `globals` declared first, and the messages of its room's logic.
    fn run(globals: &str, handler: &str) -> (Vec<String>, Vec<Vec<u8>>) {
        let source = format!(
            "object ego {{ location = r; }} {globals} room r {{ on enter {{ {handler} }} }}"
        );
        let resources = compile(&source, &[]).unwrap_or_else(|errors| panic!("{errors:?}"));
        let (_, messages) = decode(&resources.logics[1]);
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        (game.printed(), messages)
    }

    fn errors(globals: &str, handler: &str) -> Vec<Diagnostic> {
        let source = format!(
            "object ego {{ location = r; }} {globals} room r {{ on enter {{ {handler} }} }}"
        );
        compile(&source, &[]).unwrap_err()
    }

    #[test]
    fn interpolations_show_values() {
        let (shown, messages) = run(
            "var $dollars = 10; let $five = 5; var $ready = true; let $no = false;",
            r#"let $rich = $dollars > 5;
               print("You have $dollars dollars, ${five}th, $ready, $no, $rich.");
               $dollars = 200;
               $ready = false;
               print("Now $dollars, $ready; still $rich.");"#,
        );
        assert_eq!(
            shown,
            [
                "You have 10 dollars, 5th, true, false, true.",
                // A `let` worked out at run time keeps its value.
                "Now 200, false; still true.",
            ]
        );
        // Known values are written into the message; others are the
        // interpreter's sequences, and booleans are shown through strings.
        assert!(messages.contains(&b"You have %v32 dollars, 5th, %s1, false, %s2.".to_vec()));
        assert!(messages.contains(&b"true".to_vec()));
        assert!(messages.contains(&b"false".to_vec()));
    }

    #[test]
    fn digits_and_bars_after_sequences_are_escaped() {
        let (shown, messages) = run(
            "var $foo = 7; let $bar = 5; var $ok = true;",
            r#"print("$foo$bar $foo|3 ${foo}5 $ok$bar $ok| $foo$foo $foo");"#,
        );
        assert_eq!(shown, ["75 7|3 75 true5 true| 77 7"]);
        assert!(messages.contains(&br"%v32\5 %v32\|3 %v32\5 %s1\5 %s1\| %v32%v32 %v32".to_vec()));
    }

    #[test]
    fn escapes_and_backslashes_are_shown() {
        let (shown, messages) = run(
            "var $n = 7;",
            r#"print("\$5, \\$n, $n\\, \\\\, \$n, end\\");"#,
        );
        assert_eq!(shown, [r"$5, \7, 7\, \\, $n, end\"]);
        assert_eq!(
            messages[0],
            br"$5, \\%v32, %v32\\, \\\\, $n, end\\".to_vec()
        );
    }

    #[test]
    fn booleans_share_a_string_by_binding() {
        // `$ready` is used three times, and once through a shadowing
        // binding that is a different binding.
        let (shown, _) = run(
            "var $ready = true;",
            r#"print("$ready ${ready} $ready"); { var $ready = false; print("$ready"); }"#,
        );
        assert_eq!(shown, ["true true true", "false"]);

        let flags: String = (0..12)
            .map(|i| format!("var $b{i} = {};", i % 2 == 0))
            .collect();
        let eleven: String = (0..11).map(|i| format!("$b{i} ")).collect();
        let (shown, _) = run(&flags, &format!("print(\"{eleven}$b0 $b10\");"));
        assert_eq!(
            shown,
            ["true false true false true false true false true false true true true"]
        );
        let twelve = format!("{eleven}$b11");
        let errors = errors(&flags, &format!("print(\"{twelve}\");"));
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].message,
            "too many different booleans in one AGI 2 message"
        );
    }

    #[test]
    fn interpolated_messages_are_limited_at_their_widest() {
        // Each unknown integer counts as 3 characters, and each unknown
        // boolean as 5; known values count as their text.
        let ints = |n: usize, pad: usize| format!("{}{}", "$n".repeat(n), ".".repeat(pad));
        let globals = "var $n = 1; var $b = true; let $k = 200;";
        assert!(compile_ok(
            globals,
            &format!("print(\"{}\");", ints(189, 2))
        ));
        let errors = errors(globals, &format!("print(\"{}\");", ints(189, 3)));
        assert_eq!(errors[0].message, "message too long for AGI 2");
        assert_eq!(
            errors[0].notes[0].message,
            "this message shows at most 570 characters, and an AGI 2 message can show at most 569"
        );
        assert!(compile_ok(
            globals,
            &format!("print(\"$b{}\");", ".".repeat(564))
        ));
        assert!(!compile_ok(
            globals,
            &format!("print(\"$b{}\");", ".".repeat(565))
        ));
        assert!(compile_ok(
            globals,
            &format!("print(\"$k{}\");", ".".repeat(566))
        ));
        assert!(!compile_ok(
            globals,
            &format!("print(\"$k{}\");", ".".repeat(567))
        ));
    }

    /// The interpolation probe game shows what it showed on 2.936 (see
    /// `docs/research/agi-interpolation.md`, "Compiled interpolation").
    #[test]
    fn interpolation_probe_shows_what_2936_showed() {
        let source = include_str!("../../docs/research/agi-interpolation/probe.qv");
        let resources = compile(source, &[]).unwrap_or_else(|errors| panic!("{errors:?}"));
        let mut game = super::super::sim::Machine::new(resources.logics);
        game.settle();
        let h = format!("H:255false{}", ".".repeat(559));
        assert_eq!(h.len(), MAX_MESSAGE_CHARS);
        assert_eq!(
            game.printed(),
            [
                "A: n=7 big=255 k=5 (want n=7 big=255 k=5)",
                "B: true, true, true (want true, true, true)",
                "C: n=42 ready=false (want n=42 ready=false)",
                "D: 425 420 42|3 false5 false| 4242 (want 425 420 42|3 false5 false| 4242)",
                r"E: $n \ \42 42\ \\ (want $n \ \42 42\ \\)",
                "F: true false true false true false true false true false true (want true, \
                 false, alternating, true last)",
                "G: false true false false (want false true false false)",
                &h,
                "I: done (want the game to go on)",
            ]
        );
    }

    fn compile_ok(globals: &str, handler: &str) -> bool {
        let source = format!(
            "object ego {{ location = r; }} {globals} room r {{ on enter {{ {handler} }} }}"
        );
        compile(&source, &[]).is_ok()
    }

    /// A game with a six-loop view, `v`, that walks from `from`, a one-loop
    /// view, `w`, a command, `drop hat`, and three keys. The end handlers of
    /// area `a` and room `r` say what ended.
    struct Plays {
        from: u8,
        f1: &'static str,
        f2: &'static str,
        f3: &'static str,
        drop: &'static str,
        walk_end: &'static str,
        play_end: &'static str,
    }

    const PLAYS: Plays = Plays {
        from: 0,
        f1: "",
        f2: "",
        f3: "",
        drop: "",
        walk_end: "",
        play_end: "",
    };

    const F1_KEY: (u8, u8) = (0, 0x3B);

    impl Plays {
        fn text(&self) -> String {
            let Plays {
                from,
                f1,
                f2,
                f3,
                drop,
                walk_end,
                play_end,
            } = self;
            format!(
                "object ego {{ location = r; view = v; x = 80; y = 100; }}\n\
                 view v {{ file = \"v.agv\"; walk_from = {from}; }}\n\
                 view w {{ file = \"w.agv\"; }}\n\
                 managed object hat {{ location = ego; name = \"hat\"; words = \"hat\";\n\
                     on drop {{ default(); {drop} }} }}\n\
                 area a {{ on walk_end(ego) {{ print(\"walked a\"); {walk_end} }}\n\
                     on play_end(ego) {{ print(\"played a\"); {play_end} }}\n\
                 room r {{ on key(F1) {{ {f1} }} on key(F2) {{ {f2} }} on key(F3) {{ {f3} }}\n\
                     on key(F4) {{ {TELL} if ego.is_facing(west) {{ print(\"west\"); }} }}\n\
                     on key(F10) {{ ego.set_view(w); }}\n\
                     on walk_end(ego) {{ print(\"walked r\"); }}\n\
                     on play_end(ego) {{ print(\"played r\"); }} }}\n\
                 room s {{ on enter {{ {TELL} }} }} }}"
            )
        }

        /// Runs `test` with loops of these numbers of cels, on both kinds of
        /// machines.
        fn on_both(&self, loops: &[u8], test: impl Fn(&mut Machine)) {
            on_both(&self.text(), &[("v.agv", loops), ("w.agv", &[3])], test);
        }
    }

    fn frame(game: &Machine) -> (u8, u8) {
        (game.objects[0].lp, game.objects[0].cel)
    }

    /// Runs `cycles` cycles with the arrow key for `dir` held, and returns
    /// what each showed.
    fn frames(game: &mut Machine, dir: u8, cycles: usize) -> Vec<(u8, u8)> {
        (0..cycles)
            .map(|_| {
                game.steer(dir);
                assert!(!game.cycle(), "changed rooms");
                frame(game)
            })
            .collect()
    }

    const F4_KEY: (u8, u8) = (0, 62);
    const F10_KEY: (u8, u8) = (0, 68);

    #[test]
    fn a_play_shows_every_cel_once_and_holds_the_last() {
        for (time, f1, drop) in [
            (1, "ego.play(4);", "ego.play(4);"),
            (2, "ego.play(4, 2);", "ego.play(4, 2);"),
            (5, "ego.play(4, 5);", "ego.play(4, 5);"),
        ] {
            for from in [0, 1] {
                let game = Plays {
                    from,
                    f1,
                    drop,
                    f3: "ego.release_loop();",
                    ..PLAYS
                };
                for played in [1, 2, 6] {
                    game.on_both(&[5, 5, 5, 5, played, 1], |game| {
                        for (command, dir) in [(false, 0), (true, 0), (false, LEFT), (true, UP)] {
                            let case = format!("{time} {from} {played} {command} {dir}");
                            frames(game, dir, 3);
                            game.steer(dir);
                            assert!(!if command {
                                game.type_line("drop hat")
                            } else {
                                game.press(F1_KEY.0, F1_KEY.1)
                            });
                            game.items[1] = 255;
                            let mut seen = vec![frame(game)];
                            assert_eq!(game.printed().len(), usize::from(command), "{case}");
                            // A loop of one cel ends when it would advance.
                            let shown = if played == 1 {
                                time + 1
                            } else {
                                time * usize::from(played - 1) + 1
                            };
                            seen.extend(frames(game, dir, shown - 1));
                            let wanted: Vec<(u8, u8)> = (0..shown)
                                .map(|i| (4, u8::try_from(i / time).unwrap().min(played - 1)))
                                .collect();
                            assert_eq!(seen, wanted, "{case}");
                            assert_eq!(game.printed(), [""; 0], "{case}");
                            frames(game, dir, 1);
                            assert_eq!(game.printed(), ["played a", "played r"], "{case}");
                            // The last cel stays, however `ego` moves.
                            for held in [dir, 0, RIGHT, DOWN, 0, dir] {
                                let last = [(4, played - 1); 4];
                                assert_eq!(frames(game, held, 4), last, "{case}");
                            }
                            assert_eq!(game.printed(), [""; 0], "{case}");
                            // Released, it stands or walks as usual, a cel in
                            // each cycle.
                            game.steer(dir);
                            press(game, F3_KEY);
                            let mut seen = vec![frame(game)];
                            seen.extend(frames(game, dir, 5));
                            let wanted: Vec<(u8, u8)> = match dir {
                                0 => vec![(2, 0); 6],
                                _ => {
                                    let lp = if dir == UP { 3 } else { 1 };
                                    // Cel 0 has advanced before it is drawn.
                                    let cels = if from == 1 {
                                        [1, 2, 3, 4, 1, 2]
                                    } else {
                                        [1, 2, 3, 4, 0, 1]
                                    };
                                    cels.into_iter().map(|cel| (lp, cel)).collect()
                                }
                            };
                            assert_eq!(seen, wanted, "{case}");
                        }
                    });
                }
            }
        }
    }

    #[test]
    fn a_walk_and_a_play_end_on_their_own() {
        // Started in either order, the walk goes as far as it would alone,
        // each event comes once, the player has no control until both have
        // ended, and only then is the loop released.
        let plays = ["ego.play(4);", "ego.play(4, 2);", "ego.play(4, 4);"];
        let walks = [
            ("ego.walk(east, 0);", 0),
            ("ego.walk(east, 2, 2);", 2),
            ("ego.walk(east, 8, 2);", 8),
            ("ego.walk(east, 20);", 20),
        ];
        for play in plays {
            for (walk, distance) in walks {
                for body in [format!("{play} {walk}"), format!("{walk} {play}")] {
                    let text = PLAYS.text().replace(
                        "on key(F1) {",
                        &format!("on key(F1) {{ with ego.suspend_control {{ {body} }}"),
                    );
                    for played in [1, 4] {
                        let views: [(&str, &[u8]); 2] =
                            [("v.agv", &[5, 5, 5, 5, played, 1]), ("w.agv", &[3])];
                        on_both(&text, &views, |game| {
                            steps(game, LEFT, 2);
                            steps(game, 0, 2);
                            let x = whereabouts(game).0;
                            press(game, F1_KEY);
                            let mut told = game.printed();
                            for _ in 0..60 {
                                if told.len() < 4 {
                                    assert!(!game.control, "{body}");
                                    assert_eq!(game.objects[0].lp, 4, "{body}");
                                }
                                game.cycle();
                                told.extend(game.printed());
                            }
                            told.sort();
                            let all = ["played a", "played r", "walked a", "walked r"];
                            assert_eq!(told, all, "{body}");
                            assert!(game.control, "{body}");
                            assert_eq!(whereabouts(game).0, x + distance, "{body}");
                            assert_eq!(frame(game), (1, 0), "{body}");
                        });
                    }
                }
            }
        }
    }

    #[test]
    fn the_end_of_a_play_does_not_block_a_walk() {
        // Something is in the way for one cycle, just before or after the
        // one in which the play ends, when the interpreter does not move
        // `ego`.
        let game = Plays {
            f1: "with ego.suspend_control { ego.play(4); ego.walk(west, 20); }",
            ..PLAYS
        };
        for played in 1..=5 {
            for obstructed in 0..8 {
                game.on_both(&[5, 5, 5, 5, played, 1], |game| {
                    game.blocked = obstructed == 0;
                    press(game, F1_KEY);
                    for cycle in 1..40 {
                        game.blocked = cycle == obstructed;
                        game.cycle();
                    }
                    let case = format!("{played} {obstructed}");
                    assert_eq!(whereabouts(game).0, 60, "{case}");
                    assert_eq!(game.printed().len(), 4, "{case}");
                });
            }
        }
        // One that stays in the way still blocks it, even if plays that end
        // in every other cycle follow each other.
        let game = Plays {
            f1: "ego.play(4); ego.walk(west, 20);",
            play_end: "ego.play(4);",
            walk_end: "if ego.walk_blocked() { print(\"blocked\"); }",
            ..PLAYS
        };
        game.on_both(&[5, 5, 5, 5, 1, 1], |game| {
            game.blocked = true;
            press(game, F1_KEY);
            for _ in 0..6 {
                game.cycle();
            }
            assert!(game.printed().contains(&"blocked".to_string()));
        });
    }

    #[test]
    fn a_statement_discards_only_its_own_events() {
        // A walk of no distance, begun in the cycle the play ends in, ends
        // with it. The area's first handler then does something, which decides
        // which others run.
        let (walked, played) = (["walked r"], ["played a", "played r"]);
        for (walk_end, room, plays) in [
            ("", true, true),
            ("ego.walk(west, 40);", false, true),
            ("ego.play(5);", true, false),
            ("ego.stop();", false, false),
            ("ego.release_loop();", true, true),
            ("ego.set_view(w);", true, true),
            ("with ego.suspend_control {}", true, true),
            ("with ego.suspend_control { ego.stop(); }", false, false),
        ] {
            let game = Plays {
                f1: "with ego.suspend_control { ego.play(4); }",
                f2: "ego.walk(west, 0);",
                walk_end,
                ..PLAYS
            };
            game.on_both(&[5, 5, 5, 5, 2, 2], |game| {
                press(game, F1_KEY);
                press(game, F2_KEY);
                let mut wanted = vec!["walked a"];
                wanted.extend(walked.iter().filter(|_| room));
                wanted.extend(played.iter().filter(|_| plays));
                assert_eq!(until_told(game).0, wanted, "{walk_end}");
                let goes_on = walk_end.contains("walk(") || walk_end.contains("play(");
                assert_eq!(game.control, !goes_on, "{walk_end}");
                // The player gets the walking loop with control.
                assert_eq!(game.objects[0].lp >= 4, goes_on, "{walk_end}");
            });
        }
        // The same between the handlers of a play's end, and leaving.
        for (play_end, room) in [
            ("", true),
            ("ego.walk(west, 1);", true),
            ("ego.play(5);", false),
            ("ego.stop();", false),
            ("ego.release_loop();", true),
            ("ego.move_to(s);", false),
        ] {
            let game = Plays {
                f1: "ego.play(4);",
                play_end,
                ..PLAYS
            };
            game.on_both(&[5, 5, 5, 5, 3, 2], |game| {
                press(game, F1_KEY);
                frames(game, 0, 2);
                let moved = game.cycle();
                assert_eq!(moved, play_end.contains("move_to"));
                game.settle();
                let printed = game.printed();
                assert_eq!(printed[0], "played a");
                assert_eq!(
                    printed.contains(&"played r".to_string()),
                    room,
                    "{play_end}"
                );
            });
        }
    }

    #[test]
    fn plays_are_replaced_and_stopped_without_their_event() {
        let game = Plays {
            f1: "ego.play(4, 3);",
            f2: "ego.play(5);",
            f3: "ego.stop();",
            ..PLAYS
        };
        game.on_both(&[5, 5, 5, 5, 4, 3], |game| {
            for wait in 0..9 {
                press(game, F1_KEY);
                frames(game, 0, wait);
                press(game, F2_KEY);
                // The new play has its own time.
                assert_eq!(frame(game), (5, 0));
                assert_eq!(frames(game, 0, 3), [(5, 1), (5, 2), (5, 2)]);
                assert_eq!(game.printed(), ["played a", "played r"]);

                press(game, F1_KEY);
                frames(game, 0, wait);
                press(game, F3_KEY);
                let held = frame(game);
                assert_eq!(held, (4, u8::try_from(wait / 3).unwrap()));
                assert_eq!(frames(game, RIGHT, 9), [held; 9]);
                assert_eq!(game.printed(), [""; 0]);
            }
        });
    }

    #[test]
    fn a_hold_with_only_a_play_ends_with_it() {
        let hold = "with ego.suspend_control { ego.play(4); }";
        // With an arrow key held all the time, `ego` neither moves nor turns
        // until its play has ended.
        let game = Plays { f1: hold, ..PLAYS };
        game.on_both(&[5, 5, 5, 5, 3, 2], |game| {
            steps(game, LEFT, 2);
            press(game, F1_KEY);
            let at = whereabouts(game);
            assert_eq!(frames(game, UP, 2), [(4, 1), (4, 2)]);
            assert_eq!(whereabouts(game), at);
            press(game, F4_KEY);
            assert_eq!(game.printed(), ["played a", "played r", "free", "west"]);
            assert_eq!(frame(game), (1, 0));
            frames(game, UP, 2);
            assert_eq!(whereabouts(game), (at.0, at.1 - 2));
        });

        // A chained play keeps the hold. `stop`, `release_loop` and
        // `set_view` end it with their handler, from a key or a command.
        let game = Plays {
            f1: hold,
            play_end: "if ego.has_loop(4) { ego.play(5, 3); }",
            f2: "ego.stop();",
            f3: "ego.release_loop();",
            drop: "ego.stop();",
            ..PLAYS
        };
        type Cancel = fn(&mut Machine) -> bool;
        let cancels: [Cancel; 4] = [
            |game| game.press(F2_KEY.0, F2_KEY.1),
            |game| game.press(F3_KEY.0, F3_KEY.1),
            |game| game.press(F10_KEY.0, F10_KEY.1),
            |game| game.type_line("drop hat"),
        ];
        for cancel in cancels {
            game.on_both(&[5, 5, 5, 5, 3, 2], |game| {
                press(game, F1_KEY);
                assert_eq!(until_told(game).0, ["played a"]);
                assert!(!game.control);
                assert_eq!(frame(game), (5, 0));
                assert!(!cancel(game));
                assert!(game.control);
                assert_eq!(frame(game), (0, 0));
                game.printed();
                assert_eq!(frames(game, 0, 9), [(0, 0); 9]);
                assert_eq!(game.printed(), [""; 0]);
                // Its cels advance in each cycle again.
                assert_eq!(frames(game, RIGHT, 2), [(0, 1), (0, 2)]);
            });
        }
    }

    #[test]
    fn a_loop_is_released_for_the_way_ego_faces() {
        // In views of one to six loops, facing each way.
        let text = |loops: usize| {
            format!(
                "object ego {{ location = r; view = v; x = 80; y = 100; }}\n\
                 view v {{ file = \"v.agv\"; }}\n\
                 room r {{ on key(F1) {{ ego.play({}); }} on key(F3) {{ ego.release_loop(); }}\n\
                 on key(F2) {{ ego.walk(west, 30); }} }}",
                loops - 1
            )
        };
        for loops in 1..=6 {
            for first in [LEFT, RIGHT] {
                for dir in [UP, RIGHT, DOWN, LEFT] {
                    on_both(&text(loops), &[("v.agv", &vec![3; loops])], |game| {
                        steps(game, first, 2);
                        let lp = steps(game, dir, 2)[1].0;
                        steps(game, 0, 1);
                        press(game, F1_KEY);
                        // The player may turn it back while it is locked.
                        frames(game, dir, 1);
                        frames(game, 0, 5);
                        press(game, F3_KEY);
                        assert_eq!(frame(game), (lp, 0), "{loops} {first} {dir}");
                        // During a scripted walk, the loop still does not
                        // follow the walk.
                        press(game, F1_KEY);
                        press(game, F2_KEY);
                        frames(game, 0, 3);
                        press(game, F3_KEY);
                        let walked = frames(game, 0, 4);
                        assert!(walked.iter().all(|&(shown, _)| shown == lp));
                        assert_ne!(walked[0], walked[1]);
                        frames(game, 0, 40);
                        assert_eq!(frame(game), (lp, 0));
                        if loops > 1 {
                            assert_eq!(steps(game, LEFT, 1)[0].0, 1);
                            assert_eq!(steps(game, RIGHT, 1)[0].0, 0);
                        }
                    });
                }
            }
        }
        // Nothing happens without a locked loop.
        on_both(&text(6), &[("v.agv", &[5; 6])], |game| {
            let cels = steps(game, LEFT, 2);
            game.steer(LEFT);
            press(game, F3_KEY);
            assert_eq!(frame(game), (1, cels[1].1 + 1));
        });
    }

    #[test]
    fn releasing_a_loop_during_a_walk_never_shows_the_standing_cel() {
        // Including in the cycle its play ends in, when the interpreter does
        // not move `ego`.
        let game = Plays {
            from: 1,
            f1: "ego.play(4);",
            f2: "ego.walk(west, 60);",
            f3: "ego.release_loop();",
            play_end: "ego.release_loop();",
            ..PLAYS
        };
        for scripted in [false, true] {
            for wait in 0..5 {
                game.on_both(&[5, 5, 5, 5, 3, 2], |game| {
                    frames(game, LEFT, 3);
                    if scripted {
                        press(game, F2_KEY);
                    }
                    game.steer(LEFT);
                    press(game, F1_KEY);
                    frames(game, LEFT, wait);
                    game.steer(LEFT);
                    press(game, F3_KEY);
                    assert_ne!(frame(game).1, 0, "{scripted} {wait}");
                    let cels = frames(game, LEFT, 8);
                    for pair in cels.windows(2) {
                        assert_eq!(pair[1], (1, 1 + pair[0].1 % 4), "{scripted} {wait}");
                    }
                });
            }
        }
    }

    #[test]
    fn a_released_loop_is_never_redrawn_standing_while_walking() {
        // Moving the hat redraws `ego` at once, before its cel can advance.
        let game = Plays {
            from: 1,
            f1: "ego.play(4, 2);",
            f3: "ego.release_loop(); hat.move_to(r, 9, 90);",
            drop: "ego.release_loop(); hat.move_to(r, 19, 90);",
            ..PLAYS
        };
        let text = game.text().replace(
            "words = \"hat\";",
            "words = \"hat\"; view = w; x = 9; y = 90;",
        );
        for command in [false, true] {
            for wait in 0..6 {
                for walks in [false, true] {
                    let views: [(&str, &[u8]); 2] =
                        [("v.agv", &[5, 5, 5, 5, 3, 2]), ("w.agv", &[3])];
                    on_both(&text, &views, |game| {
                        let dir = if walks { LEFT } else { 0 };
                        steps(game, LEFT, 3);
                        steps(game, 0, 1);
                        game.steer(dir);
                        press(game, F1_KEY);
                        frames(game, dir, wait);
                        game.steer(dir);
                        game.redrawn.clear();
                        assert!(!if command {
                            game.type_line("drop hat")
                        } else {
                            game.press(F3_KEY.0, F3_KEY.1)
                        });
                        // `default` moves the hat before the release.
                        let last = game.redrawn.last();
                        assert_eq!(last, Some(&u8::from(walks)), "{command} {wait}");
                    });
                }
            }
        }
    }

    #[test]
    fn a_loop_released_as_a_walk_starts_is_redrawn_walking() {
        // `ego` stood in the last cycle, and is about to walk: with a
        // scripted walk begun by the same handler, or the player's.
        let release = "ego.release_loop(); hat.move_to(r, 19, 90);";
        for (walk, dir, cel) in [
            ("ego.walk(west, 20);", 0, 1),
            ("ego.walk(north, 20, 2);", 0, 1),
            ("ego.walk(west, 0);", 0, 0),
            ("ego.walk(west, 20); ego.stop();", 0, 0),
            ("", UP, 1),
            ("", 0, 0),
        ] {
            let text = Plays {
                from: 1,
                f1: "ego.play(4, 2);",
                ..PLAYS
            }
            .text()
            .replace("on key(F3) {", &format!("on key(F3) {{ {walk} {release}"))
            .replace("default(); ", &format!("default(); {walk} {release}"))
            .replace(
                "words = \"hat\";",
                "words = \"hat\"; view = w; x = 9; y = 90;",
            );
            for command in [false, true] {
                for wait in 0..8 {
                    let views: [(&str, &[u8]); 2] =
                        [("v.agv", &[5, 5, 5, 5, 3, 2]), ("w.agv", &[3])];
                    on_both(&text, &views, |game| {
                        steps(game, LEFT, 3);
                        steps(game, 0, 2);
                        press(game, F1_KEY);
                        frames(game, 0, wait);
                        game.redrawn.clear();
                        game.steer(dir);
                        assert!(!if command {
                            game.type_line("drop hat")
                        } else {
                            game.press(F3_KEY.0, F3_KEY.1)
                        });
                        let case = format!("{walk} {dir} {command} {wait}");
                        assert_eq!(game.redrawn.last(), Some(&cel), "{case}");
                        // It then walks on without a gap, or stands.
                        let seen = frames(game, dir, 5);
                        assert!(seen.iter().all(|&(_, shown)| (shown == 0) == (cel == 0)));
                    });
                }
            }
        }
    }

    #[test]
    fn a_loop_released_by_a_command_stands_or_walks_on() {
        // Logic 0 has already looked at whether `ego` is still, and has yet
        // to remember where it is.
        for loops in [&[4, 4, 4, 4][..], &[4, 4, 4, 4, 2, 3]] {
            for from in [0, 1] {
                let game = Plays {
                    from,
                    f1: "ego.play(3);",
                    drop: "ego.release_loop();",
                    ..PLAYS
                };
                game.on_both(loops, |game| {
                    steps(game, LEFT, 2);
                    // Walking into something is standing.
                    game.blocked = true;
                    for dir in [0, LEFT] {
                        frames(game, dir, 3);
                        game.steer(dir);
                        press(game, F1_KEY);
                        frames(game, dir, 5);
                        game.steer(dir);
                        assert!(!game.type_line("drop hat"));
                        game.items[1] = 255;
                        assert_eq!(frame(game), (1, 0), "{from} {dir}");
                        assert_eq!(frames(game, dir, 5), [(1, 0); 5], "{from} {dir}");
                    }
                    game.blocked = false;
                });
            }
        }
    }

    #[test]
    fn the_end_of_a_walk_leaves_a_played_loop_locked() {
        // However the walk ends, the player's next one does not turn `ego`.
        let game = Plays {
            f1: "ego.play(3); ego.walk(west, 4, 2);",
            f2: "ego.stop();",
            f3: "ego.release_loop();",
            ..PLAYS
        };
        for loops in [&[4, 4, 4, 2][..], &[4, 4, 4, 2, 1]] {
            for stops in [false, true] {
                game.on_both(loops, |game| {
                    press(game, F1_KEY);
                    if stops {
                        press(game, F2_KEY);
                    }
                    frames(game, 0, 6);
                    let held = frame(game);
                    assert_eq!(held.0, 3);
                    assert!(game.control);
                    assert_eq!(frames(game, LEFT, 5), [held; 5]);
                    press(game, F3_KEY);
                    assert_eq!(frames(game, DOWN, 1)[0].0, 2);
                });
            }
        }
    }

    #[test]
    fn a_view_given_during_a_play_releases_the_loop() {
        let game = Plays {
            f1: "ego.play(5, 2);",
            f2: "with ego.suspend_control { ego.walk(west, 20); ego.play(5, 2); }",
            ..PLAYS
        };
        for key in [F1_KEY, F2_KEY] {
            for wait in 0..8 {
                game.on_both(&[5, 5, 5, 5, 3, 3], |game| {
                    press(game, key);
                    frames(game, 0, wait);
                    press(game, F10_KEY);
                    // A play that has just ended has had its event.
                    game.printed();
                    assert_eq!(game.objects[0].lp, 0);
                    // Its walk goes on, and still ends the hold.
                    assert_eq!(game.control, key == F1_KEY);
                    let printed: Vec<_> = (0..30)
                        .flat_map(|_| {
                            game.cycle();
                            assert_eq!(game.objects[0].lp, 0);
                            game.printed()
                        })
                        .collect();
                    if key == F1_KEY {
                        assert_eq!(printed, [""; 0]);
                    } else {
                        assert_eq!(printed, ["walked a", "walked r"]);
                        assert_eq!(whereabouts(game).0, 60);
                    }
                    assert!(game.control);
                    assert_eq!(frame(game), (0, 0));
                });
            }
        }
    }

    #[test]
    fn a_room_change_ends_a_play() {
        let game = Plays {
            from: 1,
            f1: "with ego.suspend_control { ego.play(4, 2); }",
            f2: "ego.play(4, 2);",
            f3: "ego.move_to(s);",
            drop: "ego.move_to(s);",
            ..PLAYS
        };
        for key in [F1_KEY, F2_KEY] {
            for command in [false, true] {
                for wait in 0..7 {
                    game.on_both(&[5, 5, 5, 5, 3, 2], |game| {
                        steps(game, LEFT, 2);
                        steps(game, 0, 1);
                        press(game, key);
                        frames(game, 0, wait);
                        game.printed();
                        assert!(if command {
                            game.type_line("drop hat")
                        } else {
                            game.press(F3_KEY.0, F3_KEY.1)
                        });
                        game.settle();
                        // The end of the play in that very cycle was handled
                        // before the command.
                        let printed = game.printed();
                        assert_eq!(printed.last().unwrap(), "free");
                        assert_eq!(frame(game), (1, 0), "{key:?} {command} {wait}");
                        assert_eq!(frames(game, 0, 9), [(1, 0); 9]);
                        assert_eq!(game.printed(), [""; 0]);
                        assert_eq!(cels(game, LEFT, 5), [1, 2, 3, 4, 1]);
                    });
                }
            }
        }
    }

    #[test]
    fn an_exit_leaves_nothing_of_a_play() {
        // The player walks out through the left edge with the loop locked.
        // That is never in the cycle the play ends in, when the interpreter
        // does not move `ego`, but can be in any other.
        let text = |x: usize| {
            PLAYS
                .text()
                .replace("x = 80;", &format!("x = {x};"))
                .replace(
                    "room r {",
                    "room r { west = s; on enter { ego.play(4, 2); }",
                )
                .replace(
                    "room s {",
                    "room s { on play_end(ego) { print(\"stale\"); }",
                )
        };
        let views: [(&str, &[u8]); 2] = [("v.agv", &[5, 5, 5, 5, 4]), ("w.agv", &[3])];
        // Cycles until the handlers run, or `ego` leaves.
        let walk = |game: &mut Machine| {
            for cycle in 1..40 {
                game.steer(LEFT);
                if game.cycle() {
                    return (cycle, game.printed(), true);
                }
                let printed = game.printed();
                if !printed.is_empty() {
                    return (cycle, printed, false);
                }
            }
            panic!("neither");
        };
        let ended = std::cell::Cell::new(0);
        on_both(&text(80), &views, |game| {
            let (cycle, printed, left) = walk(game);
            assert!(!left);
            assert_eq!(printed, ["played a", "played r"]);
            ended.set(cycle);
        });
        let ended = ended.get();
        for x in 0..ended + 4 {
            on_both(&text(x), &views, |game| {
                let (cycle, printed, left) = walk(game);
                assert_eq!(left, cycle < ended, "{x}");
                assert_eq!(left, printed.is_empty(), "{x}");
                if left {
                    game.settle();
                    assert_eq!(game.printed(), ["free"], "{x}");
                    for _ in 0..12 {
                        assert!(!game.cycle());
                    }
                    assert_eq!(game.printed(), [""; 0], "{x}");
                }
            });
        }
    }

    #[test]
    fn a_reaction_starts_and_stops_as_an_object_is_taken() {
        for (take, held) in [
            (
                "with ego.suspend_control { ego.play(4); ego.walk(west, 20); }",
                true,
            ),
            ("ego.play(4); ego.release_loop();", false),
            ("ego.play(4); ego.set_view(w);", false),
        ] {
            let text = PLAYS
                .text()
                .replace(
                    "location = ego; name",
                    "location = r; view = w; x = 9; y = 90; name",
                )
                .replace(
                    "on drop { default(); ",
                    &format!("on take {{ default(); {take} "),
                );
            let views: [(&str, &[u8]); 2] = [("v.agv", &[5, 5, 5, 5, 4]), ("w.agv", &[3])];
            on_both(&text, &views, |game| {
                game.type_line("take hat");
                assert_eq!(game.printed(), ["Taken."], "{take}");
                assert_eq!(game.control, !held, "{take}");
                assert_eq!(game.objects[0].lp, if held { 4 } else { 0 }, "{take}");
                if held {
                    frames(game, UP, 30);
                    let ends = ["played a", "played r", "walked a", "walked r"];
                    assert_eq!(game.printed(), ends);
                    assert!(game.control);
                }
                assert_eq!(frame(game).0, if held { 3 } else { 0 }, "{take}");
            });
        }
    }

    #[test]
    fn a_play_is_saved_and_a_restart_forgets_it() {
        // `ego` stands still while a held play is saved and restored, with
        // an arrow key held.
        let game = Plays {
            f1: "with ego.suspend_control { ego.play(4, 3); }",
            ..PLAYS
        };
        for wait in 0..6 {
            // An interpreter that gives the player control as it restores a
            // game must not let the key move `ego` either.
            for loses in [false, true] {
                game.on_both(&[5, 5, 5, 5, 3, 2], |game| {
                    steps(game, LEFT, 2);
                    press(game, F1_KEY);
                    frames(game, UP, wait);
                    let at = whereabouts(game);
                    let (saved, rest) = (game.save(), frames(game, UP, 12));
                    assert_eq!(game.printed(), ["played a", "played r"]);
                    game.restart();
                    assert!(game.control);
                    // The simulator keeps the loop shown, unlike AGI.
                    let still = (game.objects[0].lp, 0);
                    assert_eq!(frames(game, 0, 12), [still; 12]);
                    assert_eq!(game.printed(), [""; 0]);
                    let mut saved = saved;
                    if loses {
                        saved.control = true;
                        saved.vars[usize::from(EGO_DIR_VAR)] = UP;
                    }
                    game.restore(&saved);
                    assert_eq!(frame(game), rest[0]);
                    assert_eq!(whereabouts(game), at);
                    for &wanted in rest[1..].iter().take_while(|&&(lp, _)| lp == 4) {
                        assert_eq!(whereabouts(game), at);
                        press(game, F4_KEY);
                        if !game.control {
                            assert_eq!(frame(game), wanted);
                            assert_eq!(game.printed(), ["held", "west"]);
                        }
                    }
                });
            }
        }
    }

    #[test]
    fn a_loop_is_looked_for_in_the_view_shown() {
        let game = Plays {
            f1: "if ego.has_loop(4) { print(\"has\"); } else { print(\"lacks\"); }",
            f2: "if ego.has_loop(0) { print(\"has\"); }",
            f3: "ego.play(4);",
            ..PLAYS
        };
        game.on_both(&[5, 5, 5, 5, 3], |game| {
            press(game, F1_KEY);
            press(game, F2_KEY);
            press(game, F10_KEY);
            press(game, F1_KEY);
            press(game, F2_KEY);
            assert_eq!(game.printed(), ["has", "has", "lacks", "has"]);
            press(game, F3_KEY);
            let error = "Questive runtime error: ego's view has no loop 4.";
            assert_eq!(game.printed(), [error]);
            assert!(game.quit);
        });
    }

    #[test]
    fn a_play_is_given_a_loop_and_a_time_that_are_known() {
        let errors = |body: &str| {
            let text = PLAYS
                .text()
                .replace("on key(F1) {", &format!("on key(F1) {{ {body}"));
            let text = format!("var $v = 1; let $two = 2; {text}");
            let views = [("v.agv", loops_view(&[1; 6])), ("w.agv", loops_view(&[1]))];
            match compile(&text, &views) {
                Ok(_) => Vec::new(),
                Err(errors) => errors
                    .into_iter()
                    .map(|error| {
                        let span = error.span.expect("a source location");
                        (error.message, text[span.start..span.end].to_string())
                    })
                    .collect(),
            }
        };
        for body in [
            "ego.play($two * 2, $two);",
            "ego.play(5, 255);",
            "if ego.has_loop($two) {}",
        ] {
            assert_eq!(errors(body), [], "{body}");
        }
        for (body, message, at) in [
            (
                "ego.play($v);",
                "the loop given to `ego.play` must be known when the game is compiled",
                "$v",
            ),
            (
                "ego.play(1, $v);",
                "the time given to `ego.play` must be known when the game is compiled",
                "$v",
            ),
            (
                "ego.play(1, $two - 2);",
                "the time given to `ego.play` must be at least 1",
                "$two - 2",
            ),
            ("ego.play(6);", "no view `ego` can have has loop 6", "6"),
            // Even where it never runs.
            (
                "if false { ego.play(6); }",
                "no view `ego` can have has loop 6",
                "6",
            ),
            (
                "if ego.has_loop($two * 3) {}",
                "no view `ego` can have has loop 6",
                "$two * 3",
            ),
            (
                "if ego.has_loop($v) {}",
                "the loop given to `ego.has_loop` must be known when the game is compiled",
                "$v",
            ),
            ("ego.play(256);", "integer out of range for AGI", "256"),
        ] {
            assert_eq!(
                errors(body),
                [(message.to_string(), at.to_string())],
                "{body}"
            );
        }
    }

    #[test]
    fn only_games_with_plays_have_their_code() {
        // What the statements reserve, by how many variables still fit.
        let fits = |count: usize, body: &str| {
            let vars: String = (0..count).map(|i| format!("var $v{i} = 1;")).collect();
            let text = controlled(&format!("{vars} room r {{ on key(F2) {{ {body} }} }}"));
            compile(&text.replace("DROP", ""), &[("v.agv", DOT.to_vec())]).is_ok()
        };
        for (body, reserved) in [
            ("ego.release_loop();", 0),
            ("ego.stop();", 0),
            ("if ego.has_loop(0) { quit(); }", 0),
            // The facing, and the loop shown before.
            ("ego.play(0);", 2),
            // The time.
            ("ego.play(0, 2);", 3),
        ] {
            assert!(fits(218 - reserved, body), "{body}");
            assert!(!fits(219 - reserved, body), "{body}");
        }
    }

    #[test]
    fn on_play_end_cannot_change_the_picture() {
        let text = "object ego { location = r; view = v; x = 80; y = 140; }\n\
             view v { file = \"v.agv\"; } picture p { file = \"p.agp\"; }\n\
             room r { on play_end(ego) { picture = p; } }";
        let files = [("v.agv", DOT.to_vec()), ("p.agp", vec![0xFF])];
        let errors = compile(text, &files).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["`on play_end` cannot change the picture on AGI"]);
    }

    /// A game in which a crab, animated object 1, walks. `rooms` has the
    /// rooms, starting with `r`, and `loops` the cels of its view's loops.
    fn crab_game(rooms: &str, loops: &[u8]) -> Machine {
        let text = format!(
            "object ego {{ location = r; view = v; x = 80; y = 140; }}\n\
             view v {{ file = \"v.agv\"; }} view c {{ file = \"c.agv\"; }}\n\
             unmanaged object crab {{ view = c; }}\n{rooms}"
        );
        walking(&text, &[("v.agv", &[1]), ("c.agv", loops)])
    }

    /// Prints how the crab's walk ended, and which way it faces.
    const CRAB: &str = "if crab.walk_blocked() { print(\"blocked\"); } \
         else { print(\"reached\"); } \
         if crab.is_facing(east) { print(\"east\"); } if crab.is_facing(west) { print(\"west\"); } \
         if crab.is_facing(north) { print(\"north\"); } \
         if crab.is_facing(south) { print(\"south\"); }";

    fn crab(game: &Machine) -> (u8, u8) {
        (game.objects[1].x, game.objects[1].y)
    }

    #[test]
    fn a_patrol_goes_to_and_fro() {
        let room = "room r { on enter { crab.show(20, 100); crab.walk_to(30, 100, 2); }\n\
             on walk_end(crab) { if crab.is_facing(east) { crab.walk_to(20, 100, 2); } \
             else { crab.walk_to(30, 100, 2); } } }";
        for loops in 1..=6 {
            let mut game = crab_game(room, &vec![1; loops]);
            for turns_all in [false, true] {
                game.turns_all = turns_all;
                let mut turns = Vec::new();
                let mut last = crab(&game).0;
                let mut right = true;
                for _ in 0..60 {
                    game.cycle();
                    let (x, y) = crab(&game);
                    assert_eq!(y, 100);
                    if x != last && (x > last) != right {
                        right = !right;
                        turns.push(last);
                    }
                    if x != last && loops > 1 {
                        assert_eq!(game.objects[1].lp, u8::from(!right), "{loops} loops");
                    }
                    last = x;
                }
                assert!(turns.len() > 5);
                assert!(turns.iter().all(|x| [20, 30].contains(x)), "{turns:?}");
            }
        }
    }

    #[test]
    fn an_objects_walk_ends_less_than_a_step_from_its_target() {
        for (to, step, at, facing) in [
            ((50, 100), 1, (50, 100), "east"),
            ((45, 100), 2, (44, 100), "east"),
            ((0, 100), 3, (1, 100), "west"),
            ((40, 0), 1, (40, 0), "north"),
            ((40, 167), 5, (40, 165), "south"),
            ((159, 100), 7, (159, 100), "east"),
            // A diagonal, and then straight.
            ((50, 104), 1, (50, 104), "east"),
            ((30, 60), 1, (30, 60), "north"),
            // No way to go keeps the facing it had.
            ((40, 100), 1, (40, 100), "east"),
            ((38, 99), 3, (40, 100), "east"),
            ((255 - 96, 167), 200, (40, 100), "east"),
        ] {
            let mut game = crab_game(
                &format!(
                    "room r {{ on enter {{ crab.show(40, 100); crab.walk_to({}, {}, {step}); \
                     print(\"starts\"); }} on walk_end(crab) {{ {CRAB} }} }}",
                    to.0, to.1
                ),
                &[1; 4],
            );
            // It never ends within the statement that starts it.
            assert_eq!(game.printed(), ["starts"]);
            assert_eq!(until_told(&mut game).0, ["reached", facing], "{to:?}");
            assert_eq!(crab(&game), at, "{to:?} by {step}");
        }
    }

    #[test]
    fn an_object_that_gets_no_nearer_is_blocked() {
        let room = format!(
            "room r {{ on enter {{ crab.show(40, 100); }} \
             on key(F2) {{ crab.walk_to(20, 100, 2); }} on walk_end(crab) {{ {CRAB} }} }}"
        );
        // From the start, facing the other way, and on the way.
        for free in [0, 4] {
            let mut game = crab_game(&room, &[1; 2]);
            game.objects[1].barred = free == 0;
            press(&mut game, F2_KEY);
            for _ in 0..free {
                game.cycle();
            }
            game.objects[1].barred = true;
            let (told, cycles) = until_told(&mut game);
            assert_eq!(told, ["blocked", "west"]);
            assert!(cycles <= 4, "{cycles}");
            assert_eq!(game.objects[1].going, None);
            let at = crab(&game);
            game.objects[1].barred = false;
            for _ in 0..5 {
                game.cycle();
            }
            assert_eq!(crab(&game), at);
        }
        // Moved back again and again, as by cels of different widths, along
        // its way or aside, and never still for two cycles.
        for (back, aside) in [(4, 0), (4, 3), (6, 60)] {
            let mut game = crab_game(&room, &[1; 2]);
            press(&mut game, F2_KEY);
            let mut ended = false;
            for cycle in 0..200 {
                let it = &mut game.objects[1];
                if it.x < 28 {
                    it.x += back;
                    it.y = if it.y == 100 { 100 + aside } else { 100 };
                }
                game.cycle();
                if game.printed() == ["blocked", "west"] {
                    assert!(cycle < 60, "{cycle}");
                    ended = true;
                    break;
                }
            }
            assert!(ended, "{back} back and {aside} aside");
        }
    }

    #[test]
    fn an_object_that_is_not_shown_is_blocked() {
        for to in ["90, 100", "0, 0", "1, 0, 2"] {
            for show in ["", "crab.show(0, 0);", "crab.show(60, 100);"] {
                let mut game = crab_game(
                    &format!(
                        "room r {{ on enter {{ crab.walk_to({to}); {show} }} \
                         on walk_end(crab) {{ {CRAB} }} }}"
                    ),
                    &[1; 2],
                );
                assert_eq!(game.printed(), [""; 0]);
                let (told, cycles) = until_told(&mut game);
                assert_eq!(told, ["blocked", "east"], "{to} {show}");
                assert_eq!(cycles, 1);
                assert_eq!(game.objects[1].going, None);
            }
        }
    }

    #[test]
    fn showing_an_object_on_its_way_measures_afresh() {
        let game = |x: u8, first: &str| {
            crab_game(
                &format!(
                    "room r {{ on enter {{ crab.show(40, 100); }} \
                     on key(F2) {{ {first} }} on key(F3) {{ crab.show({x}, 100); }} \
                     on walk_end(crab) {{ {CRAB} }} }}"
                ),
                &[1; 2],
            )
        };
        for (x, facing) in [(100, "west"), (30, "east"), (59, "east"), (60, "east")] {
            let mut game = game(x, "crab.walk_to(60, 100);");
            press(&mut game, F2_KEY);
            for _ in 0..10 {
                game.cycle();
            }
            press(&mut game, F3_KEY);
            assert_eq!(until_told(&mut game).0, ["reached", facing], "{x}");
            assert_eq!(crab(&game), (60, 100));
        }
        // However often it is put back.
        let mut again = game(100, "crab.walk_to(60, 100);");
        press(&mut again, F2_KEY);
        for _ in 0..20 {
            again.cycle();
            press(&mut again, F3_KEY);
        }
        assert_eq!(until_told(&mut again).0, ["reached", "west"]);
        // `move.obj` has found it to have arrived already, but it is moved
        // before that is noticed.
        let mut game = game(0, "crab.walk_to(40, 100); crab.show(80, 100);");
        press(&mut game, F2_KEY);
        assert_eq!(until_told(&mut game).0, ["reached", "west"]);
        assert_eq!(crab(&game), (40, 100));
    }

    #[test]
    fn stopping_and_replacing_an_objects_walk() {
        let mut game = crab_game(
            &format!(
                "area a {{ on walk_end(crab) {{ print(\"area\"); if ego.is_facing(west) \
                 {{ crab.stop(); }} }} room r {{ on enter {{ crab.show(40, 100); }} \
                 on key(F2) {{ crab.walk_to(60, 100, 2); }} on key(F3) {{ crab.stop(); {CRAB} }} \
                 on key(F4) {{ crab.walk_to(40, 100); }} \
                 on walk_end(crab) {{ print(\"room\"); }} }} }}"
            ),
            &[1; 2],
        );
        let run = |game: &mut Machine, cycles: usize| {
            for _ in 0..cycles {
                game.cycle();
            }
            game.printed()
        };
        press(&mut game, F2_KEY);
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), ["reached", "east"]);
        let at = crab(&game);
        assert_eq!(run(&mut game, 40), [""; 0]);
        assert_eq!(crab(&game), at);
        // Another walk, at another step, ends once.
        press(&mut game, F2_KEY);
        press(&mut game, F4_KEY);
        assert_eq!(run(&mut game, 60), ["area", "room"]);
        assert_eq!(crab(&game), (40, 100));
        // A stop in the area's handler discards the room's event.
        game.steer(7);
        press(&mut game, F2_KEY);
        assert_eq!(run(&mut game, 60), ["area"]);
        // So does another walk, which has an event of its own.
        let mut again = crab_game(
            "var $n = 0; area a { on walk_end(crab) { $n += 1; print(\"area $n\"); \
             if $n == 1 { crab.walk_to(50, 100); } } \
             room r { on enter { crab.show(40, 100); crab.walk_to(45, 100); } \
             on walk_end(crab) { print(\"room\"); } } }",
            &[1; 2],
        );
        assert_eq!(run(&mut again, 60), ["area 1", "area 2", "room"]);
        // Stopping an object that never walks does nothing.
        let mut game = crab_game("room r { on enter { crab.stop(); } }", &[1]);
        game.cycle();
    }

    #[test]
    fn walks_that_end_together_have_all_ended_before_any_handler() {
        let mut game = walking(
            "object ego { location = r; view = v; x = 80; y = 140; } view v { file = \"v.agv\"; }\n\
             unmanaged object crab { view = v; } unmanaged object gull { view = v; }\n\
             room r { on enter { gull.show(10, 50); crab.show(10, 60); }\n\
             on key(F2) { with ego.suspend_control { ego.walk(west, 4); } \
             gull.walk_to(14, 50); crab.walk_to(14, 60); }\n\
             on walk_end(gull) { print(\"gull\"); crab.stop(); \
             if ego.has_control() { print(\"free\"); } }\n\
             on walk_end(crab) { print(\"crab\"); if ego.has_control() { print(\"free\"); } \
             gull.stop(); }\n\
             on walk_end(ego) { print(\"ego\"); if ego.has_control() { print(\"free\"); } } }",
            &[("v.agv", &[1])],
        );
        press(&mut game, F2_KEY);
        assert!(!game.control);
        // `ego` first, then in declaration order, whatever the order of the
        // handlers. The crab's handler discards the gull's event.
        assert_eq!(until_told(&mut game).0, ["ego", "crab", "free"]);
        assert!(game.control);
    }

    #[test]
    fn a_patrol_neither_takes_control_nor_keeps_it() {
        let game = |distance: u8| {
            crab_game(
                &format!(
                    "room r {{ on enter {{ crab.show(10, 60); }}\n\
                     on key(F2) {{ with ego.suspend_control {{ ego.walk(west, {distance}); }} \
                     crab.walk_to(20, 60); }}\n on key(F3) {{ crab.walk_to(20, 60); \
                     if ego.has_control() {{ print(\"free\"); }} }}\n\
                     on walk_end(crab) {{ print(\"crab\"); if ego.has_control() \
                     {{ print(\"free\"); }} }} }}"
                ),
                &[1; 2],
            )
        };
        let mut alone = game(1);
        press(&mut alone, F3_KEY);
        assert_eq!(alone.printed(), ["free"]);
        assert!(alone.control);
        assert_eq!(until_told(&mut alone).0, ["crab", "free"]);
        // `ego`'s walk ends before the crab's, with it, and after it.
        for (distance, held) in [(5, false), (10, false), (20, true)] {
            let mut game = game(distance);
            press(&mut game, F2_KEY);
            let mut freed = 0;
            let told = loop {
                game.cycle();
                freed += usize::from(game.control);
                let told = game.printed();
                if !told.is_empty() {
                    break told;
                }
            };
            let wanted: &[&str] = if held { &["crab"] } else { &["crab", "free"] };
            assert_eq!(told, wanted, "{distance}");
            assert_eq!(freed > 1, distance == 5, "{distance}");
            assert_eq!(game.control, !held);
        }
    }

    #[test]
    fn a_room_change_forgets_an_objects_walk() {
        let rooms = format!(
            "room r {{ east = s; on enter {{ crab.show(40, 100); crab.walk_to(20, 100); }} \
             on key(F2) {{ {CRAB} }} on walk_end(crab) {{ print(\"r\"); }} }}\n\
             room s {{ west = r; on enter {{ var $x = crab.x(); var $y = crab.y(); \
             print(\"$x $y\"); {CRAB} }} on walk_end(crab) {{ print(\"s\"); {CRAB} }} \
             on key(F2) {{ crab.walk_to(0, 0); }} }}"
        );
        let mut game = crab_game(&rooms, &[1; 4]);
        for _ in 0..5 {
            game.cycle();
        }
        assert_eq!(game.objects[1].lp, 1);
        press(&mut game, F2_KEY);
        assert_eq!(game.printed(), ["reached", "west"]);
        game.walk(2);
        assert_eq!(game.printed(), ["0 0", "reached", "east"]);
        assert_eq!(game.objects[1].lp, 0);
        for _ in 0..40 {
            game.cycle();
        }
        assert_eq!(game.printed(), [""; 0]);
        // It is not shown in this room, so it cannot arrive.
        press(&mut game, F2_KEY);
        assert_eq!(until_told(&mut game).0, ["s", "blocked", "east"]);
        // Back again, it starts from the beginning.
        game.walk(4);
        assert_eq!(game.objects[1].lp, 1);
        assert_eq!(until_told(&mut game).0, ["r"]);
        assert_eq!(crab(&game), (20, 100));
    }

    #[test]
    fn an_objects_walk_is_saved_and_a_restart_forgets_it() {
        let room = format!(
            "room r {{ on enter {{ crab.show(40, 100); }} \
             on key(F2) {{ crab.walk_to(20, 100, 2); }} on walk_end(crab) {{ {CRAB} }} }}"
        );
        let mut game = crab_game(&room, &[1; 2]);
        press(&mut game, F2_KEY);
        game.cycle();
        let saved = game.save();
        assert_eq!(until_told(&mut game).0, ["reached", "west"]);
        game.restore(&saved);
        assert_eq!(until_told(&mut game).0, ["reached", "west"]);
        assert_eq!(crab(&game), (20, 100));
        press(&mut game, F2_KEY);
        game.restart();
        assert_eq!(crab(&game), (40, 100));
        for _ in 0..30 {
            game.cycle();
        }
        assert_eq!(game.printed(), [""; 0]);
    }

    #[test]
    fn an_object_can_walk_from_a_command() {
        let text = "object ego { location = r; view = v; x = 80; y = 140; }\n\
             view v { file = \"v.agv\"; } unmanaged object crab { view = v; }\n\
             object shell { name = \"a shell\"; words = \"shell\"; location = ego; \
             on drop { crab.show(40, 100); crab.walk_to(30, 100); default(); } }\n\
             room r { on walk_end(crab) { print(\"ended\"); } }";
        let mut game = walking(text, &[("v.agv", &[1])]);
        assert!(!game.type_line("drop shell"));
        assert_eq!(game.printed(), ["Dropped."]);
        assert_eq!(until_told(&mut game).0, ["ended"]);
        assert_eq!(crab(&game), (30, 100));
    }

    #[test]
    fn walk_targets_are_checked_against_every_walking_loop() {
        // Two loops: 4 by 5 pixels, and 9 by 12.
        let mut data = vec![1, 1, 2, 0, 0, 9, 0, 20, 0];
        for (width, height) in [(4, 5), (9, 12)] {
            data.extend([1, 3, 0, width, height, 0]);
            data.extend(vec![0; usize::from(height)]);
            if data.len() < 20 {
                data.resize(20, 0);
            }
        }
        assert_eq!(view::validate(&data), Ok(()));
        let errors = |body: &str| -> Vec<(String, String, String)> {
            let text = format!(
                "object ego {{ location = r; }} view v {{ file = \"v.agv\"; }}\n\
                 unmanaged object crab {{ view = v; }} room r {{ on enter {{ {body} }} }}"
            );
            match compile(&text, &[("v.agv", data.clone())]) {
                Ok(_) => Vec::new(),
                Err(errors) => errors
                    .into_iter()
                    .map(|e| {
                        let note = e.notes.last().unwrap().message.clone();
                        (e.message, e.label.unwrap(), note)
                    })
                    .collect(),
            }
        };
        assert_eq!(errors("crab.show(156, 4);"), []);
        assert_eq!(errors("crab.show(151, 11); crab.walk_to(0, 167);"), []);
        let note = "`crab` cycles through the cels of loops 0 and 1 of its view, which are up to \
                    9 pixels wide and 12 pixels high";
        for method in ["show", "walk_to"] {
            let other = "crab.walk_to(0, 11);";
            assert_eq!(
                errors(&format!("crab.{method}(152, 10); {other}")),
                [
                    (
                        format!("the column given to `{method}` is out of range for AGI"),
                        "must be from 0 to 151".to_string(),
                        note.to_string()
                    ),
                    (
                        format!("the row given to `{method}` is out of range for AGI"),
                        "must be from 11 to 167".to_string(),
                        note.to_string()
                    )
                ]
            );
        }
        // The step and the position are known.
        for (body, message) in [
            (
                "crab.walk_to(1, 20, 0);",
                "the step given to `walk_to` must be at least 1",
            ),
            (
                "var $x = 1; crab.walk_to($x, 20);",
                "the position given to `walk_to` must be known when the game is compiled",
            ),
        ] {
            let text = format!(
                "object ego {{ location = r; }} view v {{ file = \"v.agv\"; }}\n\
                 unmanaged object crab {{ view = v; }} room r {{ on enter {{ {body} }} }}"
            );
            let found = compile(&text, &[("v.agv", data.clone())]).unwrap_err();
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].message, message);
        }
    }

    #[test]
    fn fifteen_objects_can_walk() {
        let mut text = String::from(
            "object ego { location = r; view = v; x = 80; y = 140; } view v { file = \"v.agv\"; }\n",
        );
        let mut start = String::new();
        let mut ends = String::new();
        for n in 0..15 {
            text += &format!("unmanaged object crab{n} {{ view = v; }}\n");
            start += &format!("crab{n}.show(10, {0}); crab{n}.walk_to(20, {0});", 50 + n);
            ends += &format!(
                "on walk_end(crab{n}) {{ if crab{n}.is_facing(east) {{ print(\"{n}\"); }} }}\n"
            );
        }
        text += &format!("room r {{ on enter {{ {start} }} {ends} }}");
        let mut game = walking(&text, &[("v.agv", &[1])]);
        let wanted: Vec<String> = (0..15).map(|n| n.to_string()).collect();
        assert_eq!(until_told(&mut game).0, wanted);
    }

    #[test]
    fn on_walk_end_of_an_object_cannot_change_the_picture() {
        let text = "object ego { location = r; } picture p { file = \"p.agp\"; }\n\
             view v { file = \"v.agv\"; } unmanaged object crab { view = v; }\n\
             room r { on walk_end(crab) { picture = p; } }";
        let files = [("p.agp", vec![0xFF]), ("v.agv", DOT.to_vec())];
        let errors = compile(text, &files).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["`on walk_end` cannot change the picture on AGI"]);
    }

    /// A valid view whose loops have cels of these widths, 1 pixel high.
    fn wide_view(loops: &[&[u8]]) -> Vec<u8> {
        let mut data = vec![1, 1, u8::try_from(loops.len()).unwrap(), 0, 0];
        let mut at = data.len() + 2 * loops.len();
        for cels in loops {
            data.extend(u16::try_from(at).unwrap().to_le_bytes());
            at += 1 + 6 * cels.len();
        }
        for cels in loops {
            let count = u8::try_from(cels.len()).unwrap();
            data.push(count);
            for cel in 0..count {
                data.extend((1 + 2 * u16::from(count) + 4 * u16::from(cel)).to_le_bytes());
            }
            for &width in *cels {
                data.extend([width, 1, 0, 0]);
            }
        }
        assert_eq!(view::validate(&data), Ok(()));
        data
    }

    /// Starts a game whose views, `v`, `c` and so on, have cels of these
    /// widths. `ego` starts at 80, 140 with `v`, and a crab has `c`.
    fn touching(rooms: &str, views: &[&[&[u8]]]) -> Machine {
        let names = ["v", "c", "d", "e"];
        let mut text = "object ego { location = r; view = v; x = 0; y = 140; }\n\
             unmanaged object crab { view = c; }\n"
            .to_string();
        let mut files = Vec::new();
        for (name, view) in names.iter().zip(views) {
            text += &format!("view {name} {{ file = \"{name}.agv\"; }}\n");
            files.push((format!("{name}.agv"), wide_view(view)));
        }
        text += rooms;
        let files: Vec<(&str, Vec<u8>)> = files
            .iter()
            .map(|(name, data)| (name.as_str(), data.clone()))
            .collect();
        let resources = compile(&text, &files).unwrap();
        let cels: Vec<Vec<u8>> = views
            .iter()
            .map(|view| view.iter().map(|cels| cels.len() as u8).collect())
            .collect();
        let cels: Vec<&[u8]> = cels.iter().map(Vec::as_slice).collect();
        let mut game = Machine::with_items(resources.logics, &resources.items)
            .with_words(&resources.words)
            .with_views(&cels)
            .with_widths(views);
        game.settle();
        game
    }

    /// Puts `ego` and the crab somewhere, as moving would, and runs a cycle.
    fn put(game: &mut Machine, ego: (u8, u8), crab: (u8, u8)) -> Vec<String> {
        (game.objects[0].x, game.objects[0].y) = ego;
        (game.objects[1].x, game.objects[1].y) = crab;
        assert!(!game.cycle(), "changed rooms");
        game.printed()
    }

    const TOUCHES: &str =
        "room r { on enter { crab.show(0, 20); } on touch(crab) { print(\"touch\"); } }";

    #[test]
    fn bodies_touch_when_they_share_a_column() {
        // The first cel is the body, and the others are only shown.
        for (ego, crab) in [
            ([7, 7], [16, 16]),
            ([7, 16], [16, 9]),
            ([8, 3], [11, 25]),
            ([1, 1], [1, 1]),
            ([1, 40], [2, 1]),
            ([97, 97], [96, 96]),
            ([120, 1], [100, 160]),
            ([160, 160], [160, 1]),
            ([1, 1], [160, 2]),
        ] {
            let views: [&[&[u8]]; 2] = [&[&ego], &[&crab]];
            let mut game = touching(TOUCHES, &views);
            for (ego_cel, crab_cel) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let [e, c] = [ego[usize::from(ego_cel)], crab[usize::from(crab_cel)]];
                // The whole cel shown is on the screen.
                for a in (0..=160 - e).step_by(3).chain([160 - e]) {
                    for b in 0..=160 - c {
                        (game.objects[0].cel, game.objects[1].cel) = (ego_cel, crab_cel);
                        // Long apart, whatever was before.
                        game.vars[usize::from(wait(&game))] = 0;
                        let told = !put(&mut game, (a, 100), (b, 100)).is_empty();
                        let (a, b) = (u16::from(a), u16::from(b));
                        let shares = a < b + u16::from(crab[0]) && b < a + u16::from(ego[0]);
                        assert_eq!(told, shares, "{ego:?} at {a}, {crab:?} at {b}");
                    }
                }
            }
        }
    }

    /// The variable that counts down until the crab can touch `ego` again,
    /// which is the first for bindings, as it does not walk.
    fn wait(_: &Machine) -> u8 {
        32
    }

    #[test]
    fn bodies_touch_when_their_rows_are_near() {
        let mut game = touching(TOUCHES, &[&[&[7]], &[&[16]]]);
        for ego in [0, 3, 80, 163, 167] {
            for crab in 0..=167 {
                game.vars[usize::from(wait(&game))] = 0;
                let told = !put(&mut game, (50, ego), (50, crab)).is_empty();
                assert_eq!(told, crab.abs_diff(ego) <= 4, "{ego} {crab}");
            }
        }
    }

    #[test]
    fn a_touch_begins_once() {
        let mut game = touching(TOUCHES, &[&[&[7]], &[&[16]]]);
        let (at, here, away) = ((50, 100), (50, 100), (90, 100));
        assert_eq!(put(&mut game, at, here), ["touch"]);
        for _ in 0..300 {
            assert_eq!(put(&mut game, at, here), [""; 0]);
        }
        for apart in [1, 9, 10, 11, 300] {
            for _ in 0..apart {
                assert_eq!(put(&mut game, at, away), [""; 0]);
            }
            let told = put(&mut game, at, here);
            assert_eq!(!told.is_empty(), apart >= 10, "{apart}");
            assert_eq!(put(&mut game, at, here), [""; 0]);
        }
        // Only being apart counts, and it starts again with every touch.
        for _ in 0..4 {
            for _ in 0..9 {
                assert_eq!(put(&mut game, at, away), [""; 0]);
            }
            assert_eq!(put(&mut game, at, here), [""; 0]);
        }
        // It is saved.
        let saved = game.save();
        game.restore(&saved);
        assert_eq!(put(&mut game, at, here), [""; 0]);
        for _ in 0..5 {
            put(&mut game, at, away);
        }
        let saved = game.save();
        for _ in 0..5 {
            put(&mut game, at, away);
        }
        assert_eq!(put(&mut game, at, here), ["touch"]);
        game.restore(&saved);
        assert_eq!(put(&mut game, at, here), [""; 0]);
    }

    #[test]
    fn a_touch_on_entry_follows_on_enter() {
        // It is shown overlapping `ego` by a pixel, and sent away at once.
        let rooms = "area a { on enter { print(\"in a\"); } on touch(crab) { print(\"a\"); }\n\
             room r { on enter { crab.show(6, 140); crab.walk_to(100, 140, 9); print(\"in\"); }\n\
             on touch(crab) { print(\"r\"); } on key(F2) { ego.move_to(s); } } }\n\
             room s { on key(F2) { ego.move_to(r, 0, 140); } }";
        let mut game = touching(rooms, &[&[&[7]], &[&[16]]]);
        for _ in 0..2 {
            assert_eq!(game.printed(), ["in a", "in", "a", "r"]);
            assert!(game.press(F2_KEY.0, F2_KEY.1));
            game.settle();
            assert!(game.press(F2_KEY.0, F2_KEY.1));
            game.settle();
        }
        // One pixel farther, it is not.
        let mut game = touching(&rooms.replace("show(6", "show(7"), &[&[&[7]], &[&[16]]]);
        assert_eq!(game.printed(), ["in a", "in"]);
    }

    #[test]
    fn touches_are_settled_before_any_handler() {
        // The end of the crab's walk, which comes first, sends it away, and
        // the area's handler stops it and `ego`. The room's still runs.
        let rooms = "unmanaged object gull { view = c; }\n\
             area a { on touch(crab) { print(\"area\"); crab.show(100, 20); crab.stop(); \
             ego.stop(); }\n\
             room r { on enter { gull.show(0, 20); crab.show(0, 20); }\n\
             on key(F2) { print(\"key\"); }\n\
             on key(F3) { crab.walk_to(20, 20); }\n\
             on touch(gull) { print(\"gull\"); } on touch(crab) { print(\"room\"); }\n\
             on walk_end(crab) { print(\"end\"); crab.show(100, 20); } } }";
        let mut game = touching(rooms, &[&[&[7]], &[&[16]]]);
        game.objects[1].x = 19;
        press(&mut game, F3_KEY);
        assert_eq!(game.printed(), [""; 0]);
        let near = (20, 20);
        (game.objects[0].x, game.objects[0].y) = near;
        (game.objects[2].x, game.objects[2].y) = near;
        press(&mut game, F2_KEY);
        // In declaration order, whatever the order of the handlers.
        assert_eq!(game.printed(), ["end", "area", "room", "gull", "key"]);
    }

    #[test]
    fn a_room_change_discards_a_touch() {
        for first in [
            "on touch(crab) { ego.move_to(s); } on touch(gull) { print(\"no\"); }",
            "on touch(gull) { print(\"no\"); } on walk_end(crab) { ego.move_to(s); }",
        ] {
            let rooms = format!(
                "unmanaged object gull {{ view = c; }}\n\
                 room r {{ on enter {{ gull.show(0, 140); crab.show(0, 140); \
                 crab.walk_to(0, 140); }} {first} }}\n\
                 room s {{ on touch(gull) {{ print(\"no\"); }} on enter {{ print(\"s\"); \
                 gull.show(90, 20); }} }}"
            );
            // The touch is in the cycle of entry, and the walk's end after.
            let mut game = touching(&rooms, &[&[&[7]], &[&[16]]]);
            if first.contains("walk_end") {
                assert_eq!(game.printed(), ["no"]);
                assert!(game.cycle());
                game.settle();
            }
            assert_eq!(game.printed(), ["s"]);
            for _ in 0..12 {
                game.cycle();
            }
            assert_eq!(game.printed(), [""; 0]);
        }
    }

    #[test]
    fn a_body_follows_the_view_of_ego() {
        let rooms = "room r { on enter { crab.show(0, 20); } on touch(crab) { print(\"touch\"); }\n\
             on key(F2) { ego.set_view(d); } on key(F3) { ego.set_view(e); }\n\
             on key(F4) { ego.set_view(v); } }";
        let views: [&[&[u8]]; 4] = [&[&[7, 30]], &[&[16]], &[&[20, 2]], &[&[130]]];
        let mut game = touching(rooms, &views);
        for (key, width) in [(F2_KEY, 20), (F3_KEY, 130), (F4_KEY, 7), (F2_KEY, 20)] {
            put(&mut game, (0, 100), (0, 20));
            press(&mut game, key);
            for x in 0..=144 {
                game.vars[usize::from(wait(&game))] = 0;
                let told = !put(&mut game, (0, 100), (x, 100)).is_empty();
                assert_eq!(told, x < width, "{x} {width}");
            }
        }
    }

    #[test]
    fn only_shown_objects_touch() {
        // Never shown, or not yet, or by a command.
        let mut game = touching(
            "object shell { name = \"a shell\"; words = \"shell\"; location = ego; \
             on drop { crab.show(0, 140); default(); } }\n\
             unmanaged object gull { view = c; }\n\
             room r { on touch(gull) { print(\"gull\"); } on touch(crab) { print(\"crab\"); }\n\
             on key(F2) { gull.show(0, 140); } }",
            &[&[&[7]], &[&[16]]],
        );
        for _ in 0..3 {
            game.cycle();
        }
        assert_eq!(game.printed(), [""; 0]);
        press(&mut game, F2_KEY);
        game.cycle();
        assert_eq!(game.printed(), ["gull"]);
        game.type_line("drop shell");
        game.cycle();
        assert_eq!(game.printed(), ["Dropped.", "crab"]);
    }

    #[test]
    fn a_touch_during_and_after_a_hold() {
        let rooms = "room r { on enter { crab.show(0, 20); }\n\
             on key(F2) { with ego.suspend_control { ego.walk(east, 3); } }\n\
             on walk_end(ego) { print(\"end\"); }\n\
             on touch(crab) { if ego.has_control() { print(\"free\"); \
             with ego.suspend_control { ego.walk(west, 3); } } else { print(\"held\"); } } }";
        let held = |touch_after: usize| {
            let mut game = touching(rooms, &[&[&[7]], &[&[16]]]);
            press(&mut game, F2_KEY);
            assert!(!game.control);
            let mut told = Vec::new();
            for cycle in 0..20 {
                if cycle == touch_after {
                    let ego = game.objects[0];
                    (game.objects[1].x, game.objects[1].y) = (ego.x, ego.y);
                }
                game.cycle();
                told.extend(game.printed());
                if told.len() == 2 {
                    break;
                }
            }
            (told, game.control)
        };
        let (told, _) = held(0);
        assert_eq!(told, ["held", "end"]);
        // In the moment in which the walk ends, `ego` has control again, and
        // the touch takes it away.
        let (told, control) = held(2);
        assert_eq!(told, ["end", "free"]);
        assert!(!control);
    }

    #[test]
    fn only_rooms_that_need_it_look_for_contact() {
        let logics = |handler: &str, other: &str| {
            let text = format!(
                "object ego {{ location = r; view = v; x = 0; y = 140; }}\n\
                 view v {{ file = \"v.agv\"; }} unmanaged object crab {{ view = v; }}\n\
                 area a {{ {handler} room r {{ on enter {{ crab.show(9, 9); }} {other} }} \
                 room s {{ on key(F2) {{ quit(); }} }} }}"
            );
            compile(&text, &[("v.agv", DOT.to_vec())]).unwrap().logics
        };
        let without = logics("", "");
        let with = logics("on touch(crab) { quit(); }", "");
        assert_eq!(with[0], without[0]);
        assert_ne!(with[1], without[1]);
        // The crab is never shown in `s`.
        assert_eq!(with[2], without[2]);
        // A handler that does nothing.
        assert_eq!(logics("on touch(crab) {}", ""), without);
        assert_eq!(
            logics("", "on touch(crab) { if false { quit(); } }"),
            without
        );
    }

    #[test]
    fn fifteen_objects_can_walk_and_touch() {
        let mut objects = String::new();
        let (mut start, mut handlers) = (String::new(), String::new());
        for n in 1..15 {
            objects += &format!("unmanaged object crab{n} {{ view = c; }}\n");
            start += &format!("crab{n}.show(0, 140); crab{n}.walk_to(20, 140);");
            handlers += &format!("on touch(crab{n}) {{ print(\"{n}\"); }}\n");
        }
        let mut game = touching(
            &format!("{objects} room r {{ on enter {{ {start} }} {handlers} }}"),
            &[&[&[7]], &[&[16]]],
        );
        let wanted: Vec<String> = (1..15).map(|n| n.to_string()).collect();
        assert_eq!(game.printed(), wanted);
    }

    #[test]
    fn contact_needs_free_variables() {
        let compiled = |count: usize| {
            let vars: String = (0..count).map(|i| format!("var $v{i} = 1;")).collect();
            let text = format!(
                "object ego {{ location = r; view = v; x = 0; y = 140; }}\n\
                 view v {{ file = \"v.agv\"; }} unmanaged object crab {{ view = v; }} {vars}\n\
                 room r {{ on enter {{ crab.show(9, 9); }} on touch(crab) {{ quit(); }} }}"
            );
            compile(&text, &[("v.agv", DOT.to_vec())])
        };
        // One for the crab, and six for a moment.
        assert!(compiled(218 - 7).is_ok());
        let errors = compiled(218 - 6).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(
            messages,
            ["not enough AGI variables for `on touch` in this room"]
        );
    }

    #[test]
    fn on_touch_cannot_change_the_picture() {
        let text = "object ego { location = r; view = v; x = 0; y = 140; }\n\
             picture p { file = \"p.agp\"; }\n\
             view v { file = \"v.agv\"; } unmanaged object crab { view = v; }\n\
             room r { on touch(crab) { picture = p; } }";
        let files = [("p.agp", vec![0xFF]), ("v.agv", DOT.to_vec())];
        let errors = compile(text, &files).unwrap_err();
        let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["`on touch` cannot change the picture on AGI"]);
        assert!(
            errors[0].notes[0]
                .message
                .contains("`ego` can touch an object any number")
        );
    }
}
