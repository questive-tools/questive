#!/usr/bin/env python3
"""Writes the hand-assembled AGI 2 probe game of agi-inventory-input.md.

    python3 probe.py OUTDIR [accept] [tab] [newroom]

OUTDIR receives the game data only: LOGDIR, PICDIR, VIEWDIR, SNDDIR,
VOL.0, WORDS.TOK and OBJECT. Add an AGI 2 interpreter's files to play it.

    accept   turn input on with accept.input
    tab      map Tab to the inventory screen, status()
    newroom  `look` changes rooms (new.room) before commands are matched,
             and the room's entry reports whether the input flag is set
    restart  map F5, F7 and F9 to saving, restoring and restarting
    once     map the keys only when the restart flag (f6) is clear
    items256 a full OBJECT table of 256 items, with commands for item 255:
             `take last`, `drop last`, `put last` (into the current room)
             and `where`, which reports its room
"""
import os, sys

out = sys.argv[1]
opts = set(sys.argv[2:])
os.makedirs(out, exist_ok=True)
KEY = b"Avis Durgan"

def xor(b):
    return bytes(c ^ KEY[i % len(KEY)] for i, c in enumerate(b))

msgs = []
def m(text):
    msgs.append(text.encode())
    return len(msgs)

# --- assembler -------------------------------------------------------------
def IF(conds, body, els=None):
    c = b"\xff" + b"".join(conds) + b"\xff"
    if els is None:
        return c + len(body).to_bytes(2, "little") + body
    body2 = body + b"\xfe" + len(els).to_bytes(2, "little")
    return c + len(body2).to_bytes(2, "little") + body2 + els

NOT = lambda c: b"\xfd" + c
isset = lambda f: bytes([0x07, f])
has = lambda i: bytes([0x09, i])
controller = lambda c: bytes([0x0C, c])
greatern = lambda v, n: bytes([0x05, v, n])
def said(*groups):
    return bytes([0x0E, len(groups)]) + b"".join(g.to_bytes(2, "little") for g in groups)

ret = b"\x00"
assignn = lambda v, n: bytes([0x03, v, n])
setf = lambda f: bytes([0x0C, f])
resetf = lambda f: bytes([0x0D, f])
new_room = lambda r: bytes([0x12, r])
load_pic = lambda v: bytes([0x18, v])
draw_pic = lambda v: bytes([0x19, v])
show_pic = b"\x1a"
get = lambda i: bytes([0x5C, i])
drop = lambda i: bytes([0x5E, i])
put = lambda i, v: bytes([0x5F, i, v])
get_room_v = lambda vi, vr: bytes([0x61, vi, vr])
obj_in_room = lambda i, v: bytes([0x0A, i, v])
prt = lambda s: bytes([0x65, m(s)])
accept_input = b"\x78"
set_key = lambda a, s, c: bytes([0x79, a, s, c])
status = b"\x7c"
quit_ = lambda n: bytes([0x86, n])

# Word groups.
G_TAKE, G_DROP, G_INV, G_LOOK, G_SHELL, G_CANDLE = 10, 11, 12, 13, 20, 21
G_PUT, G_WHERE, G_LAST = 14, 15, 22
words = {
    "the": 0, "an": 0, "anyword": 1,
    "take": G_TAKE, "get": G_TAKE, "drop": G_DROP,
    "inventory": G_INV, "i": G_INV, "look": G_LOOK,
    "shell": G_SHELL, "seashell": G_SHELL, "candle": G_CANDLE,
}
if "items256" in opts:
    words.update({"put": G_PUT, "where": G_WHERE, "last": G_LAST})

keys = set_key(0, 44, 1)
if "tab" in opts:
    keys += set_key(9, 0, 5)
if "restart" in opts:
    keys += set_key(0, 63, 2) + set_key(0, 65, 3) + set_key(0, 67, 4)
init = setf(200) + assignn(10, 2)
if "once" in opts:
    # Map the keys only when the game is not restarting.
    init += IF([NOT(isset(6))], keys, prt("Restarted: keys not mapped again."))
else:
    init += keys
if "accept" in opts:
    init += accept_input
init += new_room(1)

code = IF([NOT(isset(200))], init)
code += IF([controller(1)], quit_(0))
code += IF([controller(5)], status)
if "restart" in opts:
    code += IF([controller(2)], b"\x7d")  # save.game
    code += IF([controller(3)], b"\x7e")  # restore.game
    code += IF([controller(4)], b"\x80")  # restart.game
entry = assignn(200, 0) + load_pic(200) + draw_pic(200) + show_pic
if "newroom" in opts:
    # Room entry after `look` changed rooms in the same cycle: is the typed
    # command still pending?
    entry += IF([isset(2)], prt("Entered: input flag still set, v9=%v9."),
                prt("Entered: input flag clear."))
else:
    entry += prt("Probe. Words: take/get, drop, inventory/i, look, shell/seashell, candle, the.")
code += IF([isset(5)], entry)
if "newroom" in opts:
    # `look` changes rooms (to the same room) before commands are dispatched.
    code += IF([isset(2), said(G_LOOK)], new_room(1))
cmds = b""
cmds += IF([said(G_TAKE, G_SHELL)], IF([has(1)], prt("You already have that."), get(1) + prt("Taken.")))
cmds += IF([said(G_TAKE, G_CANDLE)], IF([has(2)], prt("You already have that."), get(2) + prt("Taken.")))
cmds += IF([said(G_DROP, G_SHELL)], IF([has(1)], drop(1) + prt("Dropped."), prt("You aren't carrying that.")))
cmds += IF([said(G_DROP, G_CANDLE)], IF([has(2)], drop(2) + prt("Dropped."), prt("You aren't carrying that.")))
if "items256" in opts:
    # Item 255, the last of 256. v30 holds 255, and v31 its room.
    cmds += IF([said(G_TAKE, G_LAST)], get(255) + prt("Took item 255."))
    cmds += IF([said(G_DROP, G_LAST)], drop(255) + prt("Dropped item 255."))
    cmds += IF([said(G_PUT, G_LAST)], put(255, 0) + prt("Put item 255 in room %v0."))
    cmds += IF([said(G_WHERE)],
               assignn(30, 255) + get_room_v(30, 31)
               + IF([has(255)], prt("has(255) is true."), prt("has(255) is false."))
               + IF([obj_in_room(255, 0)], prt("obj.in.room(255, v0) is true."),
                    prt("obj.in.room(255, v0) is false."))
               + prt("Item 255 is in room %v31."))
cmds += IF([said(G_INV)], status)
cmds += IF([said(G_LOOK)], prt("You look. (said look matched)"))
cmds += IF([NOT(isset(4))], IF([greatern(9, 0)],
                                prt("I don't understand that word. (v9=%v9)"),
                                prt("I don't understand. (v9=%v9)")))
code += IF([isset(2)], cmds)
code += ret

def logic(code, messages):
    table_len = 2 + 2 * len(messages)
    text, offs = b"", []
    for s in messages:
        offs.append(table_len + len(text))
        text += s + b"\0"
    end = table_len + len(text)
    return (len(code).to_bytes(2, "little") + code + bytes([len(messages)])
            + end.to_bytes(2, "little") + b"".join(o.to_bytes(2, "little") for o in offs) + xor(text))

logic0 = logic(code, msgs)
logic1 = logic(ret, [])
pic0 = bytes([0xF0, 0x00, 0xF8, 0, 0, 0xFF])

vol, dirs = b"", {}
def store(kind, res):
    global vol
    d = b""
    for r in res:
        off = len(vol)
        vol += b"\x12\x34\x00" + len(r).to_bytes(2, "little") + r
        d += bytes([off >> 16, (off >> 8) & 255, off & 255])
    dirs[kind] = d
store("LOGDIR", [logic0, logic1])
store("PICDIR", [pic0])
store("VIEWDIR", [])

# WORDS.TOK: sorted, prefix-compressed, chars ^ 0x7F, last | 0x80, group BE.
ws = sorted(words)
body, index, prev = b"", [0] * 26, ""
for w in ws:
    l = ord(w[0]) - 97
    pos = 52 + len(body)
    if index[l] == 0:
        index[l] = pos
        prev = ""
    p = 0
    while p < len(prev) and p < len(w) and prev[p] == w[p]:
        p += 1
    rest = w[p:]
    enc = bytes(ord(c) ^ 0x7F for c in rest[:-1]) + bytes([(ord(rest[-1]) ^ 0x7F) | 0x80])
    body += bytes([p]) + enc + words[w].to_bytes(2, "big")
    prev = w
words_tok = b"".join(i.to_bytes(2, "big") for i in index) + body + b"\0"

# OBJECT: item 0 "?" in room 0, shell in room 1, candle carried.
items = [("?", 0), ("a seashell", 1), ("a stub of candle", 255)]
if "items256" in opts:
    # Items 3 to 254 have empty names and are nowhere; item 255 is in room 1.
    items += [("", 0)] * 252 + [("the last item", 1)]
tbl_len = 3 * len(items)
names, entries = b"", b""
for name, room in items:
    entries += (tbl_len + len(names)).to_bytes(2, "little") + bytes([room])
    names += name.encode() + b"\0"
obj = xor(tbl_len.to_bytes(2, "little") + bytes([16]) + entries + names)

files = {"LOGDIR": dirs["LOGDIR"], "PICDIR": dirs["PICDIR"], "VIEWDIR": dirs["VIEWDIR"],
         "SNDDIR": b"", "VOL.0": vol, "WORDS.TOK": words_tok, "OBJECT": obj}
for n, d in files.items():
    open(os.path.join(out, n), "wb").write(d)
print("ok", sorted(opts))
