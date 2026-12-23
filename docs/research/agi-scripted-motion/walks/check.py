#!/usr/bin/env python3
"""Plays walks.qv off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Compiles the game with target/debug/qvc, plays each script of keys on both at
once, and writes sheets of screenshots to target/walks: SCRIPT-scummvm.png and
SCRIPT-dosbox.png. INTERPRETERDIR and the programs needed are as for run.py.
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)) + "/..")
from emulators import main, view

SCRIPTS = {
    "ends": "F1 2.2 shot Return .2 F1 3.3 shot Return .2 F1 2.2 shot Return .2 "
            "F1 2 shot Return .2 F1 1 shot Return .2 F1 1 shot Return .2 "
            "F1 1 shot Return .2 F1 1.2 shot Return .2 F1 1 shot Return .2 "
            "F1 1.8 shot Return",
    # Walks chained under one hold; then the right arrow held during a walk.
    "chain": "F3 .8 shot Return .8 shot Return .8 shot Return .4 F2 .4 shot "
             "Return .3 F4 .3 +Right 1 F2 .4 shot Return 3 shot Return 1 "
             "-Right F2 .4 shot Return",
    # A walk begun by a command; one stopped by F8; one left by F6.
    "cancel": "drop .5 shot Return .3 F2 .4 shot Return 2 shot Return .3 "
              "F4 .8 F8 .4 F2 .4 shot Return .8 F2 .4 shot Return .3 "
              "F4 .4 F6 .8 shot Return 2.5 F2 .4 shot Return",
    # Saved during a walk, which ends; restarted; restored, and ends again.
    "save": "F4 .3 SAVE 4 shot Return .3 F9 .5 Return 1.5 F2 .4 shot Return "
            ".3 RESTORE 5 shot Return .3 F2 .4 shot Return",
}


def draw(out):
    plain = lambda colours: [[(8, 12, c)] * 4 for c in colours]
    view(out, "small.agv", plain((1, 2, 3, 4)))
    view(out, "six.agv", plain((1, 2, 3, 4)) + [[(8, 12, 5)], [(8, 12, 6)]])
    view(out, "wide.agv", [[(8, 12, 1), (12, 12, 1), (8, 12, 1), (8, 12, 1)]]
         + plain((2, 3)) + [[(8, 12, 4), (11, 12, 4)]])
    view(out, "gull.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]])
    # White, with a line `ego` cannot cross from (120, 90) to (120, 130).
    with open(f"{out}/wall.agp", "wb") as file:
        file.write(bytes([0xF0, 7, 0xF2, 0, 0xF6, 120, 90, 120, 130, 0xFF]))


main("walks", SCRIPTS, draw)
