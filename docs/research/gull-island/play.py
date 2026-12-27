#!/usr/bin/env python3
"""Plays Gull Island's walkthrough, on a stock interpreter in DOSBox-X and on
ScummVM, off screen.

    python3 play.py INTERPRETERDIR

Reads the steps from WALKTHROUGH.md of tutorial chapter 14, compiles the
chapter with target/debug/qvc, and writes the screens to
target/gull-island/walkthrough-dosbox.png and walkthrough-scummvm.png. A third
run, in memory-dosbox.png, is of a copy in which F8 shows the interpreter's
report of its memory, pressed in each room. It takes about five minutes.
"""
import os
import shutil
import subprocess
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE + "/../agi-scripted-motion")
from emulators import ROOT, play, remove

CHAPTER = ROOT + "/docs/tutorial/14-a-light-in-the-dark"
OUT = ROOT + "/target/gull-island"
# Closes messages, with a picture of each of the first few.
CLOSE = "shot Return .5 "


def steps(memory):
    """The walkthrough's steps, as keys for the emulators."""
    report = "F8 .6 shot Return .4 " if memory else ""
    keys = CLOSE * 4 + "Return .5 " + report
    walked = False
    for line in open(CHAPTER + "/WALKTHROUGH.md"):
        cells = [cell.strip() for cell in line.split("|")]
        if len(cells) != 5 or not cells[1].isdigit():
            continue
        step = cells[2]
        if step.startswith("Walk"):
            if not walked:  # below the rock first
                keys += "Down 1.6 Down .3 "
                walked = True
            arrow = {"Walk east": "Right", "Walk west": "Left"}[step]
            # The first message on arriving waits for Enter. Then ego walks
            # on, until the same key stops it.
            keys += f"{arrow} 17 " + CLOSE * 4 + f"Return .5 {arrow} .3 " + report
        else:
            typed = " ".join("space" if key == " " else key for key in step.strip("`"))
            messages = 5 if step.startswith("`light") else 3 if step.startswith("`enter") else 2
            keys += typed + " Return 1.5 " + CLOSE * messages + "Return .3 "
            if step.startswith(("`enter", "`light")):
                keys += report
    return keys + "shot"


def show_memory(folder):
    """Puts code in front of logic 0 that shows the memory on F8."""
    with open(folder + "/LOGDIR", "rb") as file:
        logdir = bytearray(file.read())
    with open(folder + "/VOL.0", "rb") as file:
        volume = file.read()
    at = (logdir[0] & 15) << 16 | logdir[1] << 8 | logdir[2]
    data = volume[at + 5:at + 5 + int.from_bytes(volume[at + 3:at + 5], "little")]
    size = int.from_bytes(data[:2], "little")

    def when(tests, code):
        return bytes([0xFF, *tests, 0xFF]) + len(code).to_bytes(2, "little") + code

    # Once: set.key(0, 66, c49). No key of the game uses c49, nor any flag f250.
    new = when([0xFD, 7, 250], bytes([12, 250, 0x79, 0, 66, 49]))
    new += when([12, 49], bytes([0x87]))  # show.mem()
    print(f"the memory report adds {len(new)} bytes")
    data = (size + len(new)).to_bytes(2, "little") + new + data[2:]
    place = len(volume)
    logdir[:3] = bytes([place >> 16, place >> 8 & 255, place & 255])
    with open(folder + "/LOGDIR", "wb") as file:
        file.write(logdir)
    with open(folder + "/VOL.0", "wb") as file:
        file.write(volume + bytes([0x12, 0x34, 0]) + len(data).to_bytes(2, "little") + data)


def main():
    if sys.argv[1] == "--play":
        name = sys.argv[2]
        play(f"{OUT}/{name}", steps(name == "memory"), name, *sys.argv[3:])
        return
    runs = []
    for name in ("walkthrough", "memory"):
        folder = f"{OUT}/{name}"
        os.makedirs(folder, exist_ok=True)
        subprocess.run([ROOT + "/target/debug/qvc", "--force", CHAPTER + "/island.qv",
                        "-o", folder + "/game"], check=True)
        if name == "memory":
            show_memory(folder + "/game")
        for emulator in ("dosbox", "scummvm") if name == "walkthrough" else ("dosbox",):
            remove(f"{OUT}/{name}-{emulator}.png")
            runs.append((name, emulator, subprocess.Popen(
                [sys.executable, sys.argv[0], "--play", name, emulator, sys.argv[1]])))
    failed = False
    for name, emulator, run in runs:
        status = run.wait()
        failed = failed or status != 0
        print(name, emulator, "failed" if status else "done")
        if not status:
            shutil.move(f"{OUT}/{name}/{name}-{emulator}.png", f"{OUT}/{name}-{emulator}.png")
    sys.exit(failed)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    main()
