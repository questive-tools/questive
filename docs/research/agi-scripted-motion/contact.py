#!/usr/bin/env python3
"""Tries ways to notice that `ego` touches another object, off screen on
ScummVM and on a stock interpreter in DOSBox-X.

    python3 contact.py INTERPRETERDIR [GAME...]

Compiles small games with target/debug/qvc, puts hand-assembled code into
their logics, plays them all at once, and writes
target/contact/NAME-scummvm.png and NAME-dosbox.png for each:

    numbers   what the interpreter's `distance` gives. Each report is the
              distance from `ego`, 7 wide at 16 167, to an object 16 wide at
              0 167, one 5 wide at 40 100, one that is never shown, one 10
              wide at 145 9, and one 16 wide at 23 167; and the same with the
              first at 10 160. The first and last are just beside `ego`.
    edges     objects around `ego`, 7 wide at 70 120, some touching it by the
              last pixel or row and some just not. The report has two digits
              for each: whether it ever touched, and whether it ever did not.
              Then the same after `ego` has shown a loop 10 wide. AROUND says
              what is expected.
    entry     an object shown overlapping `ego` by a pixel, which `on enter`
              also sends away for good, 4 pixels in each cycle. `ego` visits
              the room twice, and they touch on each visit.
    late      the same, but contact is looked for before the entry code instead
              of after it, and so first in the second cycle. They touch only on
              the first visit, when the interpreters move the object for the
              first time a cycle later than on the second.
    slowR, evenR, fastR
              an object goes to and fro at 1, 2 or 4 pixels in each cycle
              through `ego`, who is knocked 8 pixels away at 2. The code
              notices contact. R is for how many cycles the two must be
              apart before they can touch anew: 1 or 10. The reports give how
              often they touched, how often `ego` was knocked back, and both
              places. `ego` stands, then walks into the object.
    without, far, near
              measure.py's game with a patrol, at about the speed of an XT, on
              the stock interpreter only: without the code, with the object always
              too far away, and with it always touching. The
              report gives the cycles in 20 seconds, as for measure.py.
"""
import os
import subprocess
import sys

sys.dont_write_bytecode = True
from emulators import DIALOGS, ROOT, play, remove, view
from measure import GAMES as MEASURED, SOURCE, count, logic, when

OUT = f"{ROOT}/target/contact"
REACH = 4  # rows
NUMBERS = """
object ego { location = beach; view = seven; x = 16; y = 167; }
view seven { file = "seven.agv"; }
view sixteen { file = "sixteen.agv"; }
view five { file = "five.agv"; }
view ten { file = "ten.agv"; }
unmanaged object same { view = sixteen; }
unmanaged object near { view = five; }
unmanaged object hidden { view = five; }
unmanaged object far { view = ten; }
unmanaged object right { view = sixteen; }
picture sand { file = "sand.agp"; }
var $a = 101;
var $b = 102;
var $c = 103;
var $d = 104;
var $e = 105;
room beach {
    picture = sand;
    on enter { same.show(0, 167); near.show(40, 100); far.show(145, 9); right.show(23, 167); }
    on key(F2) { print("$a $b $c $d $e"); }
    on key(F3) { same.show(10, 160); }
}
"""
# What stands around `ego` in `edges`: view, x, y, and whether it touches. The
# first cel of `wider` and of `narrower` is 16 wide, the second 25 and 9.
AROUND = [("sixteen", 77, 120, 0), ("sixteen", 76, 120, 1), ("sixteen", 54, 120, 0),
          ("sixteen", 55, 120, 1), ("sixteen", 66, 124, 1), ("sixteen", 66, 125, 0),
          ("sixteen", 66, 116, 1), ("sixteen", 66, 115, 0), ("wider", 77, 120, 0),
          ("wider", 54, 120, 0), ("narrower", 76, 120, 1), ("narrower", 55, 120, 1)]
EDGES = """
object ego { location = beach; view = hero; x = 70; y = 120; }
view hero { file = "seven_ten.agv"; }
view sixteen { file = "sixteen.agv"; }
view wider { file = "wider.agv"; }
view narrower { file = "narrower.agv"; }
picture sand { file = "sand.agp"; }
""" + "".join(f"unmanaged object o{n} {{ view = {v}; }}\n"
              for n, (v, *_) in enumerate(AROUND)) + "".join(
    f"var $a{n} = {101 + 2 * n};\nvar $b{n} = {102 + 2 * n};\n"
    for n in range(len(AROUND))) + "room beach {\n    picture = sand;\n    on enter {" + "".join(
    f" o{n}.show({x}, {y});" for n, (_, x, y, _) in enumerate(AROUND)) + """ }
    on key(F2) { print(\"""" + " ".join(f"$a{n}$b{n}" for n in range(len(AROUND))) + """\"); }
    on key(F3) { with ego.suspend_control { ego.play(4, 10); } }
}
"""
# The code sets a flag as they touch. The room's test for F4 is
# changed to one of that flag.
ZZA = """
object ego { location = FIRST; view = hero; x = 70; y = 122; }
view hero { file = "hero.agv"; }
view zza_view { file = "zza.agv"; }
unmanaged object zza { view = zza_view; }
picture sand { file = "sand.agp"; }
var $touches = 0;
var $hits = 0;
room beach {
    picture = sand;
    on enter { START }
TURN    on key(F4) {
        $touches += 1;
        if ego.has_control() {
            $hits += 1;
            let $e = ego.x() + 8;
            let $z = zza.x() + 8;
            with ego.suspend_control {
                if $z < $e { ego.play(5, 1); ego.walk(east, 8, 2); }
                else { ego.play(4, 1); ego.walk(west, 8, 2); }
            }
        }
    }
    on key(F2) {
        let $e = ego.x();
        let $z = zza.x();
        print("touches $touches hits $hits ego $e zza $z");
    }
BACK}
DOCK"""
TURN = """    on walk_end(zza) {
        if zza.is_facing(east) { zza.walk_to(4, 120, STEP); }
        else { zza.walk_to(140, 120, STEP); }
    }
"""
BACK = "    on key(F8) { ego.move_to(dock); }\n"
DOCK = """room dock {
    picture = sand;
    on key(F8) { ego.move_to(beach, 70, 122); }
}
"""
START = "zza.show(4, 120); zza.walk_to(140, 120, STEP);"
ENTRY = "zza.show(55, 120); zza.walk_to(3, 120, 4);"
STEPS = {"slow": 1, "even": 2, "fast": 4}
F = "F2 .4 shot Return .3 "
GAMES = {"numbers": "1 " + F + "F3 .5 " + F, "edges": "3 " + F + "F3 .5 shot 3 " + F,
         "entry": "1 F8 2 F8 1 F8 2 " + F, "late": "1 F8 2 F8 1 F8 2 " + F}
GAMES.update({f"{name}{apart}": "1 " + (F + "3 ") * 4 + "Left 2 Left .3 " + F + "Right 3 Right .3 " + F
              for name in STEPS for apart in (1, 10)})
# The widths and the reach for the code, if any.
SPEEDS = {"without": None, "far": (8, 6, REACH), "near": (100, 100, 60)}
GAMES.update({name: "28 F2 1.5 shot" for name in SPEEDS})


def patch(folder, number, change):
    """Replaces the code of a logic by what `change` makes of it."""
    data = logic(folder, number)
    size = int.from_bytes(data[:2], "little")
    code = change(data[2:2 + size])
    data = len(code).to_bytes(2, "little") + code + data[2 + size:]
    with open(f"{folder}/VOL.0", "r+b") as file:
        at = file.seek(0, 2)
        file.write(b"\x12\x34\0" + len(data).to_bytes(2, "little") + data)
    with open(f"{folder}/LOGDIR", "r+b") as file:
        file.seek(3 * number)
        file.write(bytes([at >> 16, at >> 8 & 255, at & 255]))


def variable(code, value):
    """The variable that starts as `value`."""
    places = [i for i in range(len(code) - 2) if code[i] == 3
              and code[i + 1] >= 32 and code[i + 2] == value]
    assert len(places) == 1, places
    return code[places[0] + 1]


def distances(code):
    """`distance` from `ego` to objects 1 to 5, in the variables that start as
    101 to 105."""
    assert code[-1] == 0  # `return`, which ends logic 0
    return code[:-1] + b"".join(bytes([0x45, 0, number, variable(code, 100 + number)])
                                for number in range(1, 6)) + b"\0"


def after_entry(code, new):
    """Puts code into a room's logic just after what it does on entry."""
    assert code[:4] == bytes([0xFF, 7, 5, 0xFF]), code[:8]
    at = 6 + int.from_bytes(code[4:6], "little")
    return code[:at] + new + code[at:]


def touching(ego, width, reach, number, cel):
    """Sets f253 if `ego` and an object touch, and else resets it. The first two
    are the widths of their bodies, and `cel` that of the widest cel of either.

    v236 to v239 are x and y of the two, v240 to v243 what is just past them.
    """
    test = bytes([0x27, 0, 236, 237, 0x27, number, 238, 239])
    for past, place, size in ((240, 236, ego), (241, 238, width),
                              (242, 237, reach + 1), (243, 239, reach + 1)):
        test += bytes([4, past, place, 5, past, size])
    test += when([6, 240, 238, 6, 241, 236, 6, 242, 239, 6, 243, 237], bytes([12, 253]))
    # No two that touch are farther apart than this.
    far = min(255, max(ego, width) + cel // 2 + reach)
    return bytes([13, 253, 0x45, 0, number, 246]) + when([3, 246, far], test)


def contact(ego, width, reach, apart, number=1, cel=18):
    """Sets f252 in the cycle in which `ego` and an object begin to touch. v245
    counts down the cycles until they can touch anew."""
    new = bytes([13, 252]) + touching(ego, width, reach, number, cel)
    new += when([7, 253], when([1, 245, 0], bytes([12, 252])) + bytes([3, 245, apart]))
    new += when([0xFD, 7, 253, 5, 245, 0], bytes([2, 245]))
    print(f"  {len(new)} bytes that notice contact")
    return new


def watch(game):
    """For each object in `edges`, notes if it ever touches, and if it ever does
    not, in the bindings, which logic 0 gives their first values."""
    first, new = logic(game, 0), b""
    names = [variable(first, 101 + n) for n in range(2 * len(AROUND))]

    def from_zero(code):
        for n, name in enumerate(names):
            code = code.replace(bytes([3, name, 101 + n]), bytes([3, name, 0]))
        return code

    for n in range(len(AROUND)):
        ever, never = names[2 * n:2 * n + 2]
        new += touching(7, 16, REACH, n + 1, 25)
        new += when([7, 253], bytes([3, ever, 1])) + when([0xFD, 7, 253], bytes([3, never, 1]))
    patch(game, 0, from_zero)
    patch(game, 1, lambda code: after_entry(code, new))


def on_flag(code):
    """The test for F4 made one of f252. F4's handler is the one that plays
    a loop, with `end.of.loop`."""
    tests = [i for i in range(len(code) - 3)
             if code[i] == 0xFF and code[i + 1] == 0x0C and code[i + 3] == 0xFF]
    ours = []
    for i in tests:
        size = int.from_bytes(code[i + 4:i + 6], "little")
        if bytes([0x49, 0]) in code[i + 6:i + 6 + size]:  # `end.of.loop`, a play
            ours.append(i)
    assert len(ours) == 1, (tests, ours)
    at = ours[0]
    return code[:at + 1] + bytes([7, 252]) + code[at + 3:]


def build(name):
    out = f"{OUT}/{name}"
    os.makedirs(out, exist_ok=True)
    if name in SPEEDS:
        view(out, "six.agv", [[(8, 14, c)] + [(8, 10, c)] * 3 for c in range(1, 7)])
        view(out, "gull.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]])
        view(out, "crab.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]])
    for file, width in (("seven", 7), ("sixteen", 16), ("five", 5), ("ten", 10)):
        view(out, f"{file}.agv", [[(width, 4, 9)]])
    view(out, "seven_ten.agv", [[(7, 4, 9)]] * 4 + [[(10, 4, 10)] * 2])
    view(out, "wider.agv", [[(16, 4, 9), (25, 4, 10)]])
    view(out, "narrower.agv", [[(16, 4, 9), (9, 4, 10)]])
    view(out, "hero.agv", [[(16, 32, c)] for c in range(1, 5)] + [[(18, 32, c)] * 4 for c in (5, 6)])
    view(out, "zza.agv", [[(16, 32, 12)]])
    with open(f"{out}/sand.agp", "wb") as file:
        file.write(b"\xff")
    kind = name.rstrip("0123456789")
    arriving = name in ("entry", "late")
    with open(f"{out}/game.qv", "w") as file:
        file.write(SOURCE % MEASURED["patrol"] if name in SPEEDS else
                   NUMBERS if name == "numbers" else EDGES if name == "edges" else
                   ZZA.replace("START", ENTRY if arriving else START)
                   .replace("TURN", "" if arriving else TURN)
                   .replace("DOCK", DOCK if arriving else "")
                   .replace("BACK", BACK if arriving else "")
                   .replace("FIRST", "dock" if arriving else "beach")
                   .replace("STEP", str(STEPS.get(kind, 4))))
    subprocess.run([f"{ROOT}/target/debug/qvc", "--force", f"{out}/game.qv",
                    "-o", f"{out}/game"], check=True)
    print(name)
    game = f"{out}/game"
    if name in SPEEDS:
        if SPEEDS[name]:
            new = contact(*SPEEDS[name], 10, number=3)  # the crab
            patch(game, 1, lambda code: after_entry(code, new))
        count(game, True)
    elif name == "numbers":
        patch(game, 0, distances)
    elif name == "edges":
        watch(game)
        print("  expected", *(f"{touch}{1 - touch}" for *_, touch in AROUND))
    else:
        apart = 10 if arriving else int(name[len(kind):])
        new = contact(16, 16, REACH, apart)
        if name == "late":
            patch(game, 1, lambda code: new + on_flag(code))
        else:
            patch(game, 1, lambda code: after_entry(on_flag(code), new))


def main():
    if sys.argv[1] == "--play":
        _, _, name, emulator, interpreter = sys.argv
        play(f"{OUT}/{name}", GAMES[name], name, emulator, interpreter,
             **({"cycles": 300} if name in SPEEDS else {}))
        sheet = f"{name}-{emulator}.png"
        os.replace(f"{OUT}/{name}/{sheet}", f"{OUT}/{sheet}")
        return
    names = sys.argv[2:] or list(GAMES)
    for name in names:
        for emulator in DIALOGS:
            remove(f"{OUT}/{name}-{emulator}.png")
        build(name)
    runs = [subprocess.Popen([sys.executable, __file__, "--play", name, emulator, sys.argv[1]])
            for name in names for emulator in DIALOGS
            if emulator == "dosbox" or name not in SPEEDS]
    sys.exit(1 if any([run.wait() for run in runs]) else 0)


if __name__ == "__main__":
    main()
