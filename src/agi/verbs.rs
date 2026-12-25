//! Matching what the player types in a game that declares verbs.
//!
//! Trying every verb with every object would take the slowest machines a
//! couple of cycles, so logic 0 finds the objects first, whatever the
//! sentence, and then the sentence, whatever the objects (see the research,
//! *Verbs and sentences on AGI 2*). It does so before it calls the room's
//! logic, and only keeps what was typed:
//!
//! ```text
//! assignn(vVERB, 0);
//! if (isset(f2)) {                   // a line was typed
//!     assignn(vVERB, NOT_UNDERSTOOD);
//!     if (greatern(v9, 0)) {         // with a word that is not known
//!         assignn(vVERB, UNKNOWN_WORD);
//!     }
//!     if (!greatern(v9, 0)) {
//!         assignn(vAT2, 0);          // for each place an object can be
//!         if (said(1, SHELL, 9999)) {
//!             assignn(vAT2, ITEM);   // for each object there
//!             reset(f4);             // so that `said` matches again
//!         }
//!         if (greatern(vAT2, 0) && said(EXAMINE, 1)) {
//!             assignn(vVERB, N);     // for each sentence
//!             assignv(vFIRST, vAT2);
//!         }
//!     }
//! }
//! ```
//!
//! Group 1 matches any word, so `vAT2` is tested first, which keeps
//! `said(LOOK, 1)` from marking `look around` matched.
//!
//! If a room or an area has a handler for a command, a flag also keeps whether
//! the first object has something of its own to say, so that no room has to
//! find out.
//!
//! Where the objects are is tested when the command runs, after the room's
//! logic, or at its end if the room or an area responds. `new.room` starts logic 0 again without a line, which discards the
//! command.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::game::{Command, Game, Handled, MAX_PLACES, Part, Sentence, Word};

use super::logic::{Cond, Instr};
use super::lower::{INPUT_FLAG, ROOM_VAR, SAID_FLAG, UNKNOWN_WORD_VAR, Vocabulary};

/// `vVERB` in a cycle in which the player typed something else than a
/// command. It is 0 if they typed nothing.
pub const UNKNOWN_WORD: u8 = 1;
pub const NOT_UNDERSTOOD: u8 = 2;
/// The number of the first verb the author declares; the others follow it.
const FIRST_VERB: usize = 6;
/// The most verbs a game can declare: their numbers are at most 255.
const MAX_VERBS: usize = 256 - FIRST_VERB;
/// The most words a line can have: the interpreter keeps the groups of 10.
const MAX_WORDS: usize = 10;
/// The most characters the input line takes on every interpreter: ScummVM
/// 2026.1.0's limit, as 2.936 takes 40.
const MAX_LINE: usize = 38;
/// The group that matches any word, in `said()`.
const ANY_WORD: u16 = 1;
/// The group that matches the rest of the line, even nothing.
pub const REST_OF_LINE: u16 = 9999;
/// The room of an item that is carried.
const CARRIED: u8 = 255;

/// The number a built-in command has in `vVERB`.
pub fn command_number(command: Command) -> u8 {
    match command {
        Command::Take => 3,
        Command::Drop => 4,
        Command::Inventory => 5,
    }
}

/// The number in `vVERB` of the verb with index `verb` in the game's verbs.
pub fn number(verb: usize) -> u8 {
    u8::try_from(FIRST_VERB + verb).expect("the number of verbs is checked")
}

/// The number in `vVERB` of a command that handlers can respond to.
pub fn handled_number(command: Handled) -> u8 {
    match command {
        Handled::BuiltIn(command) => command_number(command),
        Handled::Verb(verb) => number(verb),
    }
}

/// Whether logic 0 finds what was typed before it calls the room's logic: the
/// game declares verbs, or a room or an area has a handler for a command.
pub fn finds_first(game: &Game) -> bool {
    !game.verbs.is_empty() || game.rooms_respond()
}

/// The objects command `command` names, in order: every sentence of a verb
/// names the same.
pub fn command_places(game: &Game, command: Handled) -> Vec<&Part> {
    match command {
        Handled::BuiltIn(Command::Take) => vec![&Part::Object],
        Handled::BuiltIn(Command::Drop) => vec![&Part::Held],
        Handled::BuiltIn(Command::Inventory) => Vec::new(),
        Handled::Verb(verb) => game.verbs[verb].sentences[0].places().collect(),
    }
}

/// What the first object of a command says itself, so that no room or area
/// responds.
pub enum Own {
    /// Nothing, or only for these second objects: indices into
    /// [`Game::managed`].
    Seconds(Vec<usize>),
    /// Something, whatever the second object is. That an object cannot be
    /// taken is one such thing.
    Always,
}

/// What object `object` says itself to `command`.
pub fn own(game: &Game, command: Handled, object: usize) -> Own {
    let object = &game.managed[object];
    let built_in = |handler: &Option<_>| {
        if object.inventory_name.is_none() || handler.is_some() {
            Own::Always
        } else {
            Own::Seconds(Vec::new())
        }
    };
    match command {
        Handled::BuiltIn(Command::Take) => built_in(&object.on_take),
        Handled::BuiltIn(_) => built_in(&object.on_drop),
        Handled::Verb(verb) => {
            let handlers = object.on_verb.iter().filter(|handler| handler.verb == verb);
            let seconds: Option<Vec<usize>> = handlers.map(|handler| handler.second).collect();
            seconds.map_or(Own::Always, Own::Seconds)
        }
    }
}

/// The variables that keep what was typed, in a game that [`finds_first`].
#[derive(Clone, Debug)]
pub struct Typed {
    /// The command: [`UNKNOWN_WORD`], [`NOT_UNDERSTOOD`],
    /// [`command_number`] or [`number`], or 0 if nothing was typed.
    pub verb: u8,
    /// The items of the objects the sentence names, in order.
    pub objects: [u8; 2],
    /// The item named by each word of the line where a sentence can name an
    /// object, by the word's position, counting from 1. They are only needed
    /// while matching.
    at: BTreeMap<usize, u8>,
    /// The flag that records that the first object has something of its own to
    /// say (see [`own`]), if a room or an area has a handler for a command.
    pub own: Option<u8>,
}

impl Typed {
    /// Takes the variables `game` needs, whose verbs [`check_limits`] has
    /// checked: at most 12.
    pub fn new(game: &Game, mut take: impl FnMut() -> u8, own: Option<u8>) -> Self {
        let mut positions = BTreeSet::new();
        if names_objects(game) {
            // The object of `take` and `drop`.
            positions.insert(2);
            for sentence in game.verbs.iter().flat_map(|verb| &verb.sentences) {
                positions.extend(places(sentence).map(|(position, _)| position));
            }
        }
        Typed {
            verb: take(),
            objects: [take(), take()],
            at: positions.into_iter().map(|at| (at, take())).collect(),
            own,
        }
    }

    /// Finds what was typed, before the room's logic runs.
    pub fn find(&self, game: &Game, vocabulary: &Vocabulary) -> [Instr; 2] {
        let mut find: Vec<Instr> = self.at.values().map(|&at| Instr::AssignN(at, 0)).collect();
        for (&position, &at) in &self.at {
            for (index, object) in game.managed.iter().enumerate() {
                for group in vocabulary.groups(object.words.iter().map(|word| &*word.text)) {
                    let mut said = vec![ANY_WORD; position - 1];
                    said.extend([group, REST_OF_LINE]);
                    let found = vec![
                        Instr::AssignN(at, super::code::item(index)),
                        Instr::Reset(SAID_FLAG),
                    ];
                    find.push(Instr::If(Cond::Said(said), found));
                }
            }
        }
        let mut commands: BTreeMap<u8, Vec<&str>> = BTreeMap::new();
        for &(word, command) in crate::game::COMMAND_WORDS {
            commands
                .entry(command_number(command))
                .or_default()
                .push(word);
        }
        for (number, words) in commands {
            for group in vocabulary.groups(words) {
                if number == command_number(Command::Inventory) {
                    find.push(self.sentence(number, &[], vec![group]));
                } else if !self.at.is_empty() {
                    find.push(self.sentence(number, &[2], vec![group, ANY_WORD]));
                }
            }
        }
        for (index, verb) in game.verbs.iter().enumerate() {
            for sentence in &verb.sentences {
                let places: Vec<usize> = places(sentence).map(|(position, _)| position).collect();
                // No line matches a sentence that names an object in a game
                // where none has words.
                if !places.is_empty() && self.at.is_empty() {
                    continue;
                }
                let said = sentence.parts.iter().map(|part| match part {
                    Part::Word(word) => vocabulary.group(word),
                    Part::Object | Part::Held => ANY_WORD,
                });
                find.push(self.sentence(number(index), &places, said.collect()));
            }
        }
        let unknown = Cond::GreaterN(UNKNOWN_WORD_VAR, 0);
        find.extend(self.find_own(game));
        let typed = vec![
            Instr::AssignN(self.verb, NOT_UNDERSTOOD),
            Instr::If(
                unknown.clone(),
                vec![Instr::AssignN(self.verb, UNKNOWN_WORD)],
            ),
            Instr::If(not(unknown), find),
        ];
        [
            Instr::AssignN(self.verb, 0),
            Instr::If(Cond::IsSet(INPUT_FLAG), typed),
        ]
    }

    /// Records whether the first object has something of its own to say, for
    /// the commands rooms and areas have handlers for.
    fn find_own(&self, game: &Game) -> Vec<Instr> {
        let Some(flag) = self.own else {
            return Vec::new();
        };
        let areas = game.areas.iter().map(|area| &area.on_command);
        let rooms = game.rooms.iter().map(|room| &room.on_command);
        let handled: BTreeMap<u8, Handled> = areas
            .chain(rooms)
            .flatten()
            .map(|handler| (handled_number(handler.command), handler.command))
            .filter(|&(_, command)| !command_places(game, command).is_empty())
            .collect();
        let mut find = vec![Instr::Reset(flag)];
        for (number, command) in handled {
            let mut found = Vec::new();
            for (index, object) in game.managed.iter().enumerate() {
                if object.words.is_empty() {
                    continue;
                }
                let first = Cond::EqualN(self.objects[0], super::code::item(index));
                match own(game, command, index) {
                    Own::Always => found.push(Instr::If(first, vec![Instr::Set(flag)])),
                    Own::Seconds(seconds) => found.extend(seconds.into_iter().map(|second| {
                        let second = Cond::EqualN(self.objects[1], super::code::item(second));
                        let both = Cond::All(vec![first.clone(), second]);
                        Instr::If(both, vec![Instr::Set(flag)])
                    })),
                }
            }
            if !found.is_empty() {
                find.push(Instr::If(Cond::EqualN(self.verb, number), found));
            }
        }
        find
    }

    /// Runs `then`, in a room's logic, if `command` was typed, its first
    /// object has nothing of its own to say, and its objects are where it
    /// needs them. Otherwise it leaves the command to logic 0, which says what
    /// is wrong.
    pub fn in_room(&self, game: &Game, command: Handled, then: Vec<Instr>) -> Instr {
        let typed = Cond::EqualN(self.verb, handled_number(command));
        let places = command_places(game, command);
        if places.is_empty() {
            return Instr::If(typed, then);
        }
        let own = self.own.expect("a room has a handler");
        let then = if command == Handled::BuiltIn(Command::Take) {
            // An object that is carried cannot be taken again.
            match self.at.values().next() {
                Some(&room) => vec![
                    Instr::GetRoomV(self.objects[0], room),
                    Instr::If(Cond::EqualV(room, ROOM_VAR), then),
                ],
                None => then,
            }
        } else {
            self.check_objects(&places, None, then)
        };
        Instr::If(Cond::All(vec![typed, not(Cond::IsSet(own))]), then)
    }

    /// Keeps command `number`, and its objects, if the line is `said` and an
    /// object is named at each of `places`.
    fn sentence(&self, number: u8, places: &[usize], said: Vec<u16>) -> Instr {
        let mut when: Vec<Cond> = places
            .iter()
            .map(|place| Cond::GreaterN(self.at[place], 0))
            .collect();
        let said = Cond::Said(said);
        let when = if when.is_empty() {
            said
        } else {
            when.push(said);
            Cond::All(when)
        };
        let mut keep = vec![Instr::AssignN(self.verb, number)];
        for (&object, place) in self.objects.iter().zip(places) {
            keep.push(Instr::AssignV(object, self.at[place]));
        }
        Instr::If(when, keep)
    }

    /// Runs `then` if each object the sentence names is where a sentence
    /// with `places` needs it, and otherwise prints the response for the
    /// first that is not, if `responses` gives them: message `not_here`, or
    /// `not_carrying`. Every `<object>` is tested before any `<held>`.
    pub fn check_objects(
        &self,
        places: &[&Part],
        responses: Option<(u8, u8)>,
        then: Vec<Instr>,
    ) -> Vec<Instr> {
        // Nothing is being matched any more. Without a variable, no object
        // has words, and the command never runs.
        let Some(&room) = self.at.values().next() else {
            return then;
        };
        let mut checks: Vec<(bool, u8)> = places
            .iter()
            .zip(self.objects)
            .map(|(place, object)| (**place == Part::Held, object))
            .collect();
        checks.sort_by_key(|&(held, _)| held);
        checks.into_iter().rev().fold(then, |then, (held, object)| {
            let mut code = vec![Instr::GetRoomV(object, room)];
            let (there, response) = if held {
                (
                    Cond::EqualN(room, CARRIED),
                    responses.map(|(_, not_carrying)| not_carrying),
                )
            } else {
                // A carried object is as good as one in the room.
                code.push(Instr::If(
                    Cond::EqualN(room, CARRIED),
                    vec![Instr::AssignV(room, ROOM_VAR)],
                ));
                (
                    Cond::EqualV(room, ROOM_VAR),
                    responses.map(|(not_here, _)| not_here),
                )
            };
            if let Some(response) = response {
                code.push(Instr::If(not(there.clone()), vec![Instr::Print(response)]));
            }
            // What runs then may use the variable, so this comes last.
            code.push(Instr::If(there, then));
            code
        })
    }
}

fn not(cond: Cond) -> Cond {
    Cond::Not(Box::new(cond))
}

/// Whether the player can name any object.
fn names_objects(game: &Game) -> bool {
    game.managed.iter().any(|object| !object.words.is_empty())
}

/// Where a sentence names objects: each place's position, counting words
/// from 1.
fn places(sentence: &Sentence) -> impl Iterator<Item = (usize, &Part)> {
    (1..)
        .zip(&sentence.parts)
        .filter(|(_, part)| !matches!(part, Part::Word(_)))
}

/// Checks that the target can number the verbs, and that the player can type
/// their sentences.
pub fn check_limits(game: &Game) -> Vec<Diagnostic> {
    let backend = "this is a limit of the AGI backend, not of the language";
    let mut diagnostics = Vec::new();
    if let Some(extra) = game.verbs.get(MAX_VERBS) {
        diagnostics.push(
            Diagnostic::error("too many verbs for AGI")
                .with_span(extra.span)
                .with_note(format!("a game can declare at most {MAX_VERBS}"))
                .with_note(backend),
        );
    }
    for sentence in game.verbs.iter().flat_map(|verb| &verb.sentences) {
        let words = sentence.parts.len();
        if words > MAX_WORDS {
            diagnostics.push(
                Diagnostic::error(format!("sentence `{sentence}` has too many words for AGI"))
                    .with_span(sentence.span)
                    .with_note(format!(
                        "the interpreter reads at most {MAX_WORDS} words of a line, and this \
                         one has {words}"
                    )),
            );
            continue;
        }
        // An object's word has at least one character.
        let shortest = line(sentence, ["o"; MAX_PLACES]);
        if shortest.len() > MAX_LINE {
            diagnostics.push(
                Diagnostic::error(format!("sentence `{sentence}` is too long for AGI"))
                    .with_span(sentence.span)
                    .with_note(format!(
                        "it has {} characters{}, and {LINE_NOTE}",
                        shortest.len(),
                        if sentence.places().next().is_some() {
                            ", even if an object's word has only one"
                        } else {
                            ""
                        }
                    )),
            );
        }
    }
    diagnostics
}

/// `sentence` as a line, with a word for each object it names.
fn line(sentence: &Sentence, objects: [&str; MAX_PLACES]) -> String {
    let mut objects = objects.into_iter();
    let words: Vec<&str> = sentence
        .parts
        .iter()
        .map(|part| match part {
            Part::Word(word) => word,
            Part::Object | Part::Held => objects.next().expect("at most two objects"),
        })
        .collect();
    words.join(" ")
}

/// Warns about each sentence that the player cannot type for some objects,
/// even with the shortest of each one's words. The rest can be named in it,
/// so it is not an error: another object would otherwise break the verb. A
/// sentence that is too long for any is an error (see [`check_limits`]).
pub fn warnings(game: &Game) -> Vec<Diagnostic> {
    // Each object's shortest word, longest first, and whether it can be
    // carried.
    let mut shortest: Vec<(&Word, bool)> = game
        .managed
        .iter()
        .filter_map(|object| {
            let word = object.words.iter().min_by_key(|word| word.text.len())?;
            Some((word, object.inventory_name.is_some()))
        })
        .collect();
    shortest.sort_by_key(|(word, _)| std::cmp::Reverse(word.text.len()));
    let mut diagnostics = Vec::new();
    for sentence in game.verbs.iter().flat_map(|verb| &verb.sentences) {
        // The longest words that can be in each place: the longest two there,
        // as one object is not in both.
        let candidates: Vec<Vec<&Word>> = sentence
            .places()
            .map(|place| {
                let named = shortest
                    .iter()
                    .filter(|(_, portable)| *portable || *place == Part::Object);
                named.map(|&(word, _)| word).take(MAX_PLACES).collect()
            })
            .collect();
        let longest: Option<Vec<&Word>> = match &candidates[..] {
            [first] => first.first().map(|&word| vec![word]),
            [first, second] => first
                .iter()
                .flat_map(|&a| second.iter().map(move |&b| vec![a, b]))
                .filter(|pair| pair[0].span != pair[1].span)
                .max_by_key(|pair| pair[0].text.len() + pair[1].text.len()),
            _ => None,
        };
        let Some(longest) = longest else { continue };
        let mut words = [""; MAX_PLACES];
        for (word, longest) in words.iter_mut().zip(&longest) {
            *word = &longest.text;
        }
        let typed = line(sentence, words);
        let possible = line(sentence, ["o"; MAX_PLACES]).len() <= MAX_LINE;
        if typed.len() <= MAX_LINE || !possible {
            continue;
        }
        let word = longest
            .iter()
            .max_by_key(|word| word.text.len())
            .expect("a place has a word");
        diagnostics.push(
            Diagnostic::warning(format!(
                "`{sentence}` is too long to type on AGI with some objects"
            ))
            .with_span(sentence.span)
            .with_note(format!(
                "`{typed}` has {} characters, and {LINE_NOTE}",
                typed.len()
            ))
            .with_note_at(
                word.span,
                format!(
                    "`{}`, the shortest word of its object, has {}; a shorter one would help",
                    word.text,
                    word.text.len()
                ),
            ),
        );
    }
    diagnostics
}

/// Why a line cannot be longer than [`MAX_LINE`].
const LINE_NOTE: &str = "the input line takes 38 on ScummVM, and 40 on Sierra's interpreter";
