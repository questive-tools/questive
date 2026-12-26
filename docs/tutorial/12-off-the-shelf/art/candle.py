#!/usr/bin/env python3
"""Generates candle.agv, the view of the stub of candle for chapter 9 of the Questive tutorial.

The view is an original drawing of a short, unlit stub of candle, written
directly as AGI view data. It is part of Questive and MIT licensed, like the
rest of the repository.

    python3 candle.py                        # writes candle.agv next to this file
    python3 candle.py --preview candle.png   # also writes a preview

The candle lies still where it is, so the view has a single loop with a
single cel.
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

# The letters the cel is drawn with.
PALETTE = {
    ".": TRANSPARENT,
    "k": BLACK,
    "w": WHITE,
    "g": LIGHT_GREY,
    "y": YELLOW,
}

# The candle: a black wick on a stub of white wax, with drips of wax down
# one side, standing in a puddle of it.
CANDLE = [
    "..k..",
    ".wwg.",
    ".wwg.",
    "gwwg.",
    ".wwgg",
    ".wwg.",
    "ggggg",
]
POSES = [CANDLE]

# The loop shows the one cel.
SEQUENCE = [0]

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


def cel(picture):
    """Encodes a cel drawn as rows of letters."""
    width, height = len(picture[0]), len(picture)
    assert all(len(row) == width for row in picture)
    rows = b"".join(encode_row([PALETTE[c] for c in row]) for row in picture)
    return bytes([width, height, TRANSPARENT]) + rows


def view():
    """Encodes the view: its header, then loop 0, whose cel table lists the
    poses in SEQUENCE order, then each pose's cel, stored once."""
    cels = [cel(pose) for pose in POSES]
    table_len = 1 + 2 * len(SEQUENCE)
    offsets, offset = [], table_len
    for data in cels:
        offsets.append(offset)
        offset += len(data)
    loop = bytes([len(SEQUENCE)])
    loop += b"".join(struct.pack("<H", offsets[pose]) for pose in SEQUENCE)
    loop += b"".join(cels)
    header_len = 5 + 2
    return bytes([1, 1, 1, 0, 0]) + struct.pack("<H", header_len) + loop


# Previews.

COLOURS = [
    (0x00, 0x00, 0x00), (0x00, 0x00, 0xAA), (0x00, 0xAA, 0x00), (0x00, 0xAA, 0xAA),
    (0xAA, 0x00, 0x00), (0xAA, 0x00, 0xAA), (0xAA, 0x55, 0x00), (0xAA, 0xAA, 0xAA),
    (0x55, 0x55, 0x55), (0x55, 0x55, 0xFF), (0x55, 0xFF, 0x55), (0x55, 0xFF, 0xFF),
    (0xFF, 0x55, 0x55), (0xFF, 0x55, 0xFF), (0xFF, 0xFF, 0x55), (0xFF, 0xFF, 0xFF),
]


def write_preview(path, scale=6):
    """Writes each pose on a sand-coloured background, side by side."""
    cell_w, cell_h = 7, 9
    width, height = cell_w * len(POSES), cell_h
    pixels = [[YELLOW] * width for _ in range(height)]
    for j, picture in enumerate(POSES):
        for y, row in enumerate(picture):
            for x, c in enumerate(row):
                if PALETTE[c] != TRANSPARENT:
                    pixels[1 + y][j * cell_w + 1 + x] = PALETTE[c]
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
    Path(__file__).with_name("candle.agv").write_bytes(view())
    if args.preview:
        write_preview(args.preview)


if __name__ == "__main__":
    main()
