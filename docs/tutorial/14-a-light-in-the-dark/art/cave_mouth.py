#!/usr/bin/env python3
"""Generates cave_mouth.agp and dark_cave_mouth.agp, the cave mouth pictures for chapter 7 of the Questive tutorial.

The pictures are original drawings of the inside of the cave at the foot of
the cliff in the cove on Gull Island, written directly as AGI picture
commands. They are part of Questive and MIT licensed, like the rest of the
repository. Looking in from the cove, the daylight comes through the mouth
of the cave at the left, and a dark passage leads on to the right. Control
lines keep `ego` on the cave's floor.

cave_mouth.agp shows the cave by candlelight. dark_cave_mouth.agp shows it
once the candle has gone out: only the daylight at the mouth, and the
floor it falls on. The two are drawn with the same outlines and the
same control lines, so `ego` can walk in the same places in both.

    python3 cave_mouth.py                           # writes both pictures next to this file
    python3 cave_mouth.py --preview cave_mouth.png  # also writes an approximate preview
    python3 cave_mouth.py --dark dark.png           # and one of the dark picture
    python3 cave_mouth.py --priority pri.png        # and one of the priority screen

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


def cave_mouth(lit=True):
    """The picture by candlelight, or in the dark if `lit` is false."""
    pic = Picture()
    # In the dark, the inside of the cave is black, apart from the floor
    # the daylight falls on, and its details cannot be seen.
    wall = DARK_GREY if lit else BLACK
    floor = BROWN if lit else DARK_GREY

    # Outlines first, while every area is still white, then the fills.

    # The mouth of the cave, at the left, with the sky and the cove's sand
    # outside.
    pic.colour(BLACK)
    pic.line(*MOUTH)
    pic.colour(BROWN)
    pic.line((0, GROUND), (MOUTH[-3][0], GROUND))

    # The foot of the cave wall, where the floor starts. By candlelight,
    # it is the brown of the sand outside.
    if not lit:
        pic.colour(floor)
    pic.line(*FLOOR)

    # The passage leading on into the dark, at the right.
    pic.colour(BLACK)
    pic.line((126, 97), (128, 82), (134, 72), (144, 67), (159, 66))

    # Fills.
    pic.colour(LIGHT_CYAN)
    pic.fill((2, 60))
    pic.colour(YELLOW)
    pic.fill((2, 140))
    pic.colour(wall)
    pic.fill((80, 50))
    pic.colour(floor)
    pic.fill((100, 140))
    pic.colour(BLACK)
    pic.fill((150, 85))

    # Details drawn over the fills: rocks hanging from the roof, cracks in
    # the wall and stones on the floor. They cannot be seen in the dark.
    if lit:
        details(pic)

    # Block lines: the foot of the wall, drawn twice as thick, keeps ego on
    # the floor. At the left it is at the height of the block line in the
    # cove, and at the right at the height of the one in the underground
    # pool, so that ego arrives on the floor from either side.
    pic.no_colour()
    pic.priority(BLOCK)
    pic.line((0, GROUND), *FLOOR)
    pic.line((0, GROUND + 1), *((x, y + 1) for x, y in FLOOR))
    return pic.end()


def details(pic):
    """Draws the rocks, cracks and stones that the candle shows."""
    pic.colour(BLACK)
    for x, length in [(52, 10), (64, 6), (88, 14), (104, 7), (118, 11), (136, 8)]:
        pic.line((x - 3, 0), (x, length), (x + 3, 0))
    pic.line((70, 46), (74, 58), (72, 70))
    pic.line((96, 60), (106, 62))
    pic.colour(LIGHT_GREY)
    pic.line((60, 40), (61, 41))
    pic.line((112, 80), (113, 80))
    pic.colour(DARK_GREY)
    pic.line((70, 120), (73, 120))
    pic.line((120, 150), (122, 150))
    pic.line((96, 132), (97, 132))


# The edge of the cave's mouth, from the top of the screen to the bottom.
# The height of the sand outside, and of the floor at the mouth: the
# height of the block line along the foot of the cliff in the cove.
GROUND = 107

MOUTH = [(0, 24), (12, 28), (24, 40), (32, 58), (36, 80), (37, GROUND),
         (36, 130), (30, 167)]

# The foot of the cave wall, from the mouth to the right edge, rising to
# the height of the floor of the underground pool.
FLOOR = [(37, GROUND), (80, 103), (120, 99), (159, 96)]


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
    parser.add_argument("--dark", type=Path, help="also write a PNG preview of the dark picture")
    parser.add_argument("--priority", type=Path,
                        help="also write a PNG preview of the priority screen")
    args = parser.parse_args()
    data = cave_mouth()
    dark = cave_mouth(lit=False)
    Path(__file__).with_name("cave_mouth.agp").write_bytes(data)
    Path(__file__).with_name("dark_cave_mouth.agp").write_bytes(dark)
    screen, priority_screen = render(data)
    if args.preview:
        write_png(args.preview, screen)
    if args.dark:
        write_png(args.dark, render(dark)[0])
    if args.priority:
        write_png(args.priority, priority_screen)


if __name__ == "__main__":
    main()
