#!/usr/bin/env python3
"""Generates lamp_room.agp, the lamp room picture for chapter 11 of the Questive tutorial.

The picture is an original drawing of the room at the top of the lighthouse
on Gull Island, written directly as AGI picture commands. It is part of
Questive and MIT licensed, like the rest of the repository. The great lamp
stands in the middle, with windows all round, and the stairs come up through
the floor at the left. The lamp hides `ego` when ego walks behind it, and
control lines keep ego on the floor and out of the stairs.

    python3 lamp_room.py                         # writes lamp_room.agp next to this file
    python3 lamp_room.py --preview lamp_room.png # also writes an approximate preview
    python3 lamp_room.py --priority pri.png      # and a preview of the priority screen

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


def lamp_room():
    pic = Picture()

    # Outlines first, while every area is still white, then the fills.
    pic.colour(BLACK)
    pic.line(*LENS)
    pic.line(*STAND)
    # The ceiling, the sills of the windows, and the foot of the wall. The
    # last two stop at the lamp.
    pic.line((0, 14), (159, 14))
    pic.line((0, 88), (62, 88))
    pic.line((98, 88), (159, 88))
    pic.line((0, FLOOR), (72, FLOOR))
    pic.line((88, FLOOR), (159, FLOOR))
    # The horizon.
    pic.colour(BLUE)
    pic.line((0, 60), (61, 60))
    pic.line((99, 60), (159, 60))
    # The opening of the stairs.
    pic.colour(BLACK)
    pic.line(*STAIRS)

    # Fills. The glass of the lamp stays white.
    pic.colour(RED)
    pic.fill((80, 5))
    pic.colour(LIGHT_CYAN)
    pic.fill((10, 30))
    pic.colour(BLUE)
    pic.fill((10, 75), (150, 75))
    pic.colour(DARK_GREY)
    pic.fill((10, 100), (150, 100))
    pic.colour(BROWN)
    pic.fill((80, 160))
    pic.colour(LIGHT_GREY)
    pic.fill((80, 120))
    pic.colour(BLACK)
    pic.fill((22, 142))

    # Details drawn over the fills: waves, the bars between the windows, the
    # rings of the glass and its cap, the boards of the floor and the steps.
    pic.colour(LIGHT_BLUE)
    for x, y in [(8, 68), (44, 74), (110, 70), (140, 80), (20, 82), (135, 65)]:
        pic.line((x, y), (x + 7, y))
    pic.colour(BLACK)
    for x in (30, 130):
        pic.line((x, 14), (x, 88))
        pic.line((x + 1, 14), (x + 1, 88))
    pic.line((80, 14), (80, 38))
    pic.line((70, 43), (75, 38), (85, 38), (90, 43))
    pic.colour(CYAN)
    for y in (52, 58, 82, 88):
        pic.line((66, y), (94, y))
    pic.line((80, 64), (87, 70), (80, 76), (73, 70), (80, 64))
    pic.colour(DARK_GREY)
    pic.line((72, 106), (88, 106))
    pic.line((68, 133), (92, 133))
    for x, y, length in [(110, 122, 30), (6, 124, 40), (48, 150, 60), (120, 146, 34)]:
        pic.line((x, y), (x + length, y))
    pic.colour(LIGHT_GREY)
    for step in range(3):
        pic.line((14 + step, 140 + 4 * step), (35 - step, 140 + 4 * step))

    # The priority screen. The lamp stands on row 139, in the band from 132
    # to 143, so it has that band's priority, 12, and hides ego whenever
    # ego's feet are higher up the screen.
    pic.no_colour()
    pic.priority(12)
    pic.line(*LENS)
    pic.line(*STAND)
    pic.fill((80, 70), (80, 120))

    # Block lines: the foot of the wall, drawn twice as thick, keeps ego on
    # the floor, and boxes keep it out of the foot of the lamp and the
    # stairs.
    pic.priority(BLOCK)
    pic.line((0, FLOOR), (159, FLOOR))
    pic.line((0, FLOOR + 1), (159, FLOOR + 1))
    pic.line((64, 132), (96, 132), (96, 139), (64, 139), (64, 132))
    pic.line(*STAIRS)
    # The room has no way out at its sides or its front.
    pic.line((0, FLOOR), (0, 167), (159, 167), (159, FLOOR))
    return pic.end()


# The row where the floor meets the wall.
FLOOR = 112

# The glass of the lamp, and the stand under it, from its foot on row 139.
LENS = [(66, 44), (94, 44), (98, 52), (98, 88), (94, 96), (66, 96), (62, 88),
        (62, 52), (66, 44)]
STAND = [(70, 96), (72, 104), (72, 124), (64, 132), (64, 139), (96, 139),
         (96, 132), (88, 124), (88, 104), (90, 96)]

# The opening in the floor that the stairs come up through.
STAIRS = [(10, 136), (39, 136), (36, 153), (13, 153), (10, 136)]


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
    data = lamp_room()
    Path(__file__).with_name("lamp_room.agp").write_bytes(data)
    screen, priority_screen = render(data)
    if args.preview:
        write_png(args.preview, screen)
    if args.priority:
        write_png(args.priority, priority_screen)


if __name__ == "__main__":
    main()
