#!/usr/bin/env python3
"""Measures what the parts of a library of verbs and traits would cost a game.

    python3 cost.py

Compiles small games that use the prototype in lib, and games written without
it, with target/debug/qvc, in target/library, and prints the sizes of what they
compile to. Exits with status 1 if a game with the library is not the same,
byte for byte, as one with the same code written out in it.
"""
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(HERE + "/../../..")
OUT = ROOT + "/target/library"
VERBS = ("look", "examine", "open", "close", "lock", "unlock", "traverse")

START = """object ego { location = shore; view = ego_view; x = 80; y = 140; }
view ego_view { file = "ego.agv"; }
room shore { on enter { print("You are on the shore."); } }
object brass { name = "a brass key"; words = "brass"; location = ego; }
"""
FILLED = {
    "": "",
    "Described": 'description = "It is a box.";',
    "Openable": 'description = "It is a box.";',
    "Lockable": 'description = "It is a box."; key = brass;',
    "Door": 'description = "It is a box."; leads_to = shore; arrive_x = 80; arrive_y = 140;',
    "LockedDoor": 'description = "It is a box."; key = brass; leads_to = shore; '
                  "arrive_x = 80; arrive_y = 140;",
}


def compiled(text):
    """Compiles a game, and returns its files."""
    with open(OUT + "/game.qv", "w") as file:
        file.write(text)
    subprocess.run([ROOT + "/target/debug/qvc", "--force", OUT + "/game.qv", "-o", OUT + "/game"],
                   check=True)
    return {name: open(f"{OUT}/game/{name}", "rb").read() for name in os.listdir(OUT + "/game")}


def sizes(files):
    """The bytes of logic 0, of its code, and of WORDS.TOK."""
    entry = files["LOGDIR"]
    at = (entry[0] & 15) << 16 | entry[1] << 8 | entry[2]
    header = files["VOL.0"][at:at + 7]
    return (int.from_bytes(header[3:5], "little"), int.from_bytes(header[5:7], "little"),
            len(files["WORDS.TOK"]))


def uses(modules):
    return "".join(f"use lib::{module};\n" for module in modules)


def boxes(trait, count):
    has = f" : {trait}" if trait else ""
    return "".join(f'object box_{n}{has} {{ words = "box{chr(97 + n)}"; location = shore; '
                   f"{FILLED[trait]} }}\n" for n in range(count))


def verbs(*names):
    """The library's own source of its verbs, for a game to have as its own."""
    return "".join(open(f"{HERE}/lib/verbs/{name}.qv").read() for name in names)


# A locked chest with the code of Lockable, Openable and Described in it: what
# each method of a trait that another replaces does is written where it is called.
WRITTEN_OUT = """object chest {
    words = "chest"; location = shore;
    on examine { self.describe(); }
    var $open = false;
    on open { self.try_open(); }
    on close { self.try_close(); }
    method try_close() { if $open { self.close(); } else { print("It is shut."); } }
    method close() {
        if $open { $open = false; print("You close it."); self.closed(); }
    }
    method opened() {}
    method closed() {}
    method describe() {
        { print("It is a chest."); }
        if $open { print("It is open."); } else { print("It is shut."); }
    }
    var $locked = true;
    on unlock(brass) { self.try_unlock(); }
    on lock(brass) { self.try_lock(); }
    method try_open() {
        if $locked { print("It is locked."); }
        else { if $open { print("It is open."); } else { self.open(); } }
    }
    method try_unlock() { if $locked { self.unlock(); } else { print("It is not locked."); } }
    method try_lock() {
        if $open { print("You have to close it first."); }
        else if $locked { print("It is locked."); }
        else { self.lock(); }
    }
    method unlock() {
        if $locked { $locked = false; print("You unlock it."); self.unlocked(); }
    }
    method lock() {
        if !$locked && !$open { $locked = true; print("You lock it."); self.locked(); }
    }
    method open() {
        $locked = false;
        { if !$open { $open = true; print("You open it."); self.opened(); } }
    }
    method unlocked() {}
    method locked() {}
}
"""

# One with the same answers, as an author would write it for this chest alone.
BY_HAND = """object chest {
    words = "chest"; location = shore;
    var $open = false;
    var $locked = true;
    on examine {
        print("It is a chest.");
        if $open { print("It is open."); } else { print("It is shut."); }
    }
    on open {
        if $locked { print("It is locked."); }
        else if $open { print("It is open."); }
        else { $open = true; print("You open it."); }
    }
    on close {
        if $open { $open = false; print("You close it."); } else { print("It is shut."); }
    }
    on unlock(brass) {
        if $locked { $locked = false; print("You unlock it."); }
        else { print("It is not locked."); }
    }
    on lock(brass) {
        if $open { print("You have to close it first."); }
        else if $locked { print("It is locked."); }
        else { $locked = true; print("You lock it."); }
    }
}
"""


def show(what, files):
    logic, code, words = sizes(files)
    print(f"  {what:28} logic 0: {logic}, of it code: {code}, words: {words}")


def main():
    if os.path.exists(OUT):
        shutil.rmtree(OUT)
    shutil.copytree(HERE + "/lib", OUT + "/lib")
    shutil.copy(ROOT + "/docs/tutorial/11-under-lock-and-key/art/ego.agv", OUT)

    print("One box without traits, with modules imported and nothing in them used:")
    show("nothing", compiled(START + boxes("", 1)))
    for verb in VERBS:
        show(f"verbs::{verb}", compiled(uses([f"verbs::{verb}"]) + START + boxes("", 1)))
    show("every verb", compiled(uses(f"verbs::{verb}" for verb in VERBS) + START + boxes("", 1)))
    for trait in list(FILLED)[1:]:
        module = re.sub("(?<!^)([A-Z])", r"_\1", trait).lower()
        show(f"traits::{module}", compiled(uses([f"traits::{module}"]) + START + boxes("", 1)))

    print("With every module imported, code in logic 0 for each more box that has a trait:")
    everything = uses([f"verbs::{verb}" for verb in VERBS] + ["traits::locked_door"])
    for trait in FILLED:
        one, ten = (sizes(compiled(everything + START + boxes(trait, n))) for n in (1, 10))
        print(f"  {trait or 'none':28} {(ten[1] - one[1]) / 9:.0f}")

    print("A game with one locked chest:")
    chest = ('object chest : Lockable { words = "chest"; location = shore; '
             'description = "It is a chest."; key = brass; }\n')
    order = verbs("examine", "open", "close", "unlock", "lock")
    library = compiled(uses(["traits::lockable"]) + START + chest)
    written = compiled(order + START + WRITTEN_OUT)
    show("with the library", library)
    show("the same code written out", written)
    show("written by hand", compiled(order + START + BY_HAND))
    if library != written:
        sys.exit("the library's game is not the same as the one written out")
    print("  The first two are the same, byte for byte.")


if __name__ == "__main__":
    main()
