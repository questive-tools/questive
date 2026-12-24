#!/usr/bin/env python3
"""Plays touches.qv off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Writes sheets of screenshots to target/touches, as for the other games here.
Each report must be the one its script expects.
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)) + "/..")
from emulators import main, view

F = "F2 .4 shot Return .3 "

SCRIPTS = {
    # 0 1 0 1 1 0 1 0 0 0 1 1 ghost 0; the same after a wider loop; with the
    # wider view, 1 for the first and the ninth too; and the same after
    # `ego`'s own view for a moment, and the wider one again.
    "ring": "2 " + F + "F3 .4 shot 3 " + F + "F4 1 " + F + "F6 .3 F4 1 " + F,
    # At 2 pixels in each cycle, as fast as `ego` is knocked away, then at 1
    # and at 4: at each, 1 touch and 1 hit by the time it has passed, and
    # ego at 78, 86 and 94.
    "road": "F10 6 " + F + "F1 12 " + F + "F3 2.5 " + F,
    # 1 touch, 1 hit and ego at 62.
    "middle": "F10 .5 F4 2 " + F,
    # 1, still 1 after 9 cycles apart, 2 after 10, and 2 after 9 again.
    "gap": "F10 .3 F10 1 " + F + "F1 3 " + F + "F3 3 " + F + "F1 3 " + F,
    # 0 1 12 3 1: the walk's end, whose handlers still have no control, then
    # the first object, which takes it again, the second, and the end of the
    # walk back. Then 3 1 2 3 1.
    "order": "F10 .3 F10 .3 F10 .5 F1 4 " + F + "F3 3 " + F,
    # 1, and then 2.
    "gate": "F10 .3 F10 .3 F10 .3 F10 1 " + F + "F10 .5 F10 1 " + F,
    # Restored in a new process, still touching: as at first, twice.
    "save": "2 " + F + "SAVE 5 " + "RELAUNCH F4 1 RESTORE 5 " + F,
    # As at first.
    "restart": "2 F4 1 F9 .5 Return 5 " + F,
}


def draw(out):
    loop = [(7, 12, 12)] * 2
    view(out, "hero.agv", [loop] * 4 + [[(10, 12, 14)] * 3] * 2)
    view(out, "cloak.agv", [[(20, 12, 13)] * 2] * 4)
    view(out, "sixteen.agv", [[(16, 3, 9)] * 2])
    view(out, "wider.agv", [[(16, 3, 10), (25, 3, 10)]])
    view(out, "narrower.agv", [[(16, 3, 11), (9, 3, 11)]])
    with open(f"{out}/sand.agp", "wb") as file:
        file.write(b"\xff")


if __name__ == "__main__":
    main("touches", SCRIPTS, draw)
