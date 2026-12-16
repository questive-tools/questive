#!/usr/bin/env python3
"""Draws the PNG frames of the lighthouse keeper example.

The frames are original drawings made for Questive and are MIT licensed,
like the rest of the repository. An artist would draw frames like these in
a paint program; they are drawn here as rows of letters so that the
drawing can be reviewed as text, and this script is the source of the
artwork.

    python3 frames.py    # writes keeper/ and gull/ next to this file

Each frame is one cel, saved as `LL-CC.png`, loop LL and cel CC, in the
view's directory. Every AGI pixel is drawn as two identical pixels side by
side, every pixel is fully transparent or fully opaque, and every opaque
colour is one of the 16 EGA colours, so the frames build with the default
`palette = strict`.
"""

import struct
import zlib
from pathlib import Path

# The EGA colours, by the letters the frames are drawn with. `.` is
# transparent.
COLOURS = {
    "k": (0x00, 0x00, 0x00),  # black
    "b": (0x00, 0x00, 0xAA),  # blue
    "n": (0xAA, 0x55, 0x00),  # brown
    "l": (0xAA, 0xAA, 0xAA),  # light grey
    "g": (0x55, 0x55, 0x55),  # dark grey
    "r": (0xAA, 0x00, 0x00),  # red
    "s": (0xFF, 0x55, 0x55),  # light red, for skin
    "y": (0xFF, 0xFF, 0x55),  # yellow
    "w": (0xFF, 0xFF, 0xFF),  # white
}

# The keeper: a cap, a red coat and a lantern carried in the right hand.
# The lantern stays in the same hand whichever way the keeper faces, so the
# left-facing loop is drawn on its own rather than mirrored from the right.

# The lantern is a brown handle over a grey top, yellow glass and a grey
# base, so that it shows against the sand.

# Facing right, the keeper's right hand is nearer the player, and the
# lantern swings in front.
RIGHT_TOP = [
    "..bbb..",
    "..bbbbb",
    "..ssk..",
    "..sss..",
    "..rrr..",
    ".rrrrr.",
    ".rrrrrn",
    ".rrrrgg",
    ".rrrryy",
    "..rr.gg",
    "..gg...",
]
# Facing left, the right hand is the further one: the lantern hangs at the
# keeper's back, its handle hidden. Mirroring the right-facing cels would
# put it in front, in the left hand.
LEFT_TOP = [
    "..bbb..",
    "bbbbb..",
    "..kss..",
    "..sss..",
    "..rrr..",
    ".rrrrr.",
    ".rrrrr.",
    ".rrrrgg",
    ".rrrryy",
    "..rr.gg",
    "..gg...",
]
SIDE_LEGS = [
    ["..gg...", "..gg...", "..gg...", "..gg...", "..kkk.."],
    ["..gg...", ".g..g..", ".g..g..", "g....g.", "kk...kk"],
    ["..gg...", "..gg...", "..g.g..", "..g.g..", ".kk.kk."],
    ["..gg...", ".g..g..", ".g..g..", "g....g.", "kk...kk"],
]
LEFT_LEGS = [
    [row[::-1] for row in legs] for legs in SIDE_LEGS
]

# Facing the player: the lantern is in the keeper's right hand, on the left
# of the picture.
FRONT_TOP = [
    "..bbb..",
    ".bbbbb.",
    ".skssk.",
    "..sss..",
    "..rrr..",
    ".rrrrr.",
    "nrrrrrr",
    "ggrrrrr",
    "yyrrrrs",
    "gg.rr..",
    "..ggg..",
]
# Facing away: the lantern is on the right of the picture.
BACK_TOP = [
    "..bbb..",
    ".bbbbb.",
    ".bbbbb.",
    "..sss..",
    "..rrr..",
    ".rrrrr.",
    "rrrrrrn",
    "rrrrrgg",
    "srrrryy",
    "..rr.gg",
    "..ggg..",
]
FRONT_LEGS = [
    ["..g.g..", "..g.g..", "..g.g..", "..g.g..", ".kk.kk."],
    ["..g.g..", "..g.g..", "..g.k..", "..g....", ".kk...."],
    ["..g.g..", "..g.g..", "..g.g..", "..g.g..", ".kk.kk."],
    ["..g.g..", "..g.g..", "..k.g..", "....g..", "....kk."],
]

KEEPER = [
    [RIGHT_TOP + legs for legs in SIDE_LEGS],
    [LEFT_TOP + legs for legs in LEFT_LEGS],
    [FRONT_TOP + legs for legs in FRONT_LEGS],
    [BACK_TOP + legs for legs in FRONT_LEGS],
]

# A gull, beating its wings: one loop, which an object cycles through.
GULL = [
    [
        [
            "w......w",
            ".w....w.",
            "..wwww.y",
            "...ll...",
        ],
        [
            "........",
            "ww....ww",
            "..wwww.y",
            "...ll...",
        ],
        [
            "........",
            "........",
            "wwwwww.y",
            "l..ll..l",
        ],
        [
            "........",
            "ww....ww",
            "..wwww.y",
            "...ll...",
        ],
    ]
]


def png(rows):
    """A PNG of 8-bit RGBA pixels, each AGI pixel drawn twice."""
    width, height = 2 * len(rows[0]), len(rows)
    data = bytearray()
    for row in rows:
        data.append(0)  # no filter
        for letter in row:
            pixel = (0, 0, 0, 0) if letter == "." else COLOURS[letter] + (255,)
            data += bytes(pixel) * 2

    def chunk(kind, body):
        return (
            struct.pack(">I", len(body))
            + kind
            + body
            + struct.pack(">I", zlib.crc32(kind + body))
        )

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(data), 9))
        + chunk(b"IEND", b"")
    )


def write(directory, loops):
    """Writes each cel of `loops` as `LL-CC.png` in `directory`, replacing
    the frames already there."""
    directory.mkdir(exist_ok=True)
    for old in directory.glob("*.png"):
        old.unlink()
    for lp, cels in enumerate(loops):
        for cel, rows in enumerate(cels):
            assert len({len(row) for row in rows}) == 1, (directory, lp, cel)
            (directory / f"{lp:02}-{cel:02}.png").write_bytes(png(rows))


def main():
    here = Path(__file__).resolve().parent
    write(here / "keeper", KEEPER)
    write(here / "gull", GULL)


if __name__ == "__main__":
    main()
