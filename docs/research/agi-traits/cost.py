#!/usr/bin/env python3
"""Measures what the handlers and state of a trait would cost for each object,
if qvc compiled them once per object.

    python3 cost.py                  # prints the sizes of logic 0
    python3 cost.py INTERPRETERDIR   # plays the largest game, off screen

Writes games with N lamps, with what a trait would give them written out in
each, to target/traits, and compiles them with target/debug/qvc. The second
form plays the game with 44 lamps on ScummVM and on a stock interpreter, and
writes sheets of screenshots there. INTERPRETERDIR and the programs needed are
as for ../agi-scripted-motion/run.py.
"""
import os
import subprocess
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(HERE + "/../../..")
OUT = ROOT + "/target/traits"
ART = os.path.relpath(ROOT + "/docs/tutorial/10-the-keepers-logbook/art", OUT)

START = f"""object ego {{ location = shore; view = ego_view; x = 80; y = 140; }}
view ego_view {{ file = "{ART}/ego.agv"; }}
picture shore_picture {{ file = "{ART}/beach.agp"; }}
room shore {{ picture = shore_picture; }}
verb examine {{ grammar = "examine <object>"; default {{ print("You see nothing special about it."); }} }}
verb light {{ grammar = "light <object>"; default {{ print("It doesn't burn."); }} }}
verb douse {{ grammar = "douse <object>"; default {{ print("It isn't burning."); }} }}
"""
HANDLERS = {
    "no handlers": "",
    "handlers": """
    on examine { print("It burns with a steady flame."); }
    on light { print("It is burning already."); }
    on douse { print("It never goes out."); }
""",
    "handlers and state": """
    on examine { if $lit_N { print("It burns with a steady flame."); } else { print("It is not lit."); } }
    on light { if $lit_N { print("It is burning already."); } else { $lit_N = true; print("It glows."); } }
    on douse { if $lit_N { $lit_N = false; print("It goes out."); } else { default(); } }
""",
}


def word(n):
    """A lamp's word, in letters, as a digit in a script is a time to wait."""
    return "lamp" + chr(97 + n // 26) + chr(97 + n % 26)


def game(kind, count):
    """Writes the game, and returns its path."""
    text = START
    for n in range(count):
        if "$lit" in HANDLERS[kind]:
            text += f"var $lit_{n} = false;\n"
        text += (f'object lamp_{n} {{\n    name = "lamp {n}";\n    words = "{word(n)}";\n'
                 "    location = shore;\n" + HANDLERS[kind].replace("_N", f"_{n}") + "}\n")
    path = f"{OUT}/{kind.replace(' ', '-')}-{count}.qv"
    with open(path, "w") as file:
        file.write(text)
    return path


def logic_0(path):
    """Compiles a game, and returns the sizes of logic 0 and of its code."""
    out = path[:-3]
    subprocess.run([ROOT + "/target/debug/qvc", "--force", path, "-o", out], check=True)
    with open(out + "/LOGDIR", "rb") as file:
        entry = file.read(3)
    with open(out + "/VOL.0", "rb") as file:
        file.seek((entry[0] & 15) << 16 | entry[1] << 8 | entry[2])
        header = file.read(7)
    return int.from_bytes(header[3:5], "little"), int.from_bytes(header[5:7], "little")


def sizes():
    counts = (1, 10, 44)
    print("bytes of logic 0, with", ", ".join(map(str, counts)), "lamps, and for each more:")
    for kind in HANDLERS:
        found = [logic_0(game(kind, count)) for count in counts]
        each = (found[-1][1] - found[0][1]) / (counts[-1] - counts[0])
        print(f"{kind}:", ", ".join(str(size) for size, _ in found), f"; {each:.1f}")


def play():
    sys.path.insert(0, HERE + "/../agi-scripted-motion")
    from emulators import main

    def typed(*lines):
        return " ".join(" ".join("space" if c == " " else c for c in line)
                        + " Return .6 shot Return .4" for line in lines)

    first, other, last = word(0), word(42), word(43)
    script = typed(f"examine {first}", f"light {first}", f"light {last}", f"light {last}",
                   f"examine {other}", f"examine {last}", f"douse {last}", f"examine {first}",
                   f"douse {other}", f"take {last}", "i", f"examine {last}")
    main("traits", {"lamps": script}, source=game("handlers and state", 44))


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    if len(sys.argv) > 1:
        play()
    else:
        sizes()
