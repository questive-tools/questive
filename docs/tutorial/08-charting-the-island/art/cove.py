#!/usr/bin/env python3
"""Generates cove.agp, the cove picture for chapter 7 of the Questive tutorial.

The picture is an original drawing of the cove east of the beach on Gull
Island, at the foot of the headland, written directly as AGI picture
commands. It is part of Questive and MIT licensed, like the rest of the
repository. It continues the headland at the right of the beach picture, and
its sand. Control lines keep `ego` on the sand and
out of the rock pool. It is chapter 4's cove, with the mouth of a cave at the
foot of the cliff, at the right, below the steps.

    python3 cove.py                     # writes cove.agp next to this file
    python3 cove.py --preview cove.png  # also writes an approximate preview
    python3 cove.py --priority pri.png  # and a preview of the priority screen

The previews are drawn by a simplified renderer in this script, enlarged and
with AGI's wide pixels. They are only a guide while editing: the
interpreters are the reference.
"""

import argparse
import struct
import sys
import zlib
from pathlib import Path

# Priority screen values below 4 are control lines. A block line stops
# animated objects, ego included, from moving onto it.
BLOCK = 0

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

    def no_colour(self):
        """Stops drawing on the visual screen."""
        self.data.append(0xF1)

    def priority(self, priority):
        """Draws on the priority screen in `priority` from now on."""
        self.data += bytes([0xF2, priority])

    def line(self, *points):
        """Draws lines joining the points."""
        self.data += bytes([0xF6]) + bytes(c for point in points for c in point)

    def fill(self, *points):
        """Fills the white areas containing the points."""
        self.data += bytes([0xF8]) + bytes(c for point in points for c in point)

    def end(self):
        self.data.append(0xFF)
        return bytes(self.data)


def cove():
    pic = Picture()

    # Outlines first, while every area is still white, then the fills.

    # A cloud.
    pic.colour(LIGHT_GREY)
    pic.line((96, 14), (102, 9), (112, 10), (118, 7), (128, 10), (131, 15),
             (122, 18), (100, 18), (96, 14))

    # The top of the headland, its grass and the cliff below it.
    pic.colour(GREEN)
    pic.line((0, 46), (60, 44), (110, 41), (159, 38))
    pic.colour(DARK_GREY)
    pic.line((0, 58), (50, 57), (100, 56), (159, 55))
    # The foot of the cliff, meeting the sand.
    pic.colour(BROWN)
    pic.line((0, 107), (40, 105), (90, 103), (159, 100))

    # The mouth of the cave, under the steps, at the foot of the cliff.
    pic.colour(DARK_GREY)
    pic.line(*CAVE)

    # The rock pool in the sand.
    pic.colour(DARK_GREY)
    pic.line(*POOL)

    # Fills.
    pic.colour(LIGHT_CYAN)
    pic.fill((2, 2))
    pic.colour(GREEN)
    pic.fill((80, 50))
    pic.colour(LIGHT_GREY)
    pic.fill((80, 80))
    pic.colour(YELLOW)
    pic.fill((80, 150))
    pic.colour(BLUE)
    pic.fill((100, 140))
    pic.colour(BLACK)
    pic.fill((154, 94))

    # Details drawn over the fills: cracks and ledges in the cliff, steps
    # cut into it, pebbles and a ripple on the pool.
    pic.colour(DARK_GREY)
    pic.line((14, 64), (20, 74), (18, 86))
    pic.line((44, 70), (58, 72))
    pic.line((70, 84), (64, 96))
    pic.line((96, 66), (104, 64))
    pic.colour(BROWN)
    for i in range(8):
        x, y = 118 + 4 * i, 97 - 5 * i
        pic.line((x, y), (x + 5, y))
    pic.colour(DARK_GREY)
    pic.line((30, 150), (31, 150))
    pic.line((140, 130), (141, 130))
    pic.line((20, 124), (21, 124))
    pic.colour(LIGHT_BLUE)
    pic.line((92, 138), (104, 138))
    pic.line((100, 143), (110, 143))

    # Block lines: a level line at the lowest point of the foot of the
    # cliff, drawn twice as thick, keeps ego on the sand, and the edge of
    # the pool keeps it out of the water. Being level, it lets ego walk
    # along it from the mouth of the cave at the right without being
    # stopped by the cliff, which comes lower at the left.
    pic.no_colour()
    pic.priority(BLOCK)
    pic.line((0, 107), (159, 107))
    pic.line((0, 108), (159, 108))
    pic.line(*POOL)
    return pic.end()


# The edge of the cave's mouth, from the foot of the cliff to the right edge.
CAVE = [(142, 101), (143, 93), (147, 87), (153, 84), (159, 84)]

# The edge of the rock pool.
POOL = [(80, 140), (84, 133), (96, 129), (112, 130), (122, 135), (124, 141),
        (116, 147), (100, 149), (86, 147), (80, 140)]


# A simplified renderer for previews: visual screen only, solid pen only.

PALETTE = [
    (0x00, 0x00, 0x00), (0x00, 0x00, 0xAA), (0x00, 0xAA, 0x00), (0x00, 0xAA, 0xAA),
    (0xAA, 0x00, 0x00), (0xAA, 0x00, 0xAA), (0xAA, 0x55, 0x00), (0xAA, 0xAA, 0xAA),
    (0x55, 0x55, 0x55), (0x55, 0x55, 0xFF), (0x55, 0xFF, 0x55), (0x55, 0xFF, 0xFF),
    (0xFF, 0x55, 0x55), (0xFF, 0x55, 0xFF), (0xFF, 0xFF, 0x55), (0xFF, 0xFF, 0xFF),
]
WIDTH, HEIGHT = 160, 168


def render(data):
    """Returns the visual and priority screens."""
    screen = [[WHITE] * WIDTH for _ in range(HEIGHT)]
    priority_screen = [[RED] * WIDTH for _ in range(HEIGHT)]
    colour = None
    priority = None

    def plot(x, y):
        if colour is not None:
            screen[y][x] = colour
        if priority is not None:
            priority_screen[y][x] = priority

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
        # With the visual screen on, fills its white areas; otherwise fills
        # the priority screen's empty (red) areas.
        if colour is not None:
            target, empty = screen, WHITE
            if colour == WHITE:
                return
        elif priority is not None:
            target, empty = priority_screen, RED
            if priority == RED:
                return
        else:
            return
        if target[y][x] != empty:
            return
        stack = [(x, y)]
        while stack:
            x, y = stack.pop()
            if 0 <= x < WIDTH and 0 <= y < HEIGHT and target[y][x] == empty:
                plot(x, y)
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
        elif command == 0xF2:
            priority = args[0]
        elif command == 0xF3:
            priority = None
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
    return screen, priority_screen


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
    parser.add_argument("--priority", type=Path,
                        help="also write a PNG preview of the priority screen")
    args = parser.parse_args()
    data = cove()
    Path(__file__).with_name("cove.agp").write_bytes(data)
    screen, priority_screen = render(data)
    if args.preview:
        write_png(args.preview, screen)
    if args.priority:
        write_png(args.priority, priority_screen)


if __name__ == "__main__":
    main()
