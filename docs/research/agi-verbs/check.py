#!/usr/bin/env python3
"""Types at commands.qv, and at the keeper's chest example, off screen on
ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Compiles both games with target/debug/qvc, plays each script on both
interpreters at once, and writes sheets of screenshots to target/commands and
target/chest: SCRIPT-scummvm.png and SCRIPT-dosbox.png. INTERPRETERDIR and the
programs needed are as for ../agi-scripted-motion/run.py.
"""
import os
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE + "/../agi-scripted-motion")
from emulators import main


def typed(*lines, key=""):
    """Types each line, with `key` pressed just before Enter, takes a picture
    of the response, and dismisses it."""
    steps = []
    for line in lines:
        steps += [" ".join("space" if c == " " else c for c in line)]
        steps += [f"+{key} +Return .1 -{key} -Return" if key else "Return"]
        steps += [".6 shot Return .4"]
    return " ".join(steps)


COMMANDS = {
    "verbs": typed("look", "look around", "look at the box", "look chest", "look gem",
                   "unlock chest with key", "unlock chest with gem", "unlock gem with gem",
                   "light light", "light chest", "take cover", "take light"),
    "misses": typed("examine xyzzy", "look at chest xyzzy", "look at", "examine around",
                    "unlock chest", "chest", "drop key", "unlock chest with key",
                    "get key", "unlock box with key", "i", "look"),
    # F1 removes the chest, and F2 puts it back and takes the key away.
    "together": typed("examine chest", key="F1") + " " + typed("examine chest") + " "
                + typed("unlock chest with key", key="F2") + " " + typed("examine chest") + " "
                # F3 leaves, so nothing answers the line: only the cove does.
                + typed("look", key="F3") + " shot " + typed("examine gem", "examine box")
                + " F3 .6 " + typed("go") + " shot",
}
CHEST = {
    "chest": ".5 shot Return .4 " + typed(
        "look", "look at chest", "take chest", "light light", "light lantern",
        "unlock chest with key", "take key", "open box with key", "look around",
        "drop light", "light light"),
}

if __name__ == "__main__":
    if sys.argv[1] == "--play":
        chest = sys.argv[2] in CHEST
        main("chest" if chest else "commands", CHEST if chest else COMMANDS)
        sys.exit()
    names = sys.argv[2:]
    for game, scripts, source in (
            ("commands", COMMANDS, HERE + "/commands.qv"),
            ("chest", CHEST, HERE + "/../../examples/the-keepers-chest/chest.qv")):
        wanted = [name for name in names if name in scripts]
        if wanted or not names:
            sys.argv[2:] = wanted
            main(game, scripts, source=source)
