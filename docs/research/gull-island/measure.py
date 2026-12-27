#!/usr/bin/env python3
"""Measures the finished Gull Island: what its files hold, and how many of the
interpreter's variables and flags its logics use.

    python3 measure.py GAMEDIR

GAMEDIR holds the compiled game. The logics are decoded instruction by
instruction, and the script stops at one it does not know, so nothing is
missed. Variables and flags below 32 belong to the interpreter.
"""
import os
import sys

# Each instruction's name and arguments, as src/agi/logic.rs writes them: v is
# a variable, f a flag, and n anything else.
ACTIONS = {
    0x00: "", 0x03: "vn", 0x04: "vv", 0x05: "vn", 0x06: "vv", 0x07: "vn", 0x08: "vv",
    0xA5: "vn", 0xA6: "vv", 0xA7: "vn", 0xA8: "vv", 0x0C: "f", 0x0D: "f", 0x0E: "f",
    0x12: "n", 0x17: "v", 0x18: "v", 0x19: "v", 0x1A: "", 0x1B: "v", 0x1E: "n", 0x1F: "v",
    0x21: "n", 0x23: "n", 0x24: "n", 0x25: "nnn", 0x26: "nvv", 0x27: "nvv", 0x29: "nn",
    0x2A: "nv", 0x2B: "nn", 0x2C: "nv", 0x2D: "n", 0x2E: "n", 0x2F: "nn", 0x31: "nv",
    0x32: "nv", 0x33: "nv", 0x35: "nv", 0x3D: "n", 0x43: "n", 0x45: "nnv", 0x46: "n",
    0x47: "n", 0x48: "n", 0x49: "nf", 0x4C: "nv", 0x4D: "n", 0x4F: "nv", 0x52: "nvvvf",
    0x57: "nv", 0x5C: "n", 0x5D: "v", 0x5E: "n", 0x5F: "nv", 0x60: "vv", 0x61: "vv",
    0x65: "n", 0x72: "nn", 0x78: "", 0x79: "nnn", 0x7C: "", 0x7D: "", 0x7E: "", 0x80: "",
    0x83: "", 0x84: "", 0x86: "n",
}
TESTS = {
    0x01: "vn", 0x02: "vv", 0x03: "vn", 0x04: "vv", 0x05: "vn", 0x06: "vv", 0x07: "f",
    0x09: "n", 0x0A: "nv", 0x0C: "n",
}


def used(code):
    """The variables and flags in a logic's code."""
    found = {"v": set(), "f": set()}

    def arguments(at, kinds):
        for kind in kinds:
            if kind in found:
                found[kind].add(code[at])
            at += 1
        return at

    at = 0
    while at < len(code):
        if code[at] != 0xFF:
            at = arguments(at + 1, ACTIONS[code[at]])
            continue
        at += 1
        while code[at] != 0xFF:
            if code[at] == 0xFD:  # not
                at += 1
            elif code[at] == 0x0E:  # said
                at += 2 + 2 * code[at + 1]
            else:
                at = arguments(at + 1, TESTS[code[at]])
        at += 3  # and the length of the block, which is decoded as it comes
    assert at == len(code)
    return found["v"], found["f"]


def message_variables(text):
    """The variables that messages show, as %vN."""
    return {int(part[:len(part) - len(part.lstrip(b"0123456789"))])
            for part in text.split(b"%v")[1:]}


def main(folder):
    files = {name: open(f"{folder}/{name}", "rb").read() for name in
             ("LOGDIR", "PICDIR", "VIEWDIR", "SNDDIR", "OBJECT", "WORDS.TOK", "VOL.0")}
    print("files:", ", ".join(f"{name} {len(data)}" for name, data in sorted(files.items())))
    print("in all:", sum(map(len, files.values())), "bytes")

    def resources(directory):
        entries, volume = files[directory], files["VOL.0"]
        for number in range(len(entries) // 3):
            a, b, c = entries[3 * number:3 * number + 3]
            if a != 0xFF:
                at = (a & 15) << 16 | b << 8 | c
                yield number, volume[at + 5:at + 5 + int.from_bytes(volume[at + 3:at + 5], "little")]

    for directory in ("PICDIR", "VIEWDIR"):
        sizes = [len(data) for _, data in resources(directory)]
        print(f"{directory}: {len(sizes)}, of {sum(sizes)} bytes in all, the largest {max(sizes)}")
    variables, flags, logics = set(), set(), []
    for number, data in resources("LOGDIR"):
        size = int.from_bytes(data[:2], "little")
        v, f = used(data[2:2 + size])
        count = data[2 + size]
        # The texts, encrypted with this key, follow the messages' offsets.
        start = 2 + size + 3 + 2 * count
        key = b"Avis Durgan"
        text = bytes(byte ^ key[i % len(key)] for i, byte in enumerate(data[start:]))
        variables |= v | message_variables(text)
        flags |= f
        logics.append(len(data))
        print(f"logic {number}: {len(data)} bytes, of which {size} code, and {count} messages")
    print(f"logics: {sum(logics)} bytes in all")
    for name, found in (("variables", variables), ("flags", flags)):
        own = sorted(n for n in found if n >= 32)
        print(f"{name}: {len(own)} of 224, {own}")
    words = files["WORDS.TOK"]
    at, count, groups = 52, 0, set()
    while at + 1 < len(words):  # a shared prefix's length, letters, a group
        at += 1
        while not words[at] & 0x80:
            at += 1
        groups.add(int.from_bytes(words[at + 1:at + 3], "big"))
        at, count = at + 3, count + 1
    print(f"words: {count}, in {len(groups)} groups, of which one is ignored" if 0 in groups
          else f"words: {count}, in {len(groups)} groups")


if __name__ == "__main__":
    if len(sys.argv) != 2 or not os.path.isdir(sys.argv[1]):
        sys.exit(__doc__)
    main(sys.argv[1])
