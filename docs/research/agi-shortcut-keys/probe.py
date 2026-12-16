#!/usr/bin/env python3
"""Writes a hand-assembled AGI 2 probe game for #122: which function keys
reach a game, and how often a held key is seen.

    probe.py OUTDIR [input] [slow]

Logic 0 maps F1 to F12 to controllers 11 to 22 with `set.key`, and counts,
in v40 to v51, the cycles in which each controller is set, shown on two
text rows with `display`. Entering the room prints a message, to test keys
pressed while it is up. `input` turns the input line on and shows the
counts at the top of the screen instead of the bottom, where the input line
is. `slow` runs at speed 6, a cycle every 0.3 seconds, instead of 2.
"""
import os, sys

out = sys.argv[1]
opts = set(sys.argv[2:])
os.makedirs(out, exist_ok=True)
KEY = b"Avis Durgan"
xor = lambda b: bytes(c ^ KEY[i % len(KEY)] for i, c in enumerate(b))
msgs = []
def m(text):
    msgs.append(text.encode()); return len(msgs)

def IF(conds, body):
    return b"\xff" + b"".join(conds) + b"\xff" + len(body).to_bytes(2, "little") + body
NOT = lambda c: b"\xfd" + c
isset = lambda f: bytes([0x07, f])
controller = lambda c: bytes([0x0C, c])
ret = b"\x00"
increment = lambda v: bytes([0x01, v])
assignn = lambda v, n: bytes([0x03, v, n])
setf = lambda f: bytes([0x0C, f])
resetf = lambda f: bytes([0x0D, f])
new_room = lambda r: bytes([0x12, r])
load_pic = lambda v: bytes([0x18, v])
draw_pic = lambda v: bytes([0x19, v])
discard_pic = lambda v: bytes([0x1B, v])
show_pic = b"\x1a"
prt = lambda s: bytes([0x65, m(s)])
display = lambda row, col, s: bytes([0x67, row, col, m(s)])
set_key = lambda a, s, c: bytes([0x79, a, s, c])
quit_ = lambda n: bytes([0x86, n])

ROW = 2 if "input" in opts else 22
SCANS = list(range(59, 69)) + [133, 134]  # F1-F10, F11, F12
init = setf(200) + assignn(10, 6 if "slow" in opts else 2) + set_key(0, 44, 1)
for i, scan in enumerate(SCANS):
    init += set_key(0, scan, 11 + i)
if "input" in opts:
    init += b"\x78"  # accept.input
init += new_room(1)

code = IF([NOT(isset(200))], init)
code += IF([controller(1)], quit_(0))
for i in range(12):
    code += IF([controller(11 + i)], increment(40 + i) + setf(50))
show = (display(ROW, 0, " F1 %v40  F2 %v41  F3 %v42  F4 %v43  F5 %v44  F6 %v45")
        + display(ROW + 1, 0, " F7 %v46  F8 %v47  F9 %v48 F10 %v49 F11 %v50 F12 %v51"))
entry = (assignn(200, 0) + load_pic(200) + draw_pic(200) + discard_pic(200) + show_pic
         + prt("Key probe. Press F1 to F12; the counts are below.") + show)
code += IF([isset(5)], entry)
code += IF([isset(50)], show + resetf(50))
code += ret

def logic(code, messages):
    table_len = 2 + 2 * len(messages)
    text, offs = b"", []
    for s in messages:
        offs.append(table_len + len(text)); text += s + b"\0"
    end = table_len + len(text)
    return (len(code).to_bytes(2, "little") + code + bytes([len(messages)])
            + end.to_bytes(2, "little") + b"".join(o.to_bytes(2, "little") for o in offs) + xor(text))

vol, dirs = b"", {}
def store(kind, res):
    global vol
    d = b""
    for r in res:
        off = len(vol)
        vol += b"\x12\x34\x00" + len(r).to_bytes(2, "little") + r
        d += bytes([off >> 16, (off >> 8) & 255, off & 255])
    dirs[kind] = d
# A sky-blue picture, so text rows stand out.
pic0 = bytes([0xF0, 0x03, 0xF8, 0, 0, 0xFF])
store("LOGDIR", [logic(code, msgs), logic(ret, [])])
store("PICDIR", [pic0])
store("VIEWDIR", [])
words_tok = bytes(52) + b"\0"
obj = xor((3).to_bytes(2, "little") + bytes([16]) + (3).to_bytes(2, "little") + bytes([0]) + b"?\0")
for n, d in {"LOGDIR": dirs["LOGDIR"], "PICDIR": dirs["PICDIR"], "VIEWDIR": dirs["VIEWDIR"],
             "SNDDIR": b"", "VOL.0": vol, "WORDS.TOK": words_tok, "OBJECT": obj}.items():
    open(os.path.join(out, n), "wb").write(d)
print("ok")
