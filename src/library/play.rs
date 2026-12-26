//! Plays small games that use the built-in library on the test machine.

use std::io;
use std::path::PathBuf;

use crate::agi::lower::lower;
use crate::agi::sim::Machine;
use crate::agi::view;
use crate::diagnostic::Report;
use crate::load::{Host, Main};

/// A host for a game that imports only the library.
struct OnlyLibrary;

impl Host for OnlyLibrary {
    fn read_source(&mut self, _: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        unreachable!("the game imports only the library")
    }
}

fn check(text: &str) -> (Option<crate::Game>, Report) {
    let main = Main {
        name: "game.qv",
        identity: PathBuf::from("game.qv"),
        bytes: text.as_bytes(),
    };
    crate::check_program(
        main,
        &mut OnlyLibrary,
        &mut |_: &std::path::Path, path: &str| match path {
            "ego.agv" => Ok(DOT.to_vec()),
            _ => Err(io::Error::other("no such file")),
        },
    )
}

/// A view of one cel, of one pixel, which every game can read as `ego.agv`.
const DOT: &[u8] = &[1, 1, 1, 0, 0, 7, 0, 1, 3, 0, 1, 1, 0, 0x41, 0];

/// Starts a game.
pub fn play(text: &str) -> Machine {
    let (game, report) = check(text);
    assert!(report.diagnostics.is_empty(), "{}", report.render());
    let game = game.unwrap();
    let views: Vec<_> = game.views.iter().map(|v| view::check(v).ok()).collect();
    let resources = lower(&game, &views).unwrap();
    let mut game =
        Machine::with_items(resources.logics, &resources.items).with_words(&resources.words);
    game.settle();
    game.printed();
    game
}

/// The errors in a game, as `qvc` prints them.
pub fn errors(text: &str) -> String {
    let (game, report) = check(text);
    assert!(game.is_none());
    report.render()
}

/// What the game prints when the player enters `line`.
pub fn says(game: &mut Machine, line: &str) -> Vec<String> {
    game.type_line(line);
    game.settle();
    game.printed()
}

/// Every verb, and what a player can see and carry.
const VERBS: &str = "\
use std::verbs::look;
use std::verbs::examine;
use std::verbs::open;
use std::verbs::close;
use std::verbs::unlock;
use std::verbs::lock;
use std::verbs::traverse;

object ego { location = shore; }
object rock { words = \"rock\"; location = shore; }
object key { words = \"key\"; name = \"a key\"; location = ego; }
";

/// Each verb, its sentences, and its `default` response.
const RESPONSES: [(&str, &[&str], &str); 7] = [
    ("look", &["look", "look around"], "You see nothing unusual."),
    (
        "examine",
        &["examine rock", "look at rock", "look at the rock"],
        "You see nothing special about it.",
    ),
    ("open", &["open rock"], "You can't open that."),
    (
        "close",
        &["close rock", "shut rock"],
        "You can't close that.",
    ),
    ("unlock", &["unlock rock with key"], "That doesn't work."),
    ("lock", &["lock rock with key"], "That doesn't work."),
    (
        "traverse",
        &["enter rock", "go through rock"],
        "You can't go in there.",
    ),
];

#[test]
fn verbs_respond_to_each_sentence() {
    let mut game = play(&format!("{VERBS} room shore {{}}"));
    for (verb, sentences, response) in RESPONSES {
        for line in sentences {
            assert_eq!(says(&mut game, line), [response], "{verb}: {line}");
        }
    }
}

#[test]
fn every_verb_works_by_itself() {
    for (verb, sentences, response) in RESPONSES {
        let text = format!(
            "use std::verbs::{verb}; object ego {{ location = shore; }} room shore {{}} \
             object rock {{ words = \"rock\"; location = shore; }} \
             object key {{ words = \"key\"; name = \"a key\"; location = ego; }}"
        );
        assert_eq!(says(&mut play(&text), sentences[0]), [response], "{verb}");
    }
}

#[test]
fn a_key_has_to_be_carried() {
    let mut game = play(&format!("{VERBS} room shore {{}}"));
    assert_eq!(says(&mut game, "drop key"), ["Dropped."]);
    for line in ["unlock rock with key", "lock rock with key"] {
        let said = says(&mut game, line);
        assert_eq!(said, ["You aren't carrying that."], "{line}");
    }
    // Once it is carried again, the verb answers.
    assert_eq!(says(&mut game, "take key"), ["Taken."]);
    for line in ["unlock rock with key", "lock rock with key"] {
        assert_eq!(says(&mut game, line), ["That doesn't work."], "{line}");
    }
}

#[test]
fn objects_rooms_and_areas_answer_library_verbs() {
    for (verb, sentences, response) in RESPONSES {
        // The object that a sentence is about answers first, then the room,
        // then the area, and then the `default`.
        let on = |who: &str| format!("on {verb} {{ print(\"The {who}.\"); }}");
        let world = |object: &str, room: &str, area: &str| {
            let items = VERBS.replace("object rock {", &format!("object rock {{ {object}"));
            play(&format!(
                "{items} area coast {{ {area} room shore {{ {room} }} room cove {{}} }}"
            ))
        };
        let line = sentences[0];
        // A verb with two objects can answer for one second object, or any.
        if verb != "look" {
            let mut game = world(&on("object"), &on("room"), &on("area"));
            assert_eq!(says(&mut game, line), ["The object."], "{verb}");
        }
        let mut game = world("", &on("room"), &on("area"));
        assert_eq!(says(&mut game, line), ["The room."], "{verb}");
        let mut game = world("", "", &on("area"));
        assert_eq!(says(&mut game, line), ["The area."], "{verb}");
        let and = format!("on {verb} {{ print(\"First.\"); default(); }}");
        let mut game = world("", &and, "");
        assert_eq!(says(&mut game, line), ["First.", response], "{verb}");
    }
}

#[test]
fn a_game_adds_sentences_to_a_library_verb() {
    let mut game = play(&format!(
        "{VERBS} verb traverse {{ grammar = \"climb <object>\"; }} \
         object stairs {{ words = \"stairs\"; location = shore; on traverse {{ print(\"Up.\"); }} }} \
         room shore {{}}"
    ));
    for line in ["climb stairs", "enter stairs", "go through stairs"] {
        assert_eq!(says(&mut game, line), ["Up."], "{line}");
    }
    assert_eq!(says(&mut game, "climb rock"), ["You can't go in there."]);
}

#[test]
fn a_library_verb_has_one_default() {
    for (verb, ..) in RESPONSES {
        let found = errors(&format!(
            "{VERBS} verb {verb} {{ default {{}} }} room shore {{}}"
        ));
        let error = format!("error: verb `{verb}` has more than one `default` block\n");
        assert!(found.starts_with(&error), "{found}");
        assert!(
            found.contains(&format!("--> std/verbs/{verb}.qv:")),
            "{found}"
        );
    }
}

#[test]
fn described_objects_are_examined() {
    let mut game = play(
        "use std::traits::described; object ego { location = shore; } \
         object rock : Described { words = \"rock\"; location = shore; description = \"Grey.\"; } \
         object shell : Described { \
             words = \"shell\"; location = shore; description = \"Pink.\"; \
             method describe() { Described::describe(); print(\"It hums.\"); } } \
         object crab : Described { \
             words = \"crab\"; location = shore; description = \"Red.\"; \
             on examine { print(\"It hides.\"); } } \
         object weed { words = \"weed\"; location = shore; } \
         verb ask { grammar = \"ask\"; default { rock.describe(); } } \
         room shore {}",
    );
    assert_eq!(says(&mut game, "examine rock"), ["Grey."]);
    assert_eq!(says(&mut game, "look at rock"), ["Grey."]);
    // It is still there after restoring and restarting.
    let saved = game.save();
    game.restore(&saved);
    game.settle();
    game.printed();
    assert_eq!(says(&mut game, "examine rock"), ["Grey."]);
    game.restart();
    game.printed();
    assert_eq!(says(&mut game, "examine rock"), ["Grey."]);
    // An object replaces the method, or the handler.
    assert_eq!(says(&mut game, "examine shell"), ["Pink.", "It hums."]);
    assert_eq!(says(&mut game, "examine crab"), ["It hides."]);
    // The method can be called.
    assert_eq!(says(&mut game, "ask"), ["Grey."]);
    let plain = ["You see nothing special about it."];
    assert_eq!(says(&mut game, "examine weed"), plain);
}

#[test]
fn a_described_object_needs_a_description() {
    let found = errors(
        "use std::traits::described; object ego { location = shore; } room shore {} \
         object rock : Described { words = \"rock\"; }",
    );
    assert!(
        found.starts_with("error: object `rock` has no value for `description`\n"),
        "{found}"
    );
    assert!(found.contains("--> std/traits/described.qv:"), "{found}");
}

#[test]
fn the_example_in_the_reference_plays_as_it_says() {
    // Git can check it out with other line endings on Windows.
    let page = include_str!("../../docs/library.md").replace("\r\n", "\n");
    let mut blocks = page.split("```text\n").skip(1);
    let mut block = || blocks.next().unwrap().split("```").next().unwrap();
    let example = block();
    let mut game = play(example);
    for line in ["look", "look around"] {
        let said = says(&mut game, line);
        assert_eq!(
            said,
            ["The tide is out. A boat lies on the sand."],
            "{line}"
        );
    }
    for line in ["examine boat", "look at the boat"] {
        let said = says(&mut game, line);
        assert_eq!(
            said,
            ["It is an old rowing boat, with a hole in it."],
            "{line}"
        );
    }
    // The other two are added to it.
    let (climb, humming) = (block(), block());
    let example = example.replace("boat : Described", "boat : Humming");
    let mut game = play(&format!(
        "use std::verbs::traverse;\n{climb}{humming}{example}"
    ));
    let said = says(&mut game, "climb boat");
    assert_eq!(said, ["You can't go in there."]);
    let said = says(&mut game, "examine boat");
    assert_eq!(said[1..], ["It is humming."]);
    // The chest is a game of its own.
    let mut game = play(block());
    let slides = "A book slides out onto the floor of the cave.";
    for (line, said) in [
        (
            "examine chest",
            &["It is an old sea chest, bound with iron.", "It is shut."][..],
        ),
        ("open chest", &["It is locked."]),
        ("unlock chest with key", &["You unlock it."]),
        ("open chest", &["The lid creaks open.", slides]),
        ("take book", &["Taken."]),
        ("close chest", &["You close it."]),
        ("open chest", &["The lid creaks open."]),
        ("lock chest with key", &["You have to close it first."]),
    ] {
        assert_eq!(says(&mut game, line), said, "{line}");
    }
    // So is the lighthouse, after the block that replaces a method.
    block();
    let mut game = play(block());
    for (line, said) in [
        ("enter door", &["It is shut."][..]),
        ("unlock door with key", &["You unlock it."]),
        ("open door", &["The door swings open."]),
        ("enter door", &["You are in the lamp room."]),
        ("go through door", &["You don't see that here."]),
        ("climb stairs", &["You are on the beach."]),
        ("enter door", &["You are in the lamp room."]),
        ("enter stairs", &["You are on the beach."]),
    ] {
        assert_eq!(says(&mut game, line), said, "{line}");
    }
}

/// A chest and a box, each with its own key, both of which the player has.
/// Each hook of the chest prints its name, and verbs call its methods, put it
/// in a state, and say which it is in.
const LOCKS: &str = "\
use std::traits::lockable;
object ego { location = shore; }
object iron { words = \"iron\"; name = \"an iron key\"; location = ego; }
object brass { words = \"brass\"; name = \"a brass key\"; location = ego; }
object box : Lockable {
    words = \"box\"; location = shore; key = brass; description = \"A box.\";
}
object chest : Lockable {
    words = \"chest\"; location = shore; key = iron; description = \"A chest.\";
    method opened() { print(\"<opened>\"); }
    method closed() { print(\"<closed>\"); }
    method locked() { print(\"<locked>\"); }
    method unlocked() { print(\"<unlocked>\"); }
}
verb force { grammar = \"force\"; default { chest.open(); } }
verb slam { grammar = \"slam\"; default { chest.close(); } }
verb bolt { grammar = \"bolt\"; default { chest.lock(); } }
verb free { grammar = \"free\"; default { chest.unlock(); } }
verb make_locked { grammar = \"locked\"; default { chest.$open = false; chest.$locked = true; } }
verb make_shut { grammar = \"shut\"; default { chest.$open = false; chest.$locked = false; } }
verb make_open { grammar = \"opened\"; default { chest.$open = true; chest.$locked = false; } }
verb state {
    grammar = \"state\";
    default {
        if chest.$open && chest.$locked { print(\"both\"); }
        else if chest.$open { print(\"opened\"); }
        else if chest.$locked { print(\"locked\"); }
        else { print(\"shut\"); }
    }
}
room shore {}
";

/// Enters `line` with the chest in state `from`, and checks what the game
/// prints and the state it is in then.
fn expect(game: &mut Machine, from: &str, line: &str, said: &[&str], to: &str) {
    assert!(says(game, from).is_empty());
    assert_eq!(says(game, line), said, "{line}, {from}");
    assert_eq!(says(game, "state"), [to], "{line}, {from}");
}

#[test]
fn commands_open_close_lock_and_unlock() {
    let mut game = play(LOCKS);
    // It starts locked.
    assert_eq!(says(&mut game, "state"), ["locked"]);
    let wrong = "That doesn't work.";
    for (from, line, said, to) in [
        (
            "locked",
            "examine chest",
            &["A chest.", "It is shut."][..],
            "locked",
        ),
        (
            "shut",
            "examine chest",
            &["A chest.", "It is shut."],
            "shut",
        ),
        (
            "opened",
            "examine chest",
            &["A chest.", "It is open."],
            "opened",
        ),
        ("locked", "open chest", &["It is locked."], "locked"),
        (
            "shut",
            "open chest",
            &["You open it.", "<opened>"],
            "opened",
        ),
        ("opened", "open chest", &["It is open."], "opened"),
        ("locked", "close chest", &["It is shut."], "locked"),
        ("shut", "close chest", &["It is shut."], "shut"),
        (
            "opened",
            "close chest",
            &["You close it.", "<closed>"],
            "shut",
        ),
        (
            "locked",
            "unlock chest with iron",
            &["You unlock it.", "<unlocked>"],
            "shut",
        ),
        (
            "shut",
            "unlock chest with iron",
            &["It is not locked."],
            "shut",
        ),
        (
            "opened",
            "unlock chest with iron",
            &["It is not locked."],
            "opened",
        ),
        (
            "locked",
            "lock chest with iron",
            &["It is locked."],
            "locked",
        ),
        (
            "shut",
            "lock chest with iron",
            &["You lock it.", "<locked>"],
            "locked",
        ),
        (
            "opened",
            "lock chest with iron",
            &["You have to close it first."],
            "opened",
        ),
        // The box's key.
        ("locked", "unlock chest with brass", &[wrong], "locked"),
        ("shut", "unlock chest with brass", &[wrong], "shut"),
        ("opened", "unlock chest with brass", &[wrong], "opened"),
        ("locked", "lock chest with brass", &[wrong], "locked"),
        ("shut", "lock chest with brass", &[wrong], "shut"),
        ("opened", "lock chest with brass", &[wrong], "opened"),
    ] {
        expect(&mut game, from, line, said, to);
    }
    // None of it changed the box.
    assert_eq!(says(&mut game, "open box"), ["It is locked."]);
    assert_eq!(says(&mut game, "unlock box with iron"), [wrong]);
    assert_eq!(says(&mut game, "unlock box with brass"), ["You unlock it."]);
    assert_eq!(says(&mut game, "open box"), ["You open it."]);
}

#[test]
fn a_lock_needs_its_key_to_be_carried() {
    let mut game = play(LOCKS);
    assert_eq!(says(&mut game, "drop iron"), ["Dropped."]);
    for from in ["locked", "shut", "opened"] {
        for line in ["unlock chest with iron", "lock chest with iron"] {
            expect(&mut game, from, line, &["You aren't carrying that."], from);
        }
    }
}

#[test]
fn methods_change_the_state_once_and_say_nothing() {
    let mut game = play(LOCKS);
    // All that is printed is by the chest's own hooks.
    for (from, line, said, to) in [
        ("locked", "force", &["<unlocked>", "<opened>"][..], "opened"),
        ("shut", "force", &["<opened>"], "opened"),
        ("opened", "force", &[], "opened"),
        ("locked", "slam", &[], "locked"),
        ("shut", "slam", &[], "shut"),
        ("opened", "slam", &["<closed>"], "shut"),
        ("locked", "bolt", &[], "locked"),
        ("shut", "bolt", &["<locked>"], "locked"),
        ("opened", "bolt", &[], "opened"),
        ("locked", "free", &["<unlocked>"], "shut"),
        ("shut", "free", &[], "shut"),
        ("opened", "free", &[], "opened"),
    ] {
        expect(&mut game, from, line, said, to);
        // Again, nothing changes.
        assert!(says(&mut game, line).is_empty(), "{line} twice, {from}");
        assert_eq!(says(&mut game, "state"), [to], "{line} twice, {from}");
    }
}

#[test]
fn what_locks_itself_again_stays_shut() {
    let text = LOCKS.replace(
        "method unlocked() { print(\"<unlocked>\"); }",
        "method unlocked() { print(\"<unlocked>\"); self.lock(); }",
    );
    let mut game = play(&text);
    let again = ["<unlocked>", "<locked>"];
    expect(&mut game, "locked", "force", &again, "locked");
    let said = ["You unlock it.", "<unlocked>", "<locked>"];
    expect(
        &mut game,
        "locked",
        "unlock chest with iron",
        &said,
        "locked",
    );
    expect(&mut game, "shut", "force", &["<opened>"], "opened");
}

#[test]
fn unlocking_cannot_open_from_its_hook() {
    let text = LOCKS.replace(
        "method unlocked() { print(\"<unlocked>\"); }",
        "method unlocked() { self.open(); }",
    );
    let found = errors(&text);
    assert!(
        found.starts_with("error: method `unlocked` of object `chest` calls itself\n"),
        "{found}"
    );
    // It replaces what answers the player instead.
    let text = LOCKS.replace(
        "method unlocked() { print(\"<unlocked>\"); }",
        "method try_unlock() { Lockable::try_unlock(); if !$open { self.try_open(); } }",
    );
    let said = ["You unlock it.", "You open it.", "<opened>"];
    expect(
        &mut play(&text),
        "locked",
        "unlock chest with iron",
        &said,
        "opened",
    );
}

#[test]
fn objects_give_their_own_messages() {
    let mut game = play(
        "use std::traits::lockable; object ego { location = shore; } room shore {} \
         object iron { words = \"iron\"; name = \"an iron key\"; location = ego; } \
         object chest : Lockable { \
             words = \"chest\"; location = shore; key = iron; description = \"0\"; \
             open_text = \"1\"; shut_text = \"2\"; opens_text = \"3\"; closes_text = \"4\"; \
             locked_text = \"5\"; unlocked_text = \"6\"; unlocks_text = \"7\"; \
             locks_text = \"8\"; must_shut_text = \"9\"; }",
    );
    for (line, said) in [
        ("open chest", &["5"][..]),
        ("lock chest with iron", &["5"]),
        ("unlock chest with iron", &["7"]),
        ("unlock chest with iron", &["6"]),
        ("close chest", &["2"]),
        ("examine chest", &["0", "2"]),
        ("open chest", &["3"]),
        ("open chest", &["1"]),
        ("examine chest", &["0", "1"]),
        ("lock chest with iron", &["9"]),
        ("close chest", &["4"]),
        ("lock chest with iron", &["8"]),
    ] {
        assert_eq!(says(&mut game, line), said, "{line}");
    }
}

#[test]
fn something_openable_has_no_lock() {
    let mut game = play(
        "use std::traits::openable; object ego { location = shore; } room shore {} \
         object hatch : Openable { \
             words = \"hatch\"; location = shore; description = \"A hatch.\"; $open = true; }",
    );
    // This one starts open.
    for (line, said) in [
        ("examine hatch", &["A hatch.", "It is open."][..]),
        ("open hatch", &["It is open."]),
        ("close hatch", &["You close it."]),
        ("close hatch", &["It is shut."]),
        ("open hatch", &["You open it."]),
    ] {
        assert_eq!(says(&mut game, line), said, "{line}");
    }
}

#[test]
fn locks_are_saved_restored_and_restarted() {
    let mut game = play(LOCKS);
    let locked = game.save();
    says(&mut game, "force");
    let opened = game.save();
    game.restore(&locked);
    game.settle();
    game.printed();
    assert_eq!(says(&mut game, "state"), ["locked"]);
    assert_eq!(says(&mut game, "open chest"), ["It is locked."]);
    game.restore(&opened);
    game.settle();
    game.printed();
    assert_eq!(says(&mut game, "state"), ["opened"]);
    assert_eq!(
        says(&mut game, "close chest"),
        ["You close it.", "<closed>"]
    );
    game.restart();
    game.printed();
    assert_eq!(says(&mut game, "state"), ["locked"]);
}

/// A path with an open door, `DOOR`, and a locked one, `GATE`, that lead to
/// two rooms, each with a way back.
const DOORS: &str = "\
use std::traits::locked_door;
view ego_view { file = \"ego.agv\"; }
object ego { location = path; view = ego_view; x = 80; y = 140; }
object iron { words = \"iron\"; name = \"an iron key\"; location = ego; }
object brass { words = \"brass\"; name = \"a brass key\"; location = ego; }
object door : Door {
    words = \"door\"; location = path; description = \"A door.\";
    leads_to = hut; arrive_x = 30; arrive_y = 150;
}
object gate : LockedDoor {
    words = \"gate\"; location = path; description = \"A gate.\"; key = iron;
    leads_to = yard; arrive_x = 120; arrive_y = 100;
    method opened() { print(\"<opened>\"); }
    method closed() { print(\"<closed>\"); }
    method locked() { print(\"<locked>\"); }
    method unlocked() { print(\"<unlocked>\"); }
}
object stairs { words = \"stairs\"; location = hut; on traverse { ego.move_to(path, 60, 145); } }
verb leave { grammar = \"leave\"; default { ego.move_to(path, 61, 146); } }
verb force { grammar = \"force\"; default { gate.open(); } }
verb pass { grammar = \"pass\"; default { gate.traverse(); print(\"never\"); } }
verb state {
    grammar = \"state\";
    default {
        if gate.$open { print(\"open\"); } else { print(\"shut\"); }
        if gate.$locked { print(\"locked\"); } else { print(\"unlocked\"); }
    }
}
room path { on enter { print(\"path\"); } }
room hut { on enter { print(\"hut\"); } }
room yard { on enter { print(\"yard\"); } }
";

/// Where `ego` is standing.
fn stands(game: &Machine) -> (u8, u8) {
    (game.objects[0].x, game.objects[0].y)
}

#[test]
fn an_open_door_leads_to_its_room() {
    let mut game = play(DOORS);
    for line in ["enter door", "go through door"] {
        assert_eq!(says(&mut game, line), ["It is shut."], "{line}");
        assert_eq!(stands(&game), (80, 140), "{line}");
    }
    assert_eq!(says(&mut game, "examine door"), ["A door.", "It is shut."]);
    assert_eq!(says(&mut game, "open door"), ["You open it."]);
    assert_eq!(says(&mut game, "examine door"), ["A door.", "It is open."]);
    for line in ["enter door", "go through door"] {
        assert_eq!(says(&mut game, line), ["hut"], "{line}");
        assert_eq!(stands(&game), (30, 150), "{line}");
        // The way back is the game's own. The door stays open.
        assert_eq!(says(&mut game, "enter stairs"), ["path"]);
        assert_eq!(stands(&game), (60, 145));
    }
    assert_eq!(says(&mut game, "close door"), ["You close it."]);
    assert_eq!(says(&mut game, "enter door"), ["It is shut."]);
    // It has no lock.
    let said = says(&mut game, "unlock door with iron");
    assert_eq!(said, ["That doesn't work."]);
}

#[test]
fn a_locked_door_has_one_state_of_being_open() {
    let mut game = play(DOORS);
    for (line, said) in [
        ("state", &["shut", "locked"][..]),
        ("open gate", &["It is locked."]),
        ("enter gate", &["It is shut."]),
        ("unlock gate with brass", &["That doesn't work."]),
        ("unlock gate with iron", &["You unlock it.", "<unlocked>"]),
        // Unlocking it does not open it.
        ("enter gate", &["It is shut."]),
        ("state", &["shut", "unlocked"]),
        ("open gate", &["You open it.", "<opened>"]),
        ("state", &["open", "unlocked"]),
        ("examine gate", &["A gate.", "It is open."]),
        ("lock gate with iron", &["You have to close it first."]),
    ] {
        assert_eq!(says(&mut game, line), said, "{line}");
        assert_eq!(stands(&game), (80, 140), "{line}");
    }
    assert_eq!(says(&mut game, "enter gate"), ["yard"]);
    assert_eq!(stands(&game), (120, 100));
    assert_eq!(says(&mut game, "leave"), ["path"]);
    for (line, said) in [
        ("close gate", &["You close it.", "<closed>"][..]),
        ("lock gate with iron", &["You lock it.", "<locked>"]),
        ("enter gate", &["It is shut."]),
        ("force", &["<unlocked>", "<opened>"]),
        ("force", &[]),
        ("enter gate", &["yard"]),
    ] {
        assert_eq!(says(&mut game, line), said, "{line}");
    }
}

#[test]
fn a_game_takes_ego_through_a_door() {
    // Even one that is locked, which it leaves as it is. The handler ends
    // there.
    let mut game = play(DOORS);
    assert_eq!(says(&mut game, "pass"), ["yard"]);
    assert_eq!(stands(&game), (120, 100));
    assert_eq!(says(&mut game, "state"), ["shut", "locked"]);
}

#[test]
fn doors_are_saved_restored_and_restarted() {
    let mut game = play(DOORS);
    let locked = game.save();
    says(&mut game, "force");
    says(&mut game, "enter gate");
    let through = game.save();
    game.restore(&locked);
    game.settle();
    game.printed();
    assert_eq!(says(&mut game, "state"), ["shut", "locked"]);
    assert_eq!(says(&mut game, "enter gate"), ["It is shut."]);
    game.restore(&through);
    game.settle();
    game.printed();
    assert_eq!(stands(&game), (120, 100));
    assert_eq!(says(&mut game, "state"), ["open", "unlocked"]);
    says(&mut game, "leave");
    assert_eq!(says(&mut game, "enter gate"), ["yard"]);
    game.restart();
    assert_eq!(game.printed(), ["path"]);
    assert_eq!(stands(&game), (80, 140));
    assert_eq!(says(&mut game, "state"), ["shut", "locked"]);
}

#[test]
fn doors_need_ego_to_have_a_view_only_when_used() {
    let seen = "view ego_view { file = \"ego.agv\"; } room r {} \
                object ego { location = r; view = ego_view; x = 80; y = 140; } ";
    let unseen = "room r {} object ego { location = r; } ";
    for (module, name, key) in [
        ("door", "Door", ""),
        ("locked_door", "LockedDoor", "key = k; "),
    ] {
        let import = format!("use std::traits::{module}; ");
        let used = format!(
            "object k {{ words = \"k\"; name = \"a key\"; }} \
             object d : {name} {{ words = \"d\"; location = r; description = \"A door.\"; \
             {key}leads_to = r; arrive_x = 1; arrive_y = 150; }} "
        );
        for ego in [seen, unseen] {
            let mut game = play(&format!("{import}{ego}"));
            assert_eq!(says(&mut game, "enter"), ["I don't understand."]);
        }
        let mut game = play(&format!("{import}{used}{seen}"));
        assert_eq!(says(&mut game, "open d").len(), 1);
        let found = errors(&format!("{import}{used}{unseen}"));
        assert_eq!(found.matches("error: ").count(), 1, "{found}");
        let line = "ego.move_to(self.leads_to, self.arrive_x, self.arrive_y);";
        assert!(found.contains("--> std/traits/door.qv:"), "{found}");
        assert!(found.contains(line), "{found}");
        assert!(found.contains("--> game.qv:1:"), "{found}");
    }
}

#[test]
fn a_door_that_leads_off_the_screen_is_shown() {
    let (game, mut report) = check(&DOORS.replace("arrive_x = 120", "arrive_x = 200"));
    // It is found when the game is compiled for AGI.
    let game = game.unwrap();
    let views: Vec<_> = game.views.iter().map(|v| view::check(v).ok()).collect();
    report.diagnostics = lower(&game, &views).err().unwrap();
    let found = report.render();
    assert_eq!(found.matches("error: ").count(), 1, "{found}");
    let line = 1 + DOORS
        .lines()
        .position(|l| l.contains("arrive_x = 120"))
        .unwrap();
    assert!(found.contains(&format!("--> game.qv:{line}:")), "{found}");
    assert!(
        found.contains("note: `arrive_x` of object `gate` is used here\n"),
        "{found}"
    );
    assert!(found.contains("--> std/traits/door.qv:"), "{found}");
}
