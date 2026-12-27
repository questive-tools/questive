#!/usr/bin/env python3
"""Generates ego.agv, the view of ego for chapters 3 and 4 of the Questive tutorial.

The view is an original drawing of the player's character, a visitor to
Gull Island in a blue jumper, written directly as AGI view data. It is part
of Questive and MIT licensed, like the rest of the repository.

    python3 ego.py                     # writes ego.agv next to this file
    python3 ego.py --preview ego.png   # also writes a preview of every cel

The view has the four loops the interpreter expects of a walking character,
in its order: right, left, down and up. Walking left is walking right
mirrored, so loop 1 shares loop 0's cels instead of storing its own. The
interpreter flips a mirrored cel in place, within the bytes it occupies, so
each mirrored cel is padded with enough `00` bytes for every flip, which this
script works out by flipping it the way the interpreter does.
"""

import argparse
import struct
import zlib
from pathlib import Path

# AGI colours.
BLACK, BLUE, GREEN, CYAN, RED, MAGENTA, BROWN, LIGHT_GREY = range(8)
DARK_GREY, LIGHT_BLUE, LIGHT_GREEN, LIGHT_CYAN = range(8, 12)
LIGHT_RED, LIGHT_MAGENTA, YELLOW, WHITE = range(12, 16)

# The colour that is not drawn. Nothing in the view uses it.
TRANSPARENT = CYAN

# The letters the cels are drawn with.
PALETTE = {
    ".": TRANSPARENT,
    "k": BLACK,
    "b": BLUE,
    "n": BROWN,
    "s": LIGHT_RED,
    "g": DARK_GREY,
}

# The top of the character, the same in every cel of a loop, and the legs,
# which change from cel to cel as it walks.

SIDE = [
    "..nnn..",
    ".nnnnn.",
    ".nnsks.",
    "..nsss.",
    "...s...",
    "..bbb..",
    ".bbbb..",
    ".bbbb..",
    ".bbbb..",
    "..bb...",
    "..bs...",
    "..gg...",
]
SIDE_LEGS = [
    ["..gg...", "..gg...", "..gg...", "..kkk.."],
    [".g..g..", ".g..g..", "g....g.", "kk...kk"],
    ["..gg...", "..g.g..", "..g..g.", ".kk..kk"],
]

FRONT = [
    "..nnn..",
    ".nnnnn.",
    ".nkskn.",
    "..sss..",
    "...s...",
    ".bbbbb.",
    "bbbbbbb",
    "bbbbbbb",
    "bbbbbbb",
    "b.bbb.b",
    "s.bbb.s",
    "..ggg..",
]
BACK = FRONT[:2] + [".nnnnn.", "..nnn.."] + FRONT[4:]
FRONT_LEGS = [
    ["..g.g..", "..g.g..", "..g.g..", ".kk.kk."],
    ["..g.g..", "..g.g..", "..g.k..", ".kk...."],
    ["..g.g..", "..g.g..", "..k.g..", "....kk."],
]

RIGHT = [SIDE + legs for legs in SIDE_LEGS]
DOWN = [FRONT + legs for legs in FRONT_LEGS]
UP = [BACK + legs for legs in FRONT_LEGS]


def encode_row(row):
    """Encodes a row of colours as runs, leaving out the transparent pixels
    at its end, as AGI editors do."""
    while row and row[-1] == TRANSPARENT:
        row = row[:-1]
    out = bytearray()
    i = 0
    while i < len(row):
        n = 1
        while i + n < len(row) and row[i + n] == row[i] and n < 15:
            n += 1
        out.append(row[i] << 4 | n)
        i += n
    out.append(0)
    return bytes(out)


def flip(rows, width):
    """Flips encoded rows the way Sierra's interpreter does (`MirrorCell`):
    each row loses its leading transparent runs, its runs are reversed, and
    transparent runs make up the pixels the row left out at its end."""
    out = bytearray()
    for row in rows.split(b"\0")[:-1]:
        runs = list(row)
        while runs and runs[0] >> 4 == TRANSPARENT:
            runs.pop(0)
        lead = width - sum(run & 0x0F for run in runs)
        while lead > 0:
            n = min(lead, 15)
            out.append(TRANSPARENT << 4 | n)
            lead -= n
        out += bytes(reversed(runs))
        out.append(0)
    return bytes(out)


def cel(picture, mirror_from=None):
    """Encodes a cel drawn as rows of letters. A cel mirrored from loop
    `mirror_from` is padded for every encoding flipping can give it."""
    width, height = len(picture[0]), len(picture)
    assert all(len(row) == width for row in picture)
    rows = b"".join(encode_row([PALETTE[c] for c in row]) for row in picture)
    flags = TRANSPARENT
    room = len(rows)
    if mirror_from is not None:
        flags |= 0x80 | mirror_from << 4
        seen, current = {rows}, rows
        while True:
            current = flip(current, width)
            room = max(room, len(current))
            if current in seen:
                break
            seen.add(current)
    return bytes([width, height, flags]) + rows + bytes(room - len(rows))


def loop(cels):
    """Encodes a loop: its cel count, cel offsets from the loop's start, and
    the cels."""
    table_len = 1 + 2 * len(cels)
    out = bytearray([len(cels)])
    offset = table_len
    for data in cels:
        out += struct.pack("<H", offset)
        offset += len(data)
    for data in cels:
        out += data
    return bytes(out)


def view():
    # Loop 0 walks right; loop 1, walking left, shares its cels, mirrored.
    right = loop([cel(c, mirror_from=0) for c in RIGHT])
    down = loop([cel(c) for c in DOWN])
    up = loop([cel(c) for c in UP])
    header_len = 5 + 2 * 4
    starts = [header_len, header_len, header_len + len(right),
              header_len + len(right) + len(down)]
    header = bytes([1, 1, 4, 0, 0]) + b"".join(struct.pack("<H", s) for s in starts)
    return header + right + down + up


# Previews.

COLOURS = [
    (0x00, 0x00, 0x00), (0x00, 0x00, 0xAA), (0x00, 0xAA, 0x00), (0x00, 0xAA, 0xAA),
    (0xAA, 0x00, 0x00), (0xAA, 0x00, 0xAA), (0xAA, 0x55, 0x00), (0xAA, 0xAA, 0xAA),
    (0x55, 0x55, 0x55), (0x55, 0x55, 0xFF), (0x55, 0xFF, 0x55), (0x55, 0xFF, 0xFF),
    (0xFF, 0x55, 0x55), (0xFF, 0x55, 0xFF), (0xFF, 0xFF, 0x55), (0xFF, 0xFF, 0xFF),
]


def write_preview(path, scale=6):
    """Writes every cel on a sand-coloured background, a loop per row, with
    loop 1 drawn mirrored as the interpreter shows it."""
    loops = [RIGHT, [[row[::-1] for row in c] for c in RIGHT], DOWN, UP]
    cell_w, cell_h = 9, 18
    width, height = cell_w * 3, cell_h * len(loops)
    pixels = [[YELLOW] * width for _ in range(height)]
    for i, cels in enumerate(loops):
        for j, picture in enumerate(cels):
            for y, row in enumerate(picture):
                for x, c in enumerate(row):
                    if PALETTE[c] != TRANSPARENT:
                        pixels[i * cell_h + 1 + y][j * cell_w + 1 + x] = PALETTE[c]
    rows = b""
    for row in pixels:
        line = b"".join(bytes(COLOURS[c]) * 2 * scale for c in row)
        rows += (b"\0" + line) * scale

    def chunk(kind, body):
        return (struct.pack(">I", len(body)) + kind + body
                + struct.pack(">I", zlib.crc32(kind + body)))

    header = struct.pack(">IIBBBBB", width * 2 * scale, height * scale, 8, 2, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--preview", type=Path, help="also write a PNG preview")
    args = parser.parse_args()
    Path(__file__).with_name("ego.agv").write_bytes(view())
    if args.preview:
        write_preview(args.preview)


if __name__ == "__main__":
    main()
