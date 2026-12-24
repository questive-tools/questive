#!/usr/bin/env python3
"""Draws the PNG frames of the squall example.

The frames are original drawings made for Questive and are MIT licensed,
like the rest of the repository. Loops 0 to 3 are the stowaway's sailor,
from that example's script. Loops 4 and 5, a gust blowing him over, and the
gull, are drawn here in the same way.

    python3 frames.py               # writes sailor/ and gull/ next to this file
    python3 frames.py --out DIR     # writes them in DIR instead

A frame that is already there with different contents is never replaced:
the script stops, changing nothing.
"""

import argparse
import importlib.util
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
STOWAWAY = HERE.parents[1] / "the-stowaway" / "art" / "frames.py"
spec = importlib.util.spec_from_file_location("stowaway_frames", STOWAWAY)
stowaway = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(stowaway)

# Facing right and blown back to the left: he throws up his arms, falls,
# sits on the sand and gets up. Every cel is as wide as his steps, so he
# fits wherever he can walk.
BLOWN = [
    [
        "www....",
        "www....",
        "ssk..s.",
        "sss.bs.",
        ".bbbb..",
        ".bbbb..",
        ".bwwbs.",
        "..bbb..",
        "..bbb..",
        "..www..",
        "..wwww.",
        "..w..ww",
        ".kk..kk",
    ],
    [
        "www....",
        "www...s",
        "ssk..b.",
        "sssbbb.",
        ".bbbb..",
        ".bwwbbs",
        "..bbb..",
        "..wwwww",
        "...w..w",
        "...w.kk",
        "..kk...",
    ],
    [
        ".www...",
        ".www...",
        ".ssk...",
        ".sss...",
        ".bbb...",
        "bbwbb..",
        "sbbb.s.",
        ".bbwwwk",
        ".wwwwwk",
    ],
    [
        "..www..",
        "..www..",
        "..ssk..",
        "..sss..",
        ".bbbb..",
        ".bwwbb.",
        ".bbb.s.",
        "..bbb..",
        "..wwww.",
        ".ww..w.",
        "kk..kk.",
    ],
]
SAILOR = stowaway.SAILOR + [BLOWN, [[row[::-1] for row in cel] for cel in BLOWN]]


# A gull seen from the side, flying right, and its mirror image, flying left.
# It beats its wings up, level, down and level. Every cel is the same size, so
# that nothing the gull meets can push it about.
FLYING = [
    [
        "..kw......",
        "..lww.....",
        "...www.ww.",
        "w.wwwwwwky",
        ".wwwwwww..",
        "..........",
    ],
    [
        "..........",
        "..........",
        "kll....ww.",
        "wwllwwwwky",
        ".wwwwwww..",
        "..........",
    ],
    [
        "..........",
        "..........",
        ".......ww.",
        "w.wwwwwwky",
        ".wwllwww..",
        "..kll.....",
    ],
]
FLYING.append(FLYING[1])
GULL = [FLYING, [[row[::-1] for row in cel] for cel in FLYING]]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--out", type=Path, default=HERE)
    out = parser.parse_args().out
    files = {
        out / view / name: data
        for view, loops in (("sailor", SAILOR), ("gull", GULL))
        for name, data in stowaway.keeper.frames(loops).items()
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
