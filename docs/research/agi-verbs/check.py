#!/usr/bin/env python3
"""Types at commands.qv, responses.qv, rooms.qv and the keeper's chest example,
off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Compiles the games with target/debug/qvc, plays each script on both
interpreters at once, and writes sheets of screenshots to target/commands,
target/responses, target/rooms and target/chest: SCRIPT-scummvm.png and
SCRIPT-dosbox.png. INTERPRETERDIR and the programs needed are as for
../agi-scripted-motion/run.py.

Run it with nothing else going on: on a busy machine, a shortcut and Enter that
are pressed together may be read in different cycles, and get other responses.
"""
import os
import subprocess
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
RESPONSES = {
    "responds": typed("unlock chest with iron", "unlock chest with stick",
                      "unlock iron with brass", "unlock chest with chest", "open iron")
                # The default runs once, and its count and the handler's are kept.
                + " " + typed("unlock chest with brass") + " shot Return .4 "
                + typed("unlock chest with iron", key="F1") + " "
                + typed("unlock chest with brass", key="F2") + " "
                + typed("open chest") + " shot " + typed("open brass"),
    # push starts no message, so the next line is typed during its walk.
    "hold": typed("ask") + " p u s h space r o c k Return "
            + typed("ask", "poke rock", "ask") + " 7 " + typed("ask"),
}
ROOMS = {
    "rooms": typed("examine ring") + " " + typed("examine rock") + " shot Return .4 "
             + typed("look", "look", "hit rock with ring") + " "
             # The default runs once, and the bindings of both are kept.
             + typed("hit crab with ring") + " shot Return .4 "
             + typed("examine crab", key="F1") + " " + typed("hit rock with ring", key="F2") + " "
             # The cave's area, and no command run twice.
             + typed("take shell") + " shot Return .4 " + typed("leave") + " shot "
             + typed("look", "examine ring", "examine shell", "examine rock", "leave"),
    # What was named is taken and dropped, and drawn at ego's feet.
    "carry": typed("take rock", "drop shell", "take shell") + " shot Return .4 shot "
             + typed("take shell", "take crab") + " shot Return .4 shot "
             + typed("drop shell") + " shot Return .4 shot " + typed("drop ring") + " "
             + typed("drop crab") + " shot Return .4 shot",
    # The same, with the sentences added to take and drop.
    "added": typed("pick up rock", "put shell down", "pick up shell") + " shot Return .4 shot "
             + typed("get hold of shell", "get hold of the crab") + " shot Return .4 shot "
             + typed("put ring down", "put the shell down") + " shot Return .4 shot "
             + typed("pick up", "drop crab") + " shot Return .4 shot",
}
CHEST = {
    "chest": ".5 shot Return .4 " + typed(
        "look", "look at chest", "take chest", "examine light", "light light",
        "light lantern", "unlock chest with key", "unlock chest with lantern", "take key",
        "open box with key", "open box with key", "look at chest", "light key",
        "look", "put down key")
        + " shot Return .4 " + typed("examine lantern") + " shot Return",
}
GAMES = {
    "commands": (COMMANDS, HERE + "/commands.qv"),
    "responses": (RESPONSES, HERE + "/responses.qv"),
    "rooms": (ROOMS, HERE + "/rooms.qv"),
    "chest": (CHEST, HERE + "/../../examples/the-keepers-chest/chest.qv"),
}

if __name__ == "__main__":
    if sys.argv[1] == "--play":
        for game, (scripts, source) in GAMES.items():
            if sys.argv[2] in scripts:
                main(game, scripts, source=source)
        sys.exit()
    names = sys.argv[2:]
    if names and any(set(names) <= set(scripts) for scripts, _ in GAMES.values()):
        for game, (scripts, source) in GAMES.items():
            if names[0] in scripts:
                main(game, scripts, source=source)
        sys.exit()
    # Each game's scripts at the same time.
    wanted = [[name for name in scripts if not names or name in names]
              for scripts, _ in GAMES.values()]
    runs = [subprocess.Popen([sys.executable, *sys.argv[:2], *some]) for some in wanted if some]
    sys.exit(max([run.wait() for run in runs]))
