#!/usr/bin/env python3
"""Writes and plays the hand-assembled AGI 2 probe games of agi-verbs.md.

    python3 probe.py INTERPRETERDIR

Writes the games to target/verbs, plays them off screen, and leaves a sheet of
screenshots for each there: `match` on a stock interpreter in DOSBox-X and on
ScummVM, and `pairs` and `stages`, which are timed, on the stock interpreter
only, at about the speed of an XT. It also prints the size of the timed code.
Needs what ../agi-scripted-motion/emulators.py needs.

    match   finds the objects of a sentence first, and then its verb
    pairs   tries VERBS verbs with each of OBJECTS objects, 100 times
    stages  finds one of OBJECTS objects, then one of VERBS verbs, 250 times
"""
import os
import shutil
import subprocess
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, f"{HERE}/../agi-scripted-motion")
from emulators import ROOT, play, remove

OUT = f"{ROOT}/target/verbs"
VERBS, OBJECTS = 10, 44
ROUNDS = {"pairs": 100, "stages": 250}
ANY, REST = 1, 9999


def xor(data):
    key = b"Avis Durgan"
    return bytes(c ^ key[i % len(key)] for i, c in enumerate(data))


def when(tests, body):
    return (b"\xff" + b"".join(tests) + b"\xff"
            + len(body).to_bytes(2, "little") + body)


def negated(test):
    return b"\xfd" + test


def positive(var):
    return bytes([0x05, var, 0])  # greatern


def isset(flag):
    return bytes([0x07, flag])


def said(*groups):
    return bytes([0x0E, len(groups)]) + b"".join(
        g.to_bytes(2, "little") for g in groups)


def assign(var, value):
    return bytes([0x03, var, value])


def show(message):
    return bytes([0x65, message])


RESET_MATCHED = bytes([0x0D, 4])


def write_game(folder, commands, messages, words, items, logics=()):
    """Writes a game that runs `commands` in logic 0 when a line is typed.
    `logics` are the code and messages of logic 2 and those after it."""
    start = (bytes([0x0C, 200]) + assign(10, 2) + b"\x78"  # accept.input
             + bytes([0x12, 1]))  # new.room
    entry = (assign(200, 0) + bytes([0x18, 200, 0x19, 200]) + b"\x1a")
    code = (when([negated(isset(200))], start) + when([isset(5)], entry)
            + when([isset(2)], commands) + b"\x00")

    def logic(code, messages):
        table, text = b"", b""
        for message in messages:
            table += (2 + 2 * len(messages) + len(text)).to_bytes(2, "little")
            text += message.encode() + b"\0"
        end = 2 + len(table) + len(text)
        return (len(code).to_bytes(2, "little") + code + bytes([len(messages)])
                + end.to_bytes(2, "little") + table + xor(text))

    volume, files = b"", {"VIEWDIR": b"", "SNDDIR": b""}
    for name, resources in (("LOGDIR", [logic(code, messages), logic(b"\0", []),
                                        *(logic(*other) for other in logics)]),
                            ("PICDIR", [bytes([0xF0, 0, 0xF8, 0, 0, 0xFF])])):
        files[name] = b""
        for resource in resources:
            files[name] += len(volume).to_bytes(3, "big")
            volume += b"\x12\x34\x00" + len(resource).to_bytes(2, "little") + resource
    files["VOL.0"] = volume

    body, index, last = b"", [0] * 26, ""
    for word in sorted(words):
        letter = ord(word[0]) - ord("a")
        if not index[letter]:
            index[letter], last = 52 + len(body), ""
        shared = len(os.path.commonprefix([word, last]))
        rest = bytearray(ord(c) ^ 0x7F for c in word[shared:])
        rest[-1] |= 0x80
        body += bytes([shared]) + rest + words[word].to_bytes(2, "big")
        last = word
    files["WORDS.TOK"] = b"".join(i.to_bytes(2, "big") for i in index) + body + b"\0"

    table, names = b"", b""
    for name, room in items:
        table += (3 * len(items) + len(names)).to_bytes(2, "little") + bytes([room])
        names += name.encode() + b"\0"
    files["OBJECT"] = xor((3 * len(items)).to_bytes(2, "little") + b"\x10" + table + names)

    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    for name, data in files.items():
        with open(f"{folder}/{name}", "wb") as file:
            file.write(data)


def match_game():
    """v40 to v42 are the objects that are the 2nd, 3rd and 4th words, v43 the
    room of the first of them, and v44 the sentence that matched."""
    (look, unlock, light, at, with_, pick, up, around, turn, open_, shut,
     care) = range(2, 14)
    nouns = [20, 21, 22, light]  # shell, key, chest, and lamp, also `light`
    words = {"the": 0, "a": 0, "i": 19, "look": look, "unlock": unlock,
             "light": light, "at": at, "with": with_, "pick": pick, "up": up,
             "around": around, "turn": turn, "open": open_, "shut": shut,
             "care": care, "shell": 20, "key": 21, "chest": 22}
    commands = b"".join(assign(var, 0) for var in range(40, 45))
    for item, noun in enumerate(nouns, 1):
        for before in (1, 2, 3):
            commands += when([said(*[ANY] * before, noun, REST)],
                             assign(39 + before, item) + RESET_MATCHED)
    commands += bytes([0x61, 40, 43])  # get.room.v
    sentences = [
        (look,), (look, at, ANY), (unlock,), (unlock, ANY),
        (unlock, ANY, with_, ANY), (pick, up, ANY), (light, ANY),
        # A sentence with an object and one with a word there, in both orders.
        (look, ANY), (look, around), (turn, around), (turn, ANY),
        (open_, ANY, with_, ANY), (open_, ANY, with_, care),
        (shut, ANY, with_, care), (shut, ANY, with_, ANY)]
    for number, sentence in enumerate(sentences, 1):
        # said() comes last, so it is not run, and cannot set flag 4, unless
        # there is an object wherever the sentence has one.
        objects = [positive(39 + n) for n, word in enumerate(sentence) if word == ANY]
        commands += when([*objects, said(*sentence)], assign(44, number))
    commands += show(1)
    return commands, ["sentence %v44, words 2 to 4 are objects %v40 %v41 %v42, "
                      "the first in room %v43, unknown word %v9"], words, [
        ("?", 0), ("shell", 1), ("key", 255), ("chest", 0), ("lamp", 1)]


def timed_game(name):
    """Runs the tests ROUNDS[name] times on a line that only the last test
    matches, so that every test is made."""
    verb = range(2, 2 + VERBS)
    noun = range(100, 100 + OBJECTS)
    if name == "stages":
        tests = b"".join(when([said(ANY, n, REST)], assign(40, i) + RESET_MATCHED)
                         for i, n in enumerate(noun, 1))
        tests += b"".join(when([positive(40), said(v, ANY)], assign(41, i))
                          for i, v in enumerate(verb))
    else:
        tests = b"".join(when([said(v, n)], assign(40, i) + assign(41, v))
                         for v in verb for i, n in enumerate(noun))
    # The last round's match must not stop this one's said() from being tried.
    body = RESET_MATCHED + assign(40, 0) + tests + bytes([0x01, 50])  # increment
    # An `if` that jumps back to the start while v50 is below the limit.
    test = b"\xff" + bytes([0x03, 50, ROUNDS[name]]) + b"\xff" + (3).to_bytes(2, "little")
    back = -(len(body) + len(test) + 3)
    loop = body + test + b"\xfe" + back.to_bytes(2, "little", signed=True)
    commands = (assign(50, 0) + assign(11, 0) + assign(12, 0) + loop + show(1))
    words = {"a": 0, "i": 98, "verb": verb[-1], "noun": noun[-1]}
    return commands, ["%v12 minutes and %v11 seconds"], words, [("?", 0)], len(tests)


def keys(line):
    typed = " ".join("space" if c == " " else c for c in line)
    return f"{typed} Return .5 shot Return .4 "


GAMES = {
    "match": "".join(map(keys, (
        "look", "look at the shell", "unlock", "unlock chest",
        "unlock the chest with the key", "unlock key with shell",
        "pick up the light", "light light", "light shell", "look shell",
        "unlock chest with", "look at xyzzy", "shell key", "look look look key",
        "look around", "turn around", "turn shell",
        "open chest with care", "open chest with key",
        "shut chest with care", "shut chest with key"))),
    "pairs": "v e r b space n o u n Return 30 shot 5 shot",
    "stages": "v e r b space n o u n Return 30 shot 5 shot",
}


def main():
    if sys.argv[1] == "--play":
        name, emulator, interpreter = sys.argv[2:]
        play(f"{OUT}/{name}", GAMES[name], name, emulator, interpreter,
             cycles=3000 if name == "match" else 300)
        return
    write_game(f"{OUT}/match/game", *match_game())
    for name in ("pairs", "stages"):
        *game, size = timed_game(name)
        write_game(f"{OUT}/{name}/game", *game)
        print(f"{name}: {size} bytes for {VERBS} verbs and {OBJECTS} objects")
    runs = [("match", "scummvm"), ("match", "dosbox"), ("pairs", "dosbox"),
            ("stages", "dosbox")]
    for name, emulator in runs:
        remove(f"{OUT}/{name}/{name}-{emulator}.png")
    players = [subprocess.Popen([sys.executable, __file__, "--play", *run, sys.argv[1]])
               for run in runs]
    failed = [run for run, player in zip(runs, players) if player.wait()]
    if failed:
        sys.exit(f"failed: {failed}")


if __name__ == "__main__":
    main()
