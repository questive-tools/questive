#!/usr/bin/env python3
"""Plays reactions.qv off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Writes sheets of screenshots to target/reactions, as for the other games here.
Each report must be the one its script expects.
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)) + "/..")
from emulators import main, view

NEXT = "F1 1.4 F2 .4 shot Return .2 "
LAST = "F1 {} F2 .4 shot Return .2 "
# Turns `ego`, stops it, plays a view's last loop, and releases it.
TURNS = " ".join(f"{way} .15 {way} .15 F8 .6 shot F4 .3 shot" for way in
                 ("Right", "Left", "Down", "Up"))

SCRIPTS = {
    # The logs, last end first, and `ego`'s column, with h0 c1 b0:
    # 1 43210 x20, 2 21431 x26, 3 43210 x20 (its play's events, after 1 and 2),
    # 4 10000 x20, 5 to 7 43210 x20, 8 10000 in the cave.
    "events": NEXT * 8,
    # 9 21433 x40, 10 43213 x30, 11 21430 x40, 12 21430 x44,
    # 13 21430 x40, 14 43210 b1 x0.
    "holds": "F10 .3 F1 .3 " + LAST.format(3) + LAST.format(4.5) + LAST.format(3)
             + LAST.format(3) + LAST.format(3) + LAST.format(2),
    # Views of one to six loops: each loop has a colour, and the standing cel
    # is taller. One loop: always 0. Two and three: 0, then 1 for the rest.
    # Four or more: 0, 1, 2 and 3.
    "loops1": " ".join(["F3 .3 " + TURNS] * 3),
    "loops2": "F3 .1 F3 .1 F3 .1 " + " ".join(["F3 .3 " + TURNS] * 3),
    # A walk and a play saved together, which end; then restored by a new
    # process, where they end again in the same place.
    "save": "F6 1 SAVE 8 F2 .4 shot Return RELAUNCH F2 .4 shot Return .2 RESTORE 8 "
            "F2 .4 shot Return",
    # Restarted during a hold: control, and nothing logged, then or later.
    "restart": "F6 1 F2 .4 shot Return .2 F9 .5 Return 1.5 F2 .4 shot Return .2 "
               "Right 1 Right 6 F2 .4 shot Return",
    # A command typed during a hold, whose handler stops both.
    "typed": "F6 1 drop .5 shot Return .4 F2 .4 shot Return .2 Left .5 Left 6 F2 .4 "
             "shot Return",
    # A room change in the block that starts the reaction.
    "leave": "F8 1 F2 .4 shot Return .2 Right .5 Right 6 F2 .4 shot Return",
}


def draw(out):
    # The standing cel of each loop is taller than the others.
    loops = [[(8, 14, c)] + [(8, 10, c)] * 3 for c in (1, 2, 3, 4, 5)]
    for count in range(1, 6):
        view(out, f"v{count}.agv", loops[:count])
    view(out, "v6.agv", loops + [[(8, 12, 6)]])
    view(out, "gull.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]])
    with open(f"{out}/sand.agp", "wb") as file:
        file.write(b"\xff")


main("reactions", SCRIPTS, draw)
