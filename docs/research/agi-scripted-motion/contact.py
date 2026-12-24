#!/usr/bin/env python3
"""Tries ways to notice that `ego` touches another object, off screen on
ScummVM and on a stock interpreter in DOSBox-X.

    python3 contact.py INTERPRETERDIR [GAME...]

Compiles small games with target/debug/qvc, puts hand-assembled code in front
of their logic 0, plays them all at once, and writes
target/contact/NAME-scummvm.png and NAME-dosbox.png for each:

    numbers   what the interpreter's `distance` gives. Each report is the
              distance from `ego`, 7 wide at 0 167, to an object 16 wide at
              0 167, one 5 wide at 40 100, one that is never shown, and one 10
              wide at 145 9; and the same with the first at 10 160.
    slowR, evenR, fastR
              an object goes to and fro at 1, 2 or 4 pixels in each cycle
              through `ego`, who is knocked 8 pixels away at 2. The code in
              front notices contact. R is for how many cycles the two must be
              apart before they can touch anew: 1 or 10. The reports give how
              often they touched, how often `ego` was knocked back, and both
              places. `ego` stands, then walks into the object.
    without, far, near
              measure.py's game with a patrol, at about the speed of an XT, on
              the stock interpreter only: without the code in front, with the
              object always too far away, and with it always touching. The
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
object ego { location = beach; view = seven; x = 0; y = 167; }
view seven { file = "seven.agv"; }
view sixteen { file = "sixteen.agv"; }
view five { file = "five.agv"; }
view ten { file = "ten.agv"; }
unmanaged object same { view = sixteen; }
unmanaged object near { view = five; }
unmanaged object hidden { view = five; }
unmanaged object far { view = ten; }
picture sand { file = "sand.agp"; }
var $a = 101;
var $b = 102;
var $c = 103;
var $d = 104;
room beach {
    picture = sand;
    on enter { same.show(0, 167); near.show(40, 100); far.show(145, 9); }
    on key(F2) { print("$a $b $c $d"); }
    on key(F3) { same.show(10, 160); }
}
"""
# The code in front sets a flag as they touch. The room's test for F4 is
# changed to one of that flag.
ZZA = """
object ego { location = beach; view = hero; x = 70; y = 122; }
view hero { file = "hero.agv"; }
view zza_view { file = "zza.agv"; }
unmanaged object zza { view = zza_view; }
picture sand { file = "sand.agp"; }
var $touches = 0;
var $hits = 0;
room beach {
    picture = sand;
    on enter { zza.show(4, 120); zza.walk_to(140, 120, STEP); }
    on walk_end(zza) {
        if zza.is_facing(east) { zza.walk_to(4, 120, STEP); }
        else { zza.walk_to(140, 120, STEP); }
    }
    on key(F4) {
        $touches += 1;
        if ego.has_control() {
            $hits += 1;
            let $e = ego.x();
            let $z = zza.x();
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
}
"""
STEPS = {"slow": 1, "even": 2, "fast": 4}
F = "F2 .4 shot Return .3 "
GAMES = {"numbers": "1 " + F + "F3 .5 " + F}
GAMES.update({f"{name}{apart}": "1 " + (F + "3 ") * 4 + "Left 2 Left .3 " + F + "Right 3 Right .3 " + F
              for name in STEPS for apart in (1, 10)})
# The width and reach for the code in front, if any.
SPEEDS = {"without": None, "far": (16, REACH), "near": (150, 60)}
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


def distances(code):
    """`distance` from `ego` to objects 1 to 4, in the variables that start as
    101 to 104."""
    out = b""
    for number in range(1, 5):
        places = [i for i in range(len(code) - 2) if code[i] == 3
                  and code[i + 1] >= 32 and code[i + 2] == 100 + number]
        assert len(places) == 1, places
        out += bytes([0x45, 0, number, code[places[0] + 1]])
    assert code[-1] == 0  # `return`, which ends logic 0
    return code[:-1] + out + b"\0"


def contact(width, reach, apart, number=1):
    """Sets f252 in the cycle in which `ego` and an object begin to touch.

    v245 counts down the cycles until they can touch anew. v246 is their
    distance, v247 the rows between them, v248 and v249 their rows.
    """
    touching = when([1, 245, 0], bytes([12, 252])) + bytes([3, 245, apart])
    rows = when([6, 248, 249], bytes([4, 247, 248, 8, 247, 249]))
    rows += when([0xFD, 6, 248, 249], bytes([4, 247, 249, 8, 247, 248]))
    near = bytes([0x27, 0, 247, 248, 0x27, number, 247, 249]) + rows
    near += bytes([8, 246, 247])  # what is left is along x
    near += when([3, 247, reach + 1, 3, 246, width], bytes([12, 253]))
    new = bytes([13, 252, 13, 253, 0x45, 0, number, 246])
    new += when([3, 246, width + reach], near)
    new += when([7, 253], touching)
    new += when([0xFD, 7, 253, 5, 245, 0], bytes([2, 245]))
    print(f"  {len(new)} bytes that notice contact")
    return new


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
    assert len(tests) == 2 and len(ours) == 1, (tests, ours)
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
    view(out, "hero.agv", [[(16, 32, c)] for c in range(1, 5)] + [[(18, 32, c)] * 4 for c in (5, 6)])
    view(out, "zza.agv", [[(16, 32, 12)]])
    with open(f"{out}/sand.agp", "wb") as file:
        file.write(b"\xff")
    kind = name.rstrip("0123456789")
    with open(f"{out}/game.qv", "w") as file:
        file.write(SOURCE % MEASURED["patrol"] if name in SPEEDS else
                   NUMBERS if kind == "numbers" else ZZA.replace("STEP", str(STEPS[kind])))
    subprocess.run([f"{ROOT}/target/debug/qvc", "--force", f"{out}/game.qv",
                    "-o", f"{out}/game"], check=True)
    print(name)
    if name in SPEEDS:
        if SPEEDS[name]:
            new = contact(*SPEEDS[name], 10, number=3)  # the crab
            patch(f"{out}/game", 0, lambda code: new + code)
        count(f"{out}/game", True)
    elif kind == "numbers":
        patch(f"{out}/game", 0, distances)
    else:
        new = contact(16, REACH, int(name[len(kind):]))
        patch(f"{out}/game", 0, lambda code: new + code)
        patch(f"{out}/game", 1, on_flag)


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
