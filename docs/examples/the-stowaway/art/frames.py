#!/usr/bin/env python3
"""Draws the PNG frames of the stowaway example.

The frames are original drawings made for Questive and are MIT licensed,
like the rest of the repository. They are drawn as rows of letters, as the
lighthouse keeper's are, whose script explains the format and encodes them.

    python3 frames.py               # writes sailor/ and barrel/ next to this file
    python3 frames.py --out DIR     # writes them in DIR instead

A frame that is already there with different contents is never replaced:
the script stops, changing nothing.
"""

import argparse
import importlib.util
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
KEEPER = HERE.parents[1] / "lighthouse-keeper" / "art" / "frames.py"
spec = importlib.util.spec_from_file_location("keeper_frames", KEEPER)
keeper = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(keeper)

# Walking right: the arms swing, and the legs stride and pass.
HEAD = ["..www..", "..www..", "..ssk..", "..sss.."]
SWING = ["..bbb..", ".bbbbb.", "sbwwwb.", "..bbbs.", "..bbb.."]
PASS = ["..bbb..", "..bbb..", "..bwb..", "..bsb..", "..bbb.."]
STRIDE_LEGS = ["..www..", ".ww.ww.", ".w...w.", "kk...kk"]
PASS_LEGS = ["..www..", "...ww..", "...w...", "..kkk.."]
CROSS_LEGS = ["..www..", "..www..", ".w..w..", ".k..kk."]
# Standing: turned towards the player, hands on hips and feet apart. No step
# of the walk looks like it.
STAND = [
    "..www..",
    ".wwwww.",
    ".sksks.",
    "..sss..",
    "..bbb..",
    ".bbwbb.",
    "b.bwb.b",
    ".sbbbs.",
    "..bbb..",
    "..www..",
    ".ww.ww.",
    ".w...w.",
    "kk...kk",
]
RIGHT = [
    STAND,
    HEAD + SWING + STRIDE_LEGS,
    HEAD + PASS + PASS_LEGS,
    HEAD + SWING + CROSS_LEGS,
    HEAD + PASS + PASS_LEGS,
]
LEFT = [STAND] + [[row[::-1] for row in cel] for cel in RIGHT[1:]]

# Walking towards the player and away: one arm and leg forward, then the
# other. These loops have two steps, not four.
FRONT = ["..www..", ".wwwww.", ".sksks.", "..sss.."]
BACK = ["..www..", ".wwwww.", ".wwwww.", "..sss.."]
STEP = [
    "..bbb..",
    ".bbbbb.",
    "sbbbbb.",
    "..bbbb.",
    "..bbbs.",
    "..www..",
    "..w.w..",
    "..w.k..",
    ".kk....",
]
OTHER = [row[::-1] for row in STEP]
DOWN = [STAND, FRONT + STEP, FRONT + OTHER]
# From behind, the jumper's white collar does not show.
STAND_BACK = [row.replace("w", "b") for row in STAND[4:9]] + STAND[9:]
UP = [BACK + STAND_BACK, BACK + STEP, BACK + OTHER]

SAILOR = [RIGHT, LEFT, DOWN, UP]

# A barrel, which has nothing to animate.
BARREL = [
    [
        [
            ".nnnnn.",
            "nnknknn",
            "ggggggg",
            "nnknknn",
            "nnknknn",
            "nnknknn",
            "ggggggg",
            "nnknknn",
            ".nnnnn.",
        ]
    ]
]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--out", type=Path, default=HERE)
    out = parser.parse_args().out
    files = {
        out / view / name: data
        for view, loops in (("sailor", SAILOR), ("barrel", BARREL))
        for name, data in keeper.frames(loops).items()
    }
    changed = [p for p, data in files.items() if p.exists() and p.read_bytes() != data]
    if changed:
        for path in changed:
            print(f"{path}: differs from the drawing", file=sys.stderr)
        sys.exit("nothing was written")
    for path, data in files.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)


if __name__ == "__main__":
    main()
