#!/usr/bin/env python3
"""Plays plays.qv off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Compiles the game with target/debug/qvc, plays each script of keys on both at
once, and writes sheets of screenshots to target/plays: SCRIPT-scummvm.png and
SCRIPT-dosbox.png. INTERPRETERDIR and the programs needed are as for run.py.
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)) + "/..")
from emulators import main, view

SCRIPTS = {
    # Each reaction, with a picture at each end and once `ego` stands again.
    "ends": "F1 1 shot Return 4 shot Return .5 F1 1.5 shot Return 4 shot Return .5 "
            "F1 3 shot Return 3 shot Return .5 F1 1 shot Return 4 shot Return .5 shot",
    # F10 skips a reaction.
    "ends2": "F10 .3 F10 .3 F10 .3 F10 .3 F1 1.5 shot Return 4 shot Return .5 "
             "F1 1.2 shot Return 2 shot Return .5 shot "
             "F1 1 shot Return .3 shot Return .5 shot F10 .3 "
             "F1 1 shot Return .3 shot Return .3 shot Return .5 shot",
    "chain": "F10 .3 F10 .3 F10 .3 F10 .3 F10 .3 F10 .3 F10 .3 F1 1.5 shot "
             "Return 1.3 shot Return 1.3 shot Return 4 shot Return .5 shot F2 .4 shot "
             "Return",
    # The last cel stays as `ego` walks and turns, until F4 releases it; the
    # same after F8, which stops the play; then a new view, without the loop.
    "hold": "Left .5 F3 .1 shot 1.5 shot Return .5 shot Up .5 shot Left .5 shot F4 .3 shot "
            "Left .3 shot F3 .4 F8 1 shot F4 .3 shot F3 1.5 Return .2 drop .4 shot "
            "F2 .4 shot Return .3 F3 .4 shot",
    # Left with F10 during a play.
    "leave": "Left .3 Left .2 F6 1 F10 .8 shot Return 4 shot F2 .4 shot Return .3 "
             "Right .5 shot",
    # Saved during a held play with an arrow held, restarted, and restored
    # with it held: `ego` neither moves nor turns until the play has ended.
    "save": "Left .3 Left .2 F6 .5 +Up 1 -Up F2 .4 shot Return .2 SAVE 1 F9 .5 Return "
            "1.5 F2 .4 shot Return .3 +Up RESTORE .5 F2 .4 shot Return .5 Up .5 -Up "
            "F2 .4 shot Return 9 shot Return .5 F2 .4 shot Return",
    # The same, but Up is down all the time from before the save until after
    # the play has ended. As on a real keyboard, it stops repeating when
    # another key is pressed. Pressed again at the end, it walks `ego` north.
    "held": "Left .3 Left .2 F6 .5 +Up 1 F2 .4 shot Return .2 SAVE .5 RESTORE .5 "
            "F2 .4 shot Return 9 shot Return .3 F2 .4 shot Return .3 -Up .1 +Up .8 -Up "
            "F2 .4 shot Return",
}


def draw(out):
    # The standing cel is taller than the others.
    walk = lambda c: [(8, 14, c)] + [(8, 10, c)] * 3
    still = lambda colours: [(8, 12, c) for c in colours]
    view(out, "six.agv", [walk(1), walk(2), walk(3), walk(4),
                          still((5, 9, 10, 12)), still((13,)), still((11, 14))])
    view(out, "one.agv", [walk(8)])
    view(out, "gull.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]])
    # White, with a line `ego` cannot cross from (120, 90) to (120, 130).
    with open(f"{out}/wall.agp", "wb") as file:
        file.write(bytes([0xF0, 7, 0xF2, 0, 0xF6, 120, 90, 120, 130, 0xFF]))


main("plays", SCRIPTS, draw)
