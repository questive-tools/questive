#!/usr/bin/env python3
"""Plays the crab example off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Writes sheets of screenshots to target/crab, as for the other games here.
"""
import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)) + "/..")
from emulators import ROOT, main

SCRIPTS = {
    # Behind the crab's path, where it passes, there and back.
    "behind": "Return .5 shot 2.5 shot 1 shot 1 shot 4 shot 2 shot 2 shot",
    # Down into its path, and standing there: knocked right as it comes from
    # the left, once, and left as it comes back.
    "hit": "Return Down 1.2 Down 1.3 shot .2 shot .2 shot .2 shot .3 shot .3 shot 1 shot "
           "5 shot .3 shot .3 shot .5 shot 1 shot",
    # In front of its path, at the bottom edge.
    "front": "Return +Down 2.4 -Down 1 shot .5 shot .5 shot 4 shot 1 shot 1 shot",
    # Walking right into it, and the arrow held from before until after.
    "walk": "Return Down 1.2 Down .1 +Left .8 shot .3 shot .3 shot .3 shot .3 shot 1 shot -Left "
            ".3 shot",
    # Saved before they touch, and restored by a new process.
    "save": "Return Down 1.2 Down SAVE 2.5 shot RELAUNCH Return .3 shot RESTORE 1 shot 1 shot "
            "1 shot",
}


main("crab", SCRIPTS, source=f"{ROOT}/docs/examples/the-crab/crab.qv")
