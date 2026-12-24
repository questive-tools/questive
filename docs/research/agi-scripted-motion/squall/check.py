#!/usr/bin/env python3
"""Plays the squall example off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Writes sheets of screenshots to target/squall, as for the other games here.
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)) + "/..")
from emulators import ROOT, main

SCRIPTS = {
    # Facing right, left, down and up; standing.
    "stand": "Return .5 shot F4 .1 shot .2 shot .2 shot .8 shot Left .4 Left .3 F4 .3 shot 1 shot "
             "Down .3 Down .3 F4 .3 shot 1 shot Up .3 Up .3 F4 .3 shot 1 shot",
    # Walking on into it, F4 again and again, and an arrow held from before
    # until after. Then against the rock, facing left on its left.
    "walk": "Return .5 Left 1 F4 .3 shot 1 shot F4 .1 F4 .1 F4 .1 F4 .1 shot 1.2 shot "
            "+Left .8 F4 .3 shot 1.5 shot -Left .3 Right 5 shot Left .2 Left .3 F4 .3 shot 1 shot",
    # Into the cove, blown against the edge it was entered by, three times.
    "cove": "Return .5 Down .9 Down .2 Right 8.6 Right .3 shot F4 1.3 shot F4 1.3 shot "
            "F4 1.3 shot Return .3 shot Return 1 shot Return .5 F4 1.3 shot Return 1 shot",
    # The gull turns at each end, also during a gust. It starts again from the
    # left in the cove, and on the beach. Messages stop it and everything else.
    "gull": "Return 1 shot 2 shot 2 shot 2 shot F4 .3 shot .3 shot 1 shot 3 shot 3 shot "
            "Down .9 Down .2 Right 8.6 Right .3 shot 2 shot 3 shot +Left .5 -Left 1.5 shot",
    # Saved while it flies, and restored by a new process.
    "save": "Return 1 SAVE 2 shot RELAUNCH Return .3 shot RESTORE 1 shot 6 shot",
}


main("squall", SCRIPTS, source=f"{ROOT}/docs/examples/the-squall/squall.qv")
