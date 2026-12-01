#!/usr/bin/env python3
"""Generates beach.agp, the picture for chapter 2 of the Questive tutorial.

The picture is an original drawing of the beach below the lighthouse on
Gull Island, written directly as AGI picture commands. It is part of
Questive and MIT licensed, like the rest of the repository.

    python3 beach.py                     # writes beach.agp next to this file
    python3 beach.py --preview beach.png # also writes an approximate preview

The preview is drawn by a simplified renderer in this script, enlarged and
with AGI's wide pixels. It is only a guide while editing: the interpreters
are the reference.
"""

import argparse
import struct
import sys
import zlib
from pathlib import Path

# AGI colours.
BLACK, BLUE, GREEN, CYAN, RED, MAGENTA, BROWN, LIGHT_GREY = range(8)
DARK_GREY, LIGHT_BLUE, LIGHT_GREEN, LIGHT_CYAN = range(8, 12)
LIGHT_RED, LIGHT_MAGENTA, YELLOW, WHITE = range(12, 16)


class Picture:
    """Collects AGI picture commands."""

    def __init__(self):
        self.data = bytearray()

    def colour(self, colour):
        """Draws on the visual screen in `colour` from now on."""
        self.data += bytes([0xF0, colour])

    def line(self, *points):
        """Draws lines joining the points."""
        self.data += bytes([0xF6]) + bytes(c for point in points for c in point)

    def fill(self, *points):
        """Fills the white areas containing the points."""
        self.data += bytes([0xF8]) + bytes(c for point in points for c in point)

    def end(self):
        self.data.append(0xFF)
        return bytes(self.data)


def beach():
    pic = Picture()

    # Outlines first, while every area is still white, then the fills.

    # A cloud.
    pic.colour(LIGHT_GREY)
    pic.line((14, 16), (20, 11), (28, 12), (34, 9), (44, 12), (48, 17), (40, 20),
             (18, 20), (14, 16))
    pic.line((70, 26), (75, 22), (83, 23), (88, 21), (94, 25), (89, 28), (72, 28),
             (70, 26))

    # The horizon, meeting the headland.
    pic.colour(BLUE)
    pic.line((0, 60), (104, 60))

    # The shoreline, from the left edge to the right edge.
    pic.colour(BROWN)
    pic.line((0, 118), (40, 116), (92, 111), (159, 107))

    # The headland, from the right edge down to the shoreline.
    pic.colour(DARK_GREY)
    pic.line((159, 46), (118, 46), (110, 52), (104, 60), (98, 76), (94, 96),
             (92, 111))

    # The lighthouse tower, standing on the headland.
    pic.line((130, 45), (130, 21))
    pic.line((141, 45), (141, 21))
    # Its gallery, lamp room and roof.
    pic.colour(BLACK)
    pic.line((127, 20), (144, 20))
    pic.line((132, 19), (132, 14))
    pic.line((139, 19), (139, 14))
    pic.colour(RED)
    pic.line((129, 13), (142, 13))
    pic.line((130, 12), (135, 7), (136, 7), (141, 12))
    # Two red bands.
    pic.line((131, 24), (140, 24))
    pic.line((131, 28), (140, 28))
    pic.line((131, 33), (140, 33))
    pic.line((131, 37), (140, 37))
    # The door.
    pic.colour(BLACK)
    pic.line((134, 45), (134, 40), (137, 40), (137, 45))

    # A rowing boat pulled up on the sand.
    pic.colour(BROWN)
    pic.line((26, 133), (60, 133), (54, 140), (32, 140), (26, 133))

    # Fills.
    pic.colour(LIGHT_CYAN)
    pic.fill((2, 2))
    pic.colour(BLUE)
    pic.fill((20, 80))
    pic.colour(GREEN)
    pic.fill((140, 80))
    pic.colour(YELLOW)
    pic.fill((80, 150), (135, 16))
    pic.colour(RED)
    pic.fill((135, 10), (135, 26), (135, 35))
    pic.colour(BLACK)
    pic.fill((135, 43))
    pic.colour(BROWN)
    pic.fill((43, 136))

    # Details drawn over the fills: waves, the boat's seat and oar.
    pic.colour(LIGHT_BLUE)
    pic.line((12, 70), (18, 70))
    pic.line((40, 76), (47, 76))
    pic.line((70, 68), (75, 68))
    pic.line((24, 92), (32, 92))
    pic.line((60, 98), (68, 98))
    pic.line((8, 108), (16, 108))
    pic.colour(WHITE)
    pic.line((0, 117), (40, 115), (92, 110))
    pic.colour(BLACK)
    pic.line((43, 134), (43, 139))
    pic.colour(BROWN)
    pic.line((62, 128), (70, 146))
    return pic.end()


# A simplified renderer for previews: visual screen only, solid pen only.

PALETTE = [
    (0x00, 0x00, 0x00), (0x00, 0x00, 0xAA), (0x00, 0xAA, 0x00), (0x00, 0xAA, 0xAA),
    (0xAA, 0x00, 0x00), (0xAA, 0x00, 0xAA), (0xAA, 0x55, 0x00), (0xAA, 0xAA, 0xAA),
    (0x55, 0x55, 0x55), (0x55, 0x55, 0xFF), (0x55, 0xFF, 0x55), (0x55, 0xFF, 0xFF),
    (0xFF, 0x55, 0x55), (0xFF, 0x55, 0xFF), (0xFF, 0xFF, 0x55), (0xFF, 0xFF, 0xFF),
]
WIDTH, HEIGHT = 160, 168


def render(data):
    screen = [[WHITE] * WIDTH for _ in range(HEIGHT)]
    colour = None

    def plot(x, y):
        if colour is not None:
            screen[y][x] = colour

    def line(x1, y1, x2, y2):
        dx, dy = abs(x2 - x1), abs(y2 - y1)
        sx, sy = (1 if x2 >= x1 else -1), (1 if y2 >= y1 else -1)
        count = max(dx, dy)
        ex, ey = (0, count // 2) if dx > dy else (count // 2, 0)
        x, y = x1, y1
        plot(x, y)
        for _ in range(count):
            ey += dy
            if ey >= count:
                ey -= count
                y += sy
            ex += dx
            if ex >= count:
                ex -= count
                x += sx
            plot(x, y)

    def fill(x, y):
        if colour is None or colour == WHITE or screen[y][x] != WHITE:
            return
        stack = [(x, y)]
        while stack:
            x, y = stack.pop()
            if 0 <= x < WIDTH and 0 <= y < HEIGHT and screen[y][x] == WHITE:
                screen[y][x] = colour
                stack += [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]

    i = 0
    while data[i] != 0xFF:
        command = data[i]
        j = i + 1
        while data[j] < 0xF0:
            j += 1
        args = data[i + 1:j]
        points = list(zip(args[::2], args[1::2]))
        if command == 0xF0:
            colour = args[0]
        elif command == 0xF1:
            colour = None
        elif command == 0xF6:
            for (x1, y1), (x2, y2) in zip(points, points[1:]):
                line(x1, y1, x2, y2)
            if len(points) == 1:
                plot(*points[0])
        elif command == 0xF8:
            for point in points:
                fill(*point)
        else:
            sys.exit(f"the preview does not support command {command:02X}")
        i = j
    return screen


def write_png(path, screen, scale=3):
    rows = b""
    for row in screen:
        line = b"".join(bytes(PALETTE[c]) * 2 * scale for c in row)
        rows += (b"\0" + line) * scale

    def chunk(kind, body):
        return (struct.pack(">I", len(body)) + kind + body
                + struct.pack(">I", zlib.crc32(kind + body)))

    header = struct.pack(">IIBBBBB", WIDTH * 2 * scale, HEIGHT * scale, 8, 2, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--preview", type=Path, help="also write a PNG preview")
    args = parser.parse_args()
    data = beach()
    Path(__file__).with_name("beach.agp").write_bytes(data)
    if args.preview:
        write_png(args.preview, render(data))


if __name__ == "__main__":
    main()
