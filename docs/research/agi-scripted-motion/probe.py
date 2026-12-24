#!/usr/bin/env python3
"""Writes the hand-assembled AGI 2 probe games of agi-scripted-motion.md.

    python3 probe.py OUTDIR motion [A-B [slow]]  # motion scenarios, or A to B
    python3 probe.py OUTDIR objects [A-B]    # walks of another object
    python3 probe.py OUTDIR restore CASE     # CASE: program, player, fixed
                                             # or object
    python3 probe.py OUTDIR speed VARIANT    # VARIANT: native4, none6,
                                             # select6, check6, steer6
                                             # or patrol4

OUTDIR receives game data only. Add an AGI 2 interpreter's files to play it,
or open it in ScummVM. See README.md.
"""
import os
import sys

out, mode = sys.argv[1], sys.argv[2]
arg = sys.argv[3] if len(sys.argv) > 3 else ""
os.makedirs(out, exist_ok=True)
KEY = b"Avis Durgan"


def xor(data):
    return bytes(c ^ KEY[i % len(KEY)] for i, c in enumerate(data))


# --- assembler --------------------------------------------------------------

OPS = {
    "ret": 0x00, "assignn": 0x03, "assignv": 0x04, "addn": 0x05, "addv": 0x06,
    "subn": 0x07, "subv": 0x08, "lindirectv": 0x09, "set": 0x0C, "reset": 0x0D,
    "new_room": 0x12, "call_v": 0x17, "load_pic": 0x18, "draw_pic": 0x19,
    "show_pic": 0x1A, "load_view": 0x1E, "animate_obj": 0x21, "draw": 0x23,
    "erase": 0x24,
    "position": 0x25, "get_posn": 0x27, "set_view": 0x29, "set_loop": 0x2B,
    "fix_loop": 0x2D, "release_loop": 0x2E, "set_cel": 0x2F,
    "current_cel": 0x32, "current_loop": 0x33, "ignore_horizon": 0x3D,
    "ignore_objs": 0x43,
    "stop_cycling": 0x46, "start_cycling": 0x47, "end_of_loop": 0x49,
    "cycle_time": 0x4C, "stop_motion": 0x4D, "step_size": 0x4F,
    "move_obj": 0x51, "get_dir": 0x57,
    "text_screen": 0x6A, "graphics": 0x6B,
    "set_string": 0x72, "set_key": 0x79, "save_game": 0x7D,
    "restore_game": 0x7E, "program_control": 0x83, "player_control": 0x84,
    "quit": 0x86, "set_simple": 0xAA,
}


class Op:
    def __getattr__(self, name):
        return lambda *args: bytes([OPS[name], *args])


o = Op()
equaln = lambda v, n: bytes([0x01, v, n])
equalv = lambda v, w: bytes([0x02, v, w])
lessn = lambda v, n: bytes([0x03, v, n])
lessv = lambda v, w: bytes([0x04, v, w])
greaterv = lambda v, w: bytes([0x06, v, w])
isset = lambda f: bytes([0x07, f])
controller = lambda c: bytes([0x0C, c])
NOT = lambda c: b"\xfd" + c


def IF(conds, body, els=None):
    head = b"\xff" + b"".join(conds) + b"\xff"
    if els is None:
        return head + len(body).to_bytes(2, "little") + body
    body += b"\xfe" + len(els).to_bytes(2, "little")
    return head + len(body).to_bytes(2, "little") + body + els


class Logic:
    def __init__(self):
        self.messages = []

    def message(self, text):
        self.messages.append(text.encode())
        return len(self.messages)

    def display(self, row, col, text):
        return bytes([0x67, row, col, self.message(text)])

    def resource(self, code):
        offset = 2 + 2 * len(self.messages)
        text, offsets = b"", []
        for message in self.messages:
            offsets.append(offset + len(text))
            text += message + b"\0"
        return (len(code).to_bytes(2, "little") + code
                + bytes([len(self.messages)])
                + (offset + len(text)).to_bytes(2, "little")
                + b"".join(n.to_bytes(2, "little") for n in offsets)
                + xor(text))


# --- resources --------------------------------------------------------------

def view(loops):
    """A view of `loops`, each a list of (width, height, colour) cels."""
    body, offsets = b"", []
    for cels in loops:
        offsets.append(5 + 2 * len(loops) + len(body))
        data, cel_offsets = b"", []
        for width, height, colour in cels:
            cel_offsets.append(1 + 2 * len(cels) + len(data))
            row = bytes([colour << 4 | width]) + b"\0"
            data += bytes([width, height, 15]) + row * height
        body += (bytes([len(cels)])
                 + b"".join(n.to_bytes(2, "little") for n in cel_offsets) + data)
    return (bytes([1, 1, len(loops), 0, 0])
            + b"".join(n.to_bytes(2, "little") for n in offsets) + body)


def loop(colour, widths=(8, 8, 8, 8)):
    return [(width, 12, colour) for width in widths]


WALKS = [loop(1), loop(2), loop(3), loop(4)]
VIEWS = [
    view(WALKS + [loop(5), loop(6, (8, 10, 12, 14))]),  # 0: six loops
    view(WALKS),                                        # 1: four loops
    view([loop(9), loop(10)]),                          # 2: background
    view([loop(1, (5, 12, 8))]),                        # 3: uneven cels
    view(WALKS + [loop(5)]),                            # 4: five loops
]
PICTURES = [
    bytes([0xFF]),
    # A control line ego may not cross, from (100, 40) to (100, 167).
    bytes([0xF0, 0, 0xF2, 0, 0xF6, 100, 40, 100, 167, 0xFF]),
]


def write(logics):
    volume, files = b"", {}

    def store(name, resources):
        nonlocal volume
        directory = b""
        for data in resources:
            directory += len(volume).to_bytes(3, "big")
            volume += b"\x12\x34\x00" + len(data).to_bytes(2, "little") + data
        files[name] = directory

    store("LOGDIR", logics)
    store("PICDIR", PICTURES)
    store("VIEWDIR", VIEWS)
    files["SNDDIR"] = b""
    files["VOL.0"] = volume
    # One word, `anyword`, in group 1.
    word = bytes(ord(c) ^ 0x7F for c in "anywor") + bytes([(ord("d") ^ 0x7F) | 0x80])
    files["WORDS.TOK"] = (52).to_bytes(2, "big") + bytes(50) + b"\0" + word + b"\0\1\0"
    files["OBJECT"] = xor((3).to_bytes(2, "little") + bytes([16])
                          + (3).to_bytes(2, "little") + b"\0" + b"?\0")
    for name, data in files.items():
        with open(os.path.join(out, name), "wb") as file:
            file.write(data)


# --- the log ----------------------------------------------------------------

EDGE, DIR = 2, 6                # v2, the edge ego touched; v6, ego's direction
ROWS, COLUMNS, LOG = 22, 8, 40  # v40 to v215
CYCLE, PTR, A, B, C = 27, 28, 29, 30, 31
WAIT, LEFT, LAST, STUCK, RESULT, BEST = 32, 33, 34, 35, 36, 37
COUNT, FLAG = 38, 39
PATIENCE = 8
STARTED, WALKING, DONE, RESTORED = 250, 251, 252, 253
END_FLAG, MOVE_FLAG = 100, 101
NEXT, QUIT = 1, 2               # controllers


def log():
    """Logs one row: x, y, loop, cel, v6, v2 and the state, as logic 0 finds
    them at the start of a cycle. State: the walk's result (1 reached,
    2 blocked), plus 10 while a walk is under way, 20 once a saved game has
    been restored, and 100 once END_FLAG is set."""
    code = o.get_posn(0, A, B)
    for source in (A, B):
        code += o.lindirectv(PTR, source) + o.addn(PTR, 1)
    code += o.current_loop(0, C) + o.lindirectv(PTR, C) + o.addn(PTR, 1)
    code += o.current_cel(0, C) + o.lindirectv(PTR, C) + o.addn(PTR, 1)
    for source in (DIR, EDGE):
        code += o.lindirectv(PTR, source) + o.addn(PTR, 1)
    code += o.assignv(C, RESULT)
    code += IF([isset(WALKING)], o.addn(C, 10))
    code += IF([isset(RESTORED)], o.addn(C, 20))
    code += IF([isset(END_FLAG)], o.addn(C, 100))
    code += o.lindirectv(PTR, C) + o.addn(PTR, 1)
    return code + o.lindirectv(PTR, CYCLE) + o.addn(PTR, 1)


def report(logic, number, title):
    """Shows the log as text, and every flag from 50 to 249 that is set."""
    code = o.assignn(COUNT, 0) + o.assignn(FLAG, 0)
    for flag in range(50, 250):
        code += IF([isset(flag)], o.addn(COUNT, 1) + o.assignn(FLAG, flag))
    code += o.text_screen()
    code += logic.display(0, 0, f"{number:03} {title}")
    for row in range(ROWS):
        first = LOG + row * COLUMNS
        text = " ".join(f"%v{first + i}|3" for i in range(COLUMNS))
        code += logic.display(1 + row, 0, text)
    code += logic.display(23, 0, f"%v{COUNT}|3 %v{FLAG}|3")
    # The digits, for run.py to learn the font from.
    return code + logic.display(24, 0, "0123456789") + o.set(DONE)


# --- the lowering under test ------------------------------------------------

def play(loop_number, time=1):
    return (o.fix_loop(0) + o.set_loop(0, loop_number) + o.set_cel(0, 0)
            + o.assignn(C, time) + o.cycle_time(0, C)
            + o.end_of_loop(0, END_FLAG))


class Walk:
    """A scripted walk steered by logic 0 through v6, without move.obj."""

    def __init__(self, direction, distance, step):
        self.direction, self.distance, self.step = direction, distance, step

    def position(self, to):
        if self.direction in (3, 7):
            return o.get_posn(0, to, B)
        return o.get_posn(0, B, to)

    def start(self):
        steering = self.direction if self.distance >= self.step else 0
        return (self.position(LAST) + o.assignn(LEFT, self.distance)
                + o.assignn(BEST, self.distance) + o.assignn(STUCK, 0)
                + o.assignn(WAIT, 0) + o.assignn(RESULT, 0)
                + o.assignn(C, self.step) + o.step_size(0, C)
                + o.program_control() + o.fix_loop(0)
                + o.assignn(DIR, steering) + o.set(WALKING))

    def measure(self):
        """Takes what ego has moved since the last cycle from LEFT, or adds
        it if ego was moved back, staying within 0 and 255. No journey on
        the screen is as long as 255, so nothing is lost there."""
        ahead, behind = (A, LAST) if self.direction in (3, 5) else (LAST, A)
        return (self.position(A)
                + o.assignv(C, ahead) + o.subv(C, behind)
                + IF([greaterv(ahead, behind)],
                     IF([lessv(LEFT, C)], o.assignn(LEFT, 0), o.subv(LEFT, C))
                     + o.assignn(STUCK, 0),
                     o.addn(STUCK, 1)
                     + IF([NOT(equalv(ahead, behind))],
                          o.assignv(C, behind) + o.subv(C, ahead)
                          + o.addv(LEFT, C)
                          + IF([lessv(LEFT, C)], o.assignn(LEFT, 255))))
                + o.assignv(LAST, A))

    def check(self):
        end = (o.reset(WALKING) + o.assignn(DIR, 0) + o.assignn(C, 1)
               + o.step_size(0, C) + o.player_control())
        blocked = o.assignn(RESULT, 2) + end
        # Blocked after two cycles without a step forward, or PATIENCE cycles
        # without getting nearer than ever before.
        code = self.measure() + IF(
            [NOT(equaln(EDGE, 0))],
            o.assignn(EDGE, 0) + blocked,
            IF([lessn(LEFT, self.step)], o.assignn(RESULT, 1) + end,
               IF([lessv(LEFT, BEST)],
                  o.assignv(BEST, LEFT) + o.assignn(WAIT, 0), o.addn(WAIT, 1))
               + IF([equaln(STUCK, 2)], blocked,
                    IF([equaln(WAIT, PATIENCE)], blocked))))
        code += IF([isset(WALKING)],
                   o.program_control() + o.assignn(DIR, self.direction))
        return IF([isset(WALKING)], code)


def select(var):
    """Shows the walking loop for the direction in `var`, as fourLoop does."""
    return IF([NOT(equaln(var, 0))],
              IF([equaln(var, 1)], o.assignn(C, 3),
                 IF([equaln(var, 5)], o.assignn(C, 2),
                    IF([lessn(var, 5)], o.assignn(C, 0), o.assignn(C, 1))))
              + o.current_loop(0, B)
              + IF([NOT(equalv(B, C))], bytes([0x2C, 0, C])))


def at(cycle, code):
    return IF([equaln(CYCLE, cycle)], code)


# --- motion scenarios -------------------------------------------------------

def walk_and_play(x, y, direction, distance, step, loop_number=None, time=1,
                  play_first=False, play_at=2, walk_at=2, **entry):
    walk = Walk(direction, distance, step)
    parts = [at(walk_at, walk.start())]
    if loop_number is not None:
        parts.insert(0 if play_first else 1, at(play_at, play(loop_number, time)))
    # Keep the arrow keys out until the walk starts, for run.py --arrows.
    return dict(x=x, y=y, code=walk.check() + b"".join(parts),
                entry=o.program_control() + o.assignn(DIR, 0), **entry)


DIRECTIONS = [3, 3, 2, 1, 1, 8, 7, 7, 6, 5, 5, 4, 3, 0, 0, 1, 0, 7, 0, 5]


def turning(which, selected=False):
    code = o.program_control() + o.assignn(DIR, 0)
    for i, direction in enumerate(DIRECTIONS):
        code += at(i + 1, o.assignn(DIR, direction))
    if selected:
        code += select(DIR)
    return dict(x=60, y=100, code=code, view=which, entry=o.assignn(DIR, 0))



def regaining(which, cached=False):
    """Walks west in a view of one loop, and changes to view `which` without
    turning, stops, and walks on. `cached` selects a loop only when the
    direction changes, which leaves loop 0 showing on ScummVM."""
    code = o.program_control() + at(1, o.assignn(DIR, 7))
    code += at(6, o.load_view(which) + o.set_view(0, which))
    code += at(12, o.assignn(DIR, 0)) + at(15, o.assignn(DIR, 7))
    if which == 0:
        # Only once the view has the loops. The cached direction is older.
        turned = [NOT(equalv(DIR, BEST))] if cached else []
        code += IF([NOT(lessn(CYCLE, 6)), *turned], select(DIR))
        code += o.assignv(BEST, DIR)
    return dict(x=100, y=100, code=code, view=3,
                entry=o.assignn(DIR, 0) + o.assignn(BEST, 0))


SCENARIOS = [
    ("move.obj to 120, then end.of.loop",
     dict(x=40, y=100, code=at(2, o.move_obj(0, 120, 100, 4, MOVE_FLAG) + play(4)))),
    ("end.of.loop, then move.obj to 77",
     dict(x=40, y=100, code=at(2, play(4) + o.move_obj(0, 77, 100, 4, MOVE_FLAG)))),
    ("stop.motion keeps step 4",
     dict(x=20, y=100, code=at(2, o.move_obj(0, 120, 100, 4, MOVE_FLAG))
          + at(6, o.stop_motion(0)) + at(9, o.assignn(DIR, 3)))),
    ("replaced move.obj loses the step",
     dict(x=20, y=100, code=at(2, o.move_obj(0, 120, 100, 4, MOVE_FLAG))
          + at(6, o.move_obj(0, 44, 100, 2, MOVE_FLAG))
          + at(13, o.program_control() + o.assignn(DIR, 3)))),
    ("walk 16 step 2, play 4", walk_and_play(40, 100, 3, 16, 2, 4)),
    ("play first, time 3", walk_and_play(40, 100, 7, 8, 2, 4, 3, play_first=True)),
    ("walk and play end together", walk_and_play(40, 100, 7, 6, 2, 4)),
    ("left edge from 5, 8 step 2", walk_and_play(5, 100, 7, 8, 2)),
    ("left edge exactly from 8", walk_and_play(8, 100, 7, 8, 2)),
    ("left edge from 3, 3 step 2", walk_and_play(3, 100, 7, 3, 2)),
    ("left edge from 4, 5 step 2", walk_and_play(4, 100, 7, 5, 2)),
    ("right edge from 147, 8 step 2", walk_and_play(147, 100, 3, 8, 2)),
    ("bottom edge from 164, 200", walk_and_play(40, 164, 5, 200, 1)),
    ("horizon from 41, 8 step 2", walk_and_play(40, 41, 1, 8, 2)),
    ("control line at 100", walk_and_play(82, 100, 3, 40, 2, picture=1)),
    ("control line and play", walk_and_play(82, 100, 3, 40, 2, 4, 2, picture=1)),
    ("against the line, 8", walk_and_play(92, 100, 3, 8, 2, picture=1)),
    ("distance 0 at the edge", walk_and_play(0, 100, 7, 0, 2)),
    ("against the left edge, 8", walk_and_play(0, 100, 7, 8, 2)),
    ("right edge, widening, west",
     walk_and_play(152, 100, 7, 12, 2, 5, play_first=True)),
    ("right edge, widening, north",
     walk_and_play(152, 100, 1, 12, 2, 5, play_first=True)),
    ("turning, four loops, native", turning(1)),
    ("turning, six loops, selected", turning(0, selected=True)),
    # Cels that push ego back from the right edge, over and over.
    ("uneven cels, right edge", walk_and_play(145, 100, 3, 30, 1, view=3)),
    # Cels that push ego past its target, 3 pixels away.
    ("pushed past the target",
     walk_and_play(152, 100, 7, 3, 1, 5, play_first=True, play_at=1)),
    # Cels that push ego away from a target 255 pixels away.
    ("pushed back, distance 255",
     walk_and_play(147, 100, 3, 255, 1, 5, play_first=True)),
    ("one loop to four, native", regaining(1)),
    ("one loop to six, loop checked", regaining(0)),
    ("one loop to six, loop cached", regaining(0, cached=True)),
    # 2.936 turns these by itself, and ScummVM does not.
    ("turning, five loops, native", turning(4)),
    ("turning, six loops, native", turning(0)),
]


# --- walks of another object ------------------------------------------------

# The target, the distance when last seen, the least so far, the setbacks since
# then, and the way object 1 faces. LEFT and the others are ego's otherwise.
TARGET_X, TARGET_Y, SEEN, NEAREST, SETBACKS, FACING = LEFT, STUCK, LAST, BEST, WAIT, 26
STALLED, SHOWN = 254, 255


def object_log():
    """Logs one row for object 1: x, y, loop, cel, its direction, ego's x, the
    state as for ego, with 100 once move.obj has set its flag, and the cycle."""
    code = o.get_posn(1, A, B)
    for source in (A, B):
        code += o.lindirectv(PTR, source) + o.addn(PTR, 1)
    for query in (o.current_loop, o.current_cel, o.get_dir):
        code += query(1, C) + o.lindirectv(PTR, C) + o.addn(PTR, 1)
    code += o.get_posn(0, A, B) + o.lindirectv(PTR, A) + o.addn(PTR, 1)
    code += o.assignv(C, RESULT)
    code += IF([isset(WALKING)], o.addn(C, 10))
    code += IF([isset(RESTORED)], o.addn(C, 20))
    code += IF([isset(MOVE_FLAG)], o.addn(C, 100))
    code += o.lindirectv(PTR, C) + o.addn(PTR, 1)
    return code + o.lindirectv(PTR, CYCLE) + o.addn(PTR, 1)


def distance(to):
    """The greater of the distances to the target along x and along y, which
    each step of a walk that nothing stops makes smaller. Uses A and B."""
    code = o.get_posn(1, A, B)
    for at_, target in ((A, TARGET_X), (B, TARGET_Y)):
        code += IF([greaterv(at_, target)], o.subv(at_, target),
                   o.assignv(to, target) + o.subv(to, at_) + o.assignv(at_, to))
    return code + IF([greaterv(A, B)], o.assignv(to, A), o.assignv(to, B))


def walk_to(x, y, step=2, native=False):
    """Starts a walk of object 1 with move.obj. One that is not shown gets
    none, and is found blocked in the next cycle, unless `native`."""
    move = o.move_obj(1, x, y, step, MOVE_FLAG)
    # Its direction is set at once, and is 0 if it is there already.
    move += (o.get_dir(1, C) + IF([NOT(equaln(C, 0))],
             IF([equaln(C, 1)], o.assignn(FACING, 1),
                IF([equaln(C, 5)], o.assignn(FACING, 5),
                   IF([lessn(C, 5)], o.assignn(FACING, 3), o.assignn(FACING, 7))))))
    code = (o.assignn(TARGET_X, x) + o.assignn(TARGET_Y, y) + distance(SEEN)
            + o.assignv(NEAREST, SEEN) + o.assignn(SETBACKS, 0)
            + o.reset(STALLED) + o.assignn(RESULT, 0) + o.set(WALKING))
    if native:
        return code + move
    return code + IF([isset(SHOWN)], move,
                     o.reset(MOVE_FLAG) + o.assignn(SETBACKS, PATIENCE))


def object_check(ended=b""):
    """Ends a walk that has arrived, that has not got nearer for two cycles
    running, or that has been moved back PATIENCE times without getting nearer
    than ever before. `ended` is what on walk_end does."""
    end = o.reset(WALKING)
    return IF([isset(WALKING)],
              IF([isset(MOVE_FLAG)], o.assignn(RESULT, 1) + end + ended,
                 distance(C)
                 + IF([lessv(C, SEEN)],
                      o.reset(STALLED)
                      + IF([lessv(C, NEAREST)],
                           o.assignv(NEAREST, C) + o.assignn(SETBACKS, 0)),
                      IF([equalv(C, SEEN)],
                         IF([isset(STALLED)], o.assignn(SETBACKS, PATIENCE),
                            o.set(STALLED)),
                         o.reset(STALLED) + o.addn(SETBACKS, 1)))
                 + o.assignv(SEEN, C)
                 + IF([NOT(lessn(SETBACKS, PATIENCE))],
                      o.stop_motion(1) + o.assignn(RESULT, 2) + end + ended)))


def unmoved_check():
    """A simpler check, which only looks for two cycles without any movement."""
    end = o.reset(WALKING)
    return IF([isset(WALKING)],
              IF([isset(MOVE_FLAG)], o.assignn(RESULT, 1) + end,
                 o.get_posn(1, A, B)
                 + IF([equalv(A, TARGET_X), equalv(B, TARGET_Y)],
                      IF([isset(STALLED)],
                         o.stop_motion(1) + o.assignn(RESULT, 2) + end,
                         o.set(STALLED)),
                      o.reset(STALLED))
                 + o.assignv(TARGET_X, A) + o.assignv(TARGET_Y, B)))


def turn_back(left, right, y):
    """The design's example: walks the other way from the one it faces."""
    return IF([equaln(FACING, 3)], walk_to(left, y), walk_to(right, y))


def patrol(left, right, y, step=2):
    """Walks to the other end, by where object 1 is."""
    return (o.get_posn(1, A, B)
            + IF([lessn(A, (left + right) // 2)], walk_to(right, y, step),
                 walk_to(left, y, step)))


def other(x, y, start, ended=b"", extra=b"", view=2, shown=True, turn=False,
          ego_walks=False, ego=(20, 150), loop_reset=True, at_entry=b"",
          check=None, placed=True, **rest):
    code = (object_check(ended) if check is None else check) + at(2, start) + extra
    if turn:  # chooses the loop in logic 0, as for ego
        code += o.get_dir(1, FLAG) + select(FLAG).replace(
            o.current_loop(0, B), o.current_loop(1, B)).replace(
            bytes([0x2C, 0, C]), bytes([0x2C, 1, C]))
    entry = (o.animate_obj(1) + o.load_view(view) + o.set_view(1, view)
             + (o.set_loop(1, 0) if loop_reset else b"") + o.set_cel(1, 0)
             + o.ignore_objs(1) + o.ignore_horizon(1)
             + (o.position(1, x, y) if placed else b"")
             + (o.draw(1) + o.set(SHOWN) if shown else o.reset(SHOWN))
             + o.assignn(FACING, 3)
             + o.assignn(DIR, 3 if ego_walks else 0) + o.reset(WALKING))
    return dict(x=ego[0], y=ego[1], code=code, entry=entry, late=at_entry,
                log=object_log, **rest)


def show(x, y):
    """Shows object 1, and starts measuring a walk under way afresh."""
    return (o.erase(1) + o.position(1, x, y) + o.draw(1) + o.set(SHOWN)
            + o.assignn(SEEN, 255) + o.assignn(NEAREST, 255)
            + o.assignn(SETBACKS, 0) + o.reset(STALLED))


OBJECTS = [
    ("patrol, ego walking", other(40, 100, walk_to(54, 100),
                                  patrol(40, 54, 100), ego_walks=True)),
    ("to the left", other(60, 100, walk_to(40, 100))),
    ("the next room keeps loop 1", other(40, 100, b"", loop_reset=False)),
    ("patrol, one loop", other(40, 100, walk_to(54, 100), patrol(40, 54, 100),
                               view=3)),
    ("patrol, four loops", other(40, 100, walk_to(54, 100),
                                 patrol(40, 54, 100), view=1)),
    ("patrol, six loops, native", other(40, 100, walk_to(54, 100),
                                        patrol(40, 54, 100), view=0)),
    ("patrol, six loops, selected", other(40, 100, walk_to(54, 100),
                                          patrol(40, 54, 100), view=0, turn=True)),
    ("to 50, step 3", other(40, 100, walk_to(50, 100, 3))),
    ("diagonal to 60, 108", other(40, 100, walk_to(60, 108))),
    ("up, two loops, facing left", other(60, 100, walk_to(54, 100),
                                         walk_to(54, 84))),
    ("up, four loops", other(60, 100, walk_to(54, 100), walk_to(54, 84), view=1)),
    ("control line, and back", other(82, 100, walk_to(120, 100),
                                     walk_to(82, 100), picture=1)),
    ("control line, not checked", other(
        82, 100, o.move_obj(1, 120, 100, 2, MOVE_FLAG), picture=1)),
    ("against the line", other(92, 100, walk_to(120, 100), picture=1)),
    ("to the right edge, 152", other(143, 100, walk_to(152, 100))),
    ("uneven cels, to 148", other(138, 100, walk_to(148, 100), view=3)),
    ("to where it stands", other(40, 100, walk_to(40, 100))),
    ("not shown", other(40, 100, walk_to(60, 100), shown=False)),
    ("shown elsewhere on the way", other(40, 100, walk_to(60, 100),
                                         extra=at(6, show(30, 60)))),
    ("started as the room is entered", other(40, 100, b"",
                                             at_entry=walk_to(60, 100))),
    ("stopped, then step 1", other(
        40, 100, walk_to(100, 100, 4),
        extra=at(6, o.stop_motion(1) + o.reset(WALKING))
        + at(9, walk_to(64, 100, 1)))),
    ("replaced on the way", other(40, 100, walk_to(100, 100, 4),
                                  extra=at(6, walk_to(46, 100, 2)))),
    ("above the horizon", other(40, 30, walk_to(60, 24))),
    ("through ego at 50", other(40, 100, walk_to(66, 100), ego=(50, 100))),
    ("into the next room", other(40, 100, walk_to(150, 100, 1))),
    ("after leaving on the way", other(40, 100, b"")),
    # A control line and cels of different widths, which move object 1.
    ("uneven cels, line, unmoved check", other(
        70, 100, walk_to(120, 100), check=unmoved_check(), view=3, picture=1)),
    ("the same, 200 cycles later", other(
        70, 100, walk_to(120, 100), check=unmoved_check(), view=3, picture=1,
        skipped=200)),
    ("uneven cels, line, and back", other(
        70, 100, walk_to(120, 100), walk_to(70, 100), view=3, picture=1,
        skipped=26)),
    ("the same, step 1", other(82, 100, walk_to(120, 100, 1), walk_to(70, 100),
                               view=3, picture=1, skipped=22)),
    ("not shown, there already, native", other(
        40, 100, walk_to(40, 100, native=True), shown=False)),
    ("not shown, there already", other(40, 100, walk_to(40, 100), shown=False)),
    ("not shown, 1 away, native", other(
        40, 100, walk_to(41, 100, native=True), shown=False)),
    ("not shown, 1 away", other(40, 100, walk_to(41, 100), shown=False)),
    ("not placed, after the last room", other(0, 0, b"", shown=False, placed=False)),
    ("placed at 0, 0, not shown", other(0, 0, b"", shown=False)),
    ("facing east, blocked going west", other(
        101, 100, walk_to(80, 100), turn_back(80, 115, 100), picture=1)),
    ("facing east, there already", other(60, 100, walk_to(60, 100),
                                         turn_back(50, 70, 100))),
]


def entry_code(scenario):
    which = scenario.get("view", 0)
    return (o.assignn(C, scenario.get("picture", 0)) + o.load_pic(C)
            + o.draw_pic(C) + o.show_pic() + o.animate_obj(0)
            + o.load_view(which) + o.set_view(0, which) + o.set_loop(0, 0)
            + o.set_cel(0, 0) + o.position(0, scenario["x"], scenario["y"])
            + o.draw(0) + o.assignn(CYCLE, 0) + o.assignn(PTR, LOG)
            + o.assignn(RESULT, 0) + o.reset(DONE) + scenario.get("entry", b"")
            + b"".join(o.reset(flag) for flag in range(50, 250))
            + scenario.get("late", b""))


def main_logic(speed, extra=b""):
    code = IF([NOT(isset(STARTED))],
              o.set(STARTED) + o.assignn(10, speed) + o.set_key(0, 59, NEXT)
              + o.set_key(0, 44, QUIT) + extra + o.new_room(1))
    return Logic().resource(code + IF([controller(QUIT)], o.quit(1))
                            + o.call_v(0) + o.ret())


def scenario_logic(number, title, scenario, next_room=1):
    logic = Logic()
    skipped = scenario.get("skipped", 0)  # cycles before the first logged
    row = scenario.get("log", log)()
    if skipped:
        row = IF([NOT(lessn(CYCLE, skipped + 1))], row)
    body = (o.addn(CYCLE, 1) + row + scenario["code"]
            + at(ROWS + skipped, report(logic, number, title)))
    advance = o.graphics() + o.new_room(next_room)
    return logic.resource(
        IF([isset(5)], entry_code(scenario),
           IF([isset(DONE)], IF([controller(NEXT)], advance), body))
        + o.ret())


# --- restoring --------------------------------------------------------------

def restoring(case):
    """Saves in cycle 3 under program control (`program` and `fixed`) or the
    player's (`player`), changes to the other, and restores in cycle 8."""
    saved, changed = o.program_control(), o.player_control()
    if case == "player":
        saved, changed = changed, saved
    code = IF([isset(12)], o.set(RESTORED))  # f12: a game was just restored
    if case == "fixed":
        code += IF([isset(RESTORED)], o.program_control() + o.assignn(DIR, 0))
    code += at(2, saved + o.assignn(DIR, 0))
    # 2.936 gives a session's first simple save an empty description, which
    # the restore would not find. The second save gives it the name.
    code += at(3, o.save_game() + o.save_game())
    code += IF([NOT(isset(RESTORED))],
               at(5, changed) + at(8, o.restore_game()))
    if case == "object":
        # Saved on the way to 60, and restored on the way back.
        code = (IF([isset(12)], o.set(RESTORED)) + at(4, o.save_game() + o.save_game())
                + IF([NOT(isset(RESTORED))],
                     at(6, walk_to(20, 100)) + at(9, o.restore_game())))
        return other(40, 100, walk_to(60, 100), extra=code)
    return dict(x=20, y=100, code=code)


# --- speed ------------------------------------------------------------------

SECONDS = 30


def standing():
    """What qvc generates to show ego standing still (docs/agi-backend.md)."""
    still = o.set(202)
    return (o.get_posn(0, 201, 202) + o.reset(202)
            + IF([equaln(DIR, 0)], still)
            + IF([equalv(201, 203), equalv(202, 204), equalv(DIR, 205)], still)
            + IF([isset(202)], o.stop_cycling(0) + o.set_cel(0, 0))
            + IF([NOT(isset(202))], o.start_cycling(0))
            + o.assignv(203, 201) + o.assignv(204, 202))


def pace():
    """The checks of object 1 as it walks to and fro (patrol4)."""
    return object_check(patrol(20, 60, 60))


def speed_logic(variant):
    """Counts the cycles in SECONDS seconds, as fast as they can go, while
    ego walks to and fro among three animated objects."""
    logic = Logic()
    second, seconds, low, high, turn = 220, 221, 222, 223, 224
    enter = entry_code(dict(x=40, y=100, view=1 if variant in ("native4", "patrol4") else 0))
    for number, x in ((1, 20), (2, 80), (3, 130)):
        enter += (o.animate_obj(number) + o.load_view(2) + o.set_view(number, 2)
                  + o.ignore_objs(number) + o.fix_loop(number)
                  + o.position(number, x, 60) + o.draw(number))
    enter += (o.program_control() + o.assignn(DIR, 3) + o.assignn(turn, 0)
              + o.assignv(second, 11) + o.assignn(seconds, 0)
              + o.assignn(low, 0) + o.assignn(high, 0) + o.assignn(205, 0))
    code = (o.addn(turn, 1) + IF([equaln(turn, 16)], o.assignn(DIR, 7))
            + IF([equaln(turn, 32)], o.assignn(DIR, 3) + o.assignn(turn, 0)))
    if variant == "patrol4":
        enter += o.release_loop(1) + o.set(SHOWN) + walk_to(60, 60)
        code += pace()
    if variant == "steer6":
        # A walk that never ends, so that its checks run in every cycle.
        walk = Walk(3, 200, 1)
        enter += o.assignn(LAST, 40) + o.assignn(LEFT, 200) + o.assignn(BEST, 0)
        code += o.set(WALKING) + o.assignn(EDGE, 0) + o.assignv(230, DIR)
        code += o.assignn(STUCK, 0) + o.assignn(WAIT, 0)
        code += walk.check() + o.assignv(DIR, 230)
    if variant == "check6":
        code += select(DIR)
    elif variant in ("select6", "steer6"):
        code += IF([NOT(equalv(DIR, 205))], select(DIR))
    code += standing() + o.assignv(205, DIR)
    code += IF([NOT(equalv(second, 11))],
               o.assignv(second, 11) + o.addn(seconds, 1)
               + IF([equaln(seconds, 1)], o.assignn(low, 0) + o.assignn(high, 0))
               + IF([equaln(seconds, SECONDS + 1)],
                    o.text_screen() + logic.display(0, 0, f"001 {variant}")
                    + logic.display(1, 0, f"%v{high}|3 %v{low}|3")
                    + logic.display(24, 0, "0123456789") + o.set(DONE)))
    code += o.addn(low, 1) + IF([equaln(low, 0)], o.addn(high, 1))
    return logic.resource(
        IF([isset(5)], enter, IF([NOT(isset(DONE))], code)) + o.ret())


if mode in ("motion", "objects"):
    if mode == "objects":
        SCENARIOS = OBJECTS
    # Slowly, a held key starts repeating before the walks are over.
    logics = [main_logic(6 if "slow" in sys.argv else 1)]
    first, last = map(int, (arg or f"1-{len(SCENARIOS)}").split("-"))
    for number in range(first, last + 1):
        next_room = 1 if number == last else number - first + 2
        logics.append(scenario_logic(number, *SCENARIOS[number - 1], next_room))
elif mode == "restore":
    main = Logic()
    name = main.message("PROBE")
    code = IF([NOT(isset(STARTED))],
              o.set(STARTED) + o.assignn(10, 4) + o.reset(RESTORED)
              + o.set_key(0, 59, NEXT)
              + o.set_string(1, name) + o.set_simple(1) + o.new_room(1))
    logics = [main.resource(code + o.call_v(0) + o.ret()),
              scenario_logic(1, f"restore, {arg}", restoring(arg))]
elif mode == "speed":
    logics = [main_logic(0), speed_logic(arg)]
else:
    sys.exit(__doc__)
write(logics)
