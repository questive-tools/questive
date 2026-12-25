#!/usr/bin/env python3
"""Writes and plays the hand-assembled AGI 2 probe games of agi-traits.md that
call a method's code in different ways.

    python3 calls.py INTERPRETERDIR

Writes the games to target/calls, plays them off screen, and leaves a sheet of
screenshots for each there. `works` is played on a stock interpreter in
DOSBox-X and on ScummVM. The others time ROUNDS times COPIES runs of the same
small method, on the stock interpreter only, at about the speed of an XT:

    empty     nothing but the loop
    inline    the method's code, copied to each place
    loaded    a call of a logic that load.logics loaded
    unloaded  a call of a logic that is read from disk each time (ROUNDS runs)
    indirect  the code, copied too, on a flag whose number is in a variable

Needs what ../agi-scripted-motion/emulators.py needs.
"""
import os
import subprocess
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
# Both folders have a probe.py; this wants the first one.
sys.path[:0] = [f"{HERE}/../agi-verbs", f"{HERE}/../agi-scripted-motion"]
from emulators import ROOT, play, remove
from probe import assign, isset, keys, negated, said, show, when, write_game

OUT = f"{ROOT}/target/calls"
ROUNDS, COPIES = 250, 20
STATE, NUMBER = 60, 61  # the object's flag, and a variable that holds its number
LOAD, CALL = 0x14, 0x16
TIMED = ("empty", "inline", "loaded", "unloaded", "indirect")


def method(indirect=False):
    """Turns the state on if it is off, and off if it is on."""
    if indirect:
        on, turn_on, turn_off = bytes([0x08, NUMBER]), bytes([0x0F, NUMBER]), bytes([0x10, NUMBER])
    else:
        on, turn_on, turn_off = isset(STATE), bytes([0x0C, STATE]), bytes([0x0D, STATE])
    off_body = turn_on + assign(62, 1)
    on_body = turn_off + assign(62, 0) + b"\xfe" + len(off_body).to_bytes(2, "little")
    return when([on], on_body) + off_body


def timed_game(name):
    body = {"empty": b"", "inline": method() * COPIES,
            "loaded": bytes([CALL, 2]) * COPIES, "unloaded": bytes([CALL, 2]),
            "indirect": (assign(NUMBER, STATE) + method(indirect=True)) * COPIES}[name]
    body += bytes([0x01, 50])  # increment
    # An `if` that jumps back to the start while v50 is below the limit.
    test = b"\xff" + bytes([0x03, 50, ROUNDS]) + b"\xff" + (3).to_bytes(2, "little")
    back = -(len(body) + len(test) + 3)
    commands = assign(50, 0)
    if name == "loaded":
        commands += bytes([LOAD, 2])
    commands += (assign(11, 0) + assign(12, 0) + body + test + b"\xfe"
                 + back.to_bytes(2, "little", signed=True) + show(1))
    return commands, ["%v12 minutes and %v11 seconds"], {"go": 2}, [("?", 0)], [
        (method() + b"\0", [])]


def works_game():
    """`call` calls logic 2, which prints and sets v40, and then prints v40.
    `load` loads it first. `leave` calls logic 3, which changes rooms, and then
    prints, unless changing rooms ends the caller too."""
    call = bytes([CALL, 2]) + show(1)
    commands = (assign(40, 0) + when([said(2)], call)
                + when([said(3)], bytes([LOAD, 2]) + call)
                + when([said(4)], bytes([CALL, 3]) + show(2)))
    return commands, ["Back in logic 0, with %v40.", "Still in logic 0."], {
        "call": 2, "load": 3, "leave": 4}, [("?", 0)], [
        (show(1) + assign(40, 7) + b"\0", ["In logic 2."]),
        (show(1) + bytes([0x12, 1]) + show(2) + b"\0", ["Leaving.", "Still in logic 3."])]


def script(name):
    if name == "works":
        one = keys("call") + "shot Return .4 "
        return one + keys("load") + "shot Return .4 " + one + keys("leave") + "shot"
    return "g o Return 18 shot 4 shot"


def main():
    if sys.argv[1] == "--play":
        name, emulator, interpreter = sys.argv[2:]
        play(f"{OUT}/{name}", script(name), name, emulator, interpreter,
             cycles=3000 if name == "works" else 300)
        return
    write_game(f"{OUT}/works/game", *works_game())
    for name in TIMED:
        write_game(f"{OUT}/{name}/game", *timed_game(name))
    print(f"the method is {len(method())} bytes, or {len(method(indirect=True))} indirect")
    runs = [("works", "scummvm"), ("works", "dosbox"), *((name, "dosbox") for name in TIMED)]
    for name, emulator in runs:
        remove(f"{OUT}/{name}/{name}-{emulator}.png")
    players = [subprocess.Popen([sys.executable, __file__, "--play", *run, sys.argv[1]])
               for run in runs]
    failed = [run for run, player in zip(runs, players) if player.wait()]
    if failed:
        sys.exit(f"failed: {failed}")


if __name__ == "__main__":
    main()
