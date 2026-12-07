#!/usr/bin/env python3
"""Generates underground_pool.agp, the underground pool picture for chapter 7 of the Questive tutorial.

The picture is an original drawing of the cavern at the end of the passage
from the mouth of the cave in the cove on Gull Island, written directly as
AGI picture commands. It is part of Questive and MIT licensed, like the
rest of the repository. The passage comes in at the left, and a pool fills
the middle of the cavern's floor. Control lines keep `ego` on the floor and
out of the pool.

    python3 underground_pool.py                                 # writes underground_pool.agp next to this file
    python3 underground_pool.py --preview underground_pool.png  # also writes an approximate preview
    python3 underground_pool.py --priority pri.png              # and a preview of the priority screen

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


def underground_pool():
    pic = Picture()

    # Outlines first, while every area is still white, then the fills.

    # The foot of the cavern wall, where the floor starts, at the height of
    # the floor at the end of the passage, and the pool.
    pic.colour(BROWN)
    pic.line(*FLOOR)
    pic.colour(BLACK)
    pic.line(*POOL)

    # The end of the passage from the mouth of the cave, at the left.
    pic.line((0, 68), (10, 69), (18, 76), (21, 86), (22, 95))

    # Fills.
    pic.colour(DARK_GREY)
    pic.fill((80, 40))
    pic.colour(BROWN)
    pic.fill((10, 150))
    pic.colour(BLUE)
    pic.fill((90, 130))
    pic.colour(BLACK)
    pic.fill((4, 85))

    # Details drawn over the fills: rocks hanging from the roof and over the
    # pool, cracks in the wall, ripples and stones.
    pic.colour(BLACK)
    for x, length in [(14, 8), (30, 14), (44, 6), (62, 18), (78, 9), (96, 22),
                      (112, 12), (130, 16), (146, 7)]:
        pic.line((x - 3, 0), (x, length), (x + 3, 0))
    pic.line((24, 50), (30, 62), (28, 78))
    pic.line((120, 56), (132, 58))
    pic.line((140, 74), (136, 86))
    pic.colour(LIGHT_BLUE)
    pic.line((70, 124), (84, 124))
    pic.line((92, 132), (106, 132))
    pic.line((64, 140), (74, 140))
    pic.colour(DARK_GREY)
    pic.line((20, 130), (22, 130))
    pic.line((140, 150), (141, 150))
    pic.line((150, 110), (152, 110))

    # Block lines: the foot of the wall, drawn twice as thick, keeps ego on
    # the floor, and the edge of the pool keeps it out of the water.
    pic.no_colour()
    pic.priority(BLOCK)
    pic.line(*FLOOR)
    pic.line(*((x, y + 1) for x, y in FLOOR))
    pic.line(*POOL)
    return pic.end()


# The foot of the cavern wall, from the left edge to the right.
FLOOR = [(0, 96), (40, 95), (100, 93), (159, 92)]

# The edge of the pool.
POOL = [(48, 130), (54, 120), (70, 113), (92, 112), (112, 116), (124, 124),
        (126, 134), (116, 144), (94, 150), (70, 149), (54, 142), (48, 130)]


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
    data = underground_pool()
    Path(__file__).with_name("underground_pool.agp").write_bytes(data)
    screen, priority_screen = render(data)
    if args.preview:
        write_png(args.preview, screen)
    if args.priority:
        write_png(args.priority, priority_screen)


if __name__ == "__main__":
    main()
