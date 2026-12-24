#!/usr/bin/env python3
"""Measures what scripted reactions and patrols cost, on a stock interpreter in DOSBox-X.

    python3 measure.py INTERPRETERDIR

Compiles one small game nine times with target/debug/qvc, and prints the size
of its logics. Then it plays all nine off screen at once, at about the speed of
an XT, and writes target/measure/NAME-dosbox.png for each: how many cycles ran
in 20 seconds, as 256 times the first number plus the second, and then the
interpreter's report of its memory. The games are:

    plain      `ego` walks to and fro, with three other objects
    idle       the same, with a reaction on F4 that is never used
    walk       scripted walks all the time, instead of the player's
    both       the same, with a loop played over and over
    patrol     `plain`, with the crab walking to and fro
    turned     the same, with a crab of six loops, which logic 0 turns
    contact    `patrol`, with `on touch(crab)`, always far from `ego`
    still      `patrol`, with `ego` standing still, 90 pixels wide, and the crab
               always in front of it
    touched    the same, with `on touch(crab)`

The language cannot count cycles, so code that counts is put in front of the
compiled logic 0. It counts once, from second 10 to second 29, and then keeps
the result. It also removes the delay between cycles, and in the first two
walks `ego` by setting its direction, as the arrow keys do, and in `patrol`,
`turned` and `contact`. The others make the same tests of a variable that never passes
them, so that the code in front costs every game the same.
"""
import os
import subprocess
import sys

sys.dont_write_bytecode = True
from emulators import ROOT, play, remove, view

OUT = f"{ROOT}/target/measure"
GUST = """
    on key(F4) {
        if ego.has_control() {
            with ego.suspend_control {
                if ego.is_facing(west) { ego.play(5, 2); ego.walk(east, 8, 2); }
                else { ego.play(4, 2); ego.walk(west, 8, 2); }
            }
        }
    }"""
WALKS = """
    on walk_end(ego) {
        $east = !$east;
        if $east { ego.walk(east, 120); } else { ego.walk(west, 120); }
    }"""
PLAYS = """
    on play_end(ego) { ego.play(4, 2); }"""
PATROL = """
    on walk_end(crab) {
        if crab.is_facing(west) { crab.walk_to(100, 140); } else { crab.walk_to(20, 140); }
    }"""
TOUCH = """
    on touch(crab) { $east = false; }"""
GAMES = {
    "plain": ("", ""),
    "idle": ("", GUST),
    "walk": ("ego.walk(east, 120);", GUST + WALKS),
    "both": ("ego.play(4, 2); ego.walk(east, 120);", GUST + WALKS + PLAYS),
    "patrol": ("crab.walk_to(20, 140);", PATROL),
    "turned": ("crab.walk_to(20, 140);", PATROL),
    "contact": ("crab.walk_to(20, 140);", PATROL + TOUCH),
    "still": ("crab.walk_to(20, 140);", PATROL),
    "touched": ("crab.walk_to(20, 140);", PATROL + TOUCH),
}
SOURCE = """
object ego { location = beach; view = six; x = 20; y = 100; }
view six { file = "six.agv"; walk_from = 1; }
view gull_view { file = "gull.agv"; }
unmanaged object gull { view = gull_view; }
unmanaged object tern { view = gull_view; }
unmanaged object crab { view = crab_view; }
view crab_view { file = "crab.agv"; }
picture sand { file = "sand.agp"; }
var $high = 101;
var $low = 102;
var $east = true;
room beach {
    picture = sand;
    on enter {
        gull.show(20, 60); tern.show(60, 60); crab.show(100, 140);
        %s
    }
    on key(F2) { print("cycles $high $low"); }%s
}
"""


def when(tests, code):
    return bytes([0xFF, *tests, 0xFF, len(code) & 255, len(code) >> 8]) + code


def logic(folder, number):
    """A logic's place in VOL.0 and its bytes."""
    with open(f"{folder}/LOGDIR", "rb") as file:
        entry = file.read()[3 * number:3 * number + 3]
    if len(entry) < 3 or entry[0] == 0xFF:
        return None
    at = (entry[0] & 15) << 16 | entry[1] << 8 | entry[2]
    with open(f"{folder}/VOL.0", "rb") as file:
        volume = file.read()
    return volume[at + 5:at + 5 + int.from_bytes(volume[at + 3:at + 5], "little")]


def count(folder, steer):
    """Puts the counting code in front of logic 0."""
    data = logic(folder, 0)
    size = int.from_bytes(data[:2], "little")
    code, messages = data[2:2 + size], data[2 + size:]

    def variable(value):  # `assignn(vN, value)` sets a binding's first value
        places = [i for i in range(len(code) - 2) if code[i] == 3
                  and code[i + 1] >= 32 and code[i + 2] == value]
        assert len(places) == 1, places
        return code[places[0] + 1]

    high, low = variable(101), variable(102)
    for name, value in ((high, 101), (low, 102)):  # they start from 0
        code = code.replace(bytes([3, name, value]), bytes([3, name, 0]))
    assert code.count(bytes([3, 10, 2])) == 1
    code = code.replace(bytes([3, 10, 2]), bytes([3, 10, 0]))
    # No binding uses f250, f251 or v250 here. f251 is set from second 30 on,
    # as the seconds start again from 0 after 59.
    new = when([5, 11, 29], bytes([12, 251]))
    new += when([5, 11, 9, 0xFD, 7, 251], bytes([5, low, 1])
                + when([1, low, 0], bytes([5, high, 1])))
    # Without a direction, right; at the right edge, left; at the left, right.
    for variable, value, direction in ((6, 0, 3), (2, 2, 7), (2, 4, 3)):
        test = [1, variable, value] if steer else [1, 250, 1]
        new += when(test, bytes([3, 6, direction]))
    # show.mem, once, at 40 seconds.
    new += when([5, 11, 39, 0xFD, 7, 250], bytes([12, 250, 0x87]))
    print(f"  and {len(new)} bytes that count")
    code = new + code
    data = len(code).to_bytes(2, "little") + code + messages
    with open(f"{folder}/VOL.0", "r+b") as file:
        at = file.seek(0, 2)
        file.write(b"\x12\x34\0" + len(data).to_bytes(2, "little") + data)
    with open(f"{folder}/LOGDIR", "r+b") as file:
        file.write(bytes([at >> 16, at >> 8 & 255, at & 255]))


def main():
    if sys.argv[1] == "--play":
        name = sys.argv[2]
        play(f"{OUT}/{name}", "28 F2 1.5 shot Return 10 shot", name, "dosbox",
             sys.argv[3], cycles=300)
        os.replace(f"{OUT}/{name}/{name}-dosbox.png", f"{OUT}/{name}-dosbox.png")
        return
    for name, (enter, handlers) in GAMES.items():
        out = f"{OUT}/{name}"
        remove(f"{out}-dosbox.png")
        os.makedirs(out, exist_ok=True)
        beside = name in ("still", "touched")
        view(out, "six.agv", [[(90 if beside else 8, 14, c)] + [(8, 10, c)] * 3 for c in range(1, 7)])
        view(out, "gull.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]])
        view(out, "crab.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]]
             * (6 if name == "turned" else 1))
        with open(f"{out}/sand.agp", "wb") as file:
            file.write(b"\xff")
        with open(f"{out}/game.qv", "w") as file:
            source = SOURCE % (enter, handlers)
            file.write(source.replace("140", "102") if beside else source)
        subprocess.run([f"{ROOT}/target/debug/qvc", "--force", f"{out}/game.qv",
                        "-o", f"{out}/game"], check=True)
        print(name, *(f"logic {n}: {len(data)}" for n in range(256)
                      if (data := logic(f"{out}/game", n))))
        count(f"{out}/game", name not in ("walk", "both", "still", "touched"))
    runs = [subprocess.Popen([sys.executable, __file__, "--play", name, sys.argv[1]])
            for name in GAMES]
    sys.exit(1 if any([run.wait() for run in runs]) else 0)


if __name__ == "__main__":
    main()
