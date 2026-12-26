//! Plays small games that use the built-in library on the test machine.

use std::io;
use std::path::PathBuf;

use crate::agi::lower::lower;
use crate::agi::sim::Machine;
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
        &mut |_: &std::path::Path, _: &str| unreachable!("the game has no resources"),
    )
}

/// Starts a game whose `ego` has no view.
pub fn play(text: &str) -> Machine {
    let (game, report) = check(text);
    assert!(report.diagnostics.is_empty(), "{}", report.render());
    let resources = lower(&game.unwrap(), &[]).unwrap();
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
}
