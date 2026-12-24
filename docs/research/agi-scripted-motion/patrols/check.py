#!/usr/bin/env python3
"""Plays patrols.qv off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Writes sheets of screenshots to target/patrols, as for the other games here.
Each report must be the one its script expects.
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)) + "/..")
from emulators import main, view

NEXT = "F1 {} F2 .4 shot Return .2 "

SCRIPTS = {
    # s, how many walks ended, b1 if the last was blocked, the way the crab
    # faces, n1 e2 s3 w4, and where it is.
    # 1 e2 60 60, 2 s3 46 90, 3 w4 1 90, 4 n1 1 20, 5 e2 146 110, 6 e2 146 110.
    "ends": NEXT.format(4) * 6,
    # 7 b1 e2, against the line; 8 b1 w4 101 140; 9 the wide one, b1 e2, and
    # again b0 w4 at 20; 10 the ghost, b1 e2 0 0; 11 b0 w4 80 60; 12 n0.
    "blocks": "F10 .3 " + NEXT.format(5) + NEXT.format(2) + NEXT.format(14)
              + NEXT.format(1.5) + "F1 1.5 F3 5 F2 .4 shot Return .2 "
              + "F1 1.5 F4 2 F2 .4 shot Return .2",
    # The order the handlers ran in, first to last, 1 for ego, 2 for the
    # wide one and 3 for the crab, and 10 more if the player had control.
    # 13 1 12 13, 14 2 3 1, as ego is held to the end, 15 1 12 13, and 16 the
    # wide one at the right edge, b0 e2 148 50, 12 13 12.
    "together": "F10 .3 F10 .3 " + NEXT.format(4) + NEXT.format(5) + NEXT.format(5)
                + NEXT.format(3),
    # Views of one, two, three, four and six loops, from the top: each loop has
    # a colour. Going right, left, down and up.
    "loops": "F8 1.2 shot 2 shot 2 shot F3 2 shot F4 1 shot",
    # Out of the room on the way, and back: 0 0, then nothing ended.
    "leave": "F1 .8 F6 1 shot Return 3 shot F6 1.2 F2 .4 shot Return",
    # Saved on the way, restored by a new process: 1 e2 60 60 again.
    "save": "F1 .5 SAVE 5 F2 .4 shot Return RELAUNCH F2 .4 shot Return .2 RESTORE 5 "
            "F2 .4 shot Return",
    # Restarted on the way: n0, then and later.
    "restart": "F1 .6 F9 .5 Return 5 F2 .4 shot Return",
}


def draw(out):
    loops = [[(8, 10, c)] * 2 for c in (1, 2, 4, 5, 6, 14)]
    for count in (1, 2, 3, 4, 6):
        view(out, f"v{count}.agv", loops[:count])
    view(out, "wide.agv", [[(w, 8, c) for w in (5, 12, 8)] for c in (9, 10)])
    # Sand, with a block line at column 100 from row 120 down.
    with open(f"{out}/sand.agp", "wb") as file:
        file.write(bytes([0xF0, 0, 0xF2, 0, 0xF6, 100, 120, 100, 167, 0xFF]))


if __name__ == "__main__":
    main("patrols", SCRIPTS, draw)
