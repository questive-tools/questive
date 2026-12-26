#!/usr/bin/env python3
"""Plays what the prototype library's methods do when a game calls them, and
which hooks they run.

    python3 hooks.py INTERPRETERDIR

Compiles a game with target/debug/qvc in target/library-hooks, plays it off
screen on ScummVM and on a stock interpreter, and writes sheets of screenshots
there. INTERPRETERDIR and the programs needed are as for
../agi-scripted-motion/run.py.
"""
import os
import shutil
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(HERE + "/../../..")
OUT = ROOT + "/target/library-hooks"
sys.path.insert(0, HERE + "/../agi-scripted-motion")
from emulators import main  # noqa: E402

# Each hook adds a digit, so the number says which ran, and in what order. The
# game's own commands call the methods: force opens the chest, shut closes it,
# bolt locks it and free unlocks it. The jar locks itself again. Unlocking the
# case with its key opens it too.
GAME = """use lib::traits::lockable;
var $ran = 0;
object ego { location = shore; }
object brass { name = "a brass key"; words = "brass"; location = ego; }
object chest : Lockable {
    words = "chest"; location = shore; description = "It is a chest."; key = brass;
    method unlocked() { $ran = $ran * 5 + 1; }
    method opened() { $ran = $ran * 5 + 2; }
    method closed() { $ran = $ran * 5 + 3; }
    method locked() { $ran = $ran * 5 + 4; }
}
object jar : Lockable {
    words = "jar"; location = shore; description = "It is a jar."; key = brass;
    method unlocked() { self.lock(); }
}
object case : Lockable {
    words = "case"; location = shore; description = "It is a case."; key = brass;
    method try_unlock() {
        Lockable::try_unlock();
        if !$open { self.try_open(); }
    }
}
verb force { grammar = "force"; default { chest.open(); print("$ran"); $ran = 0; } }
verb shut { grammar = "shut"; default { chest.close(); print("$ran"); $ran = 0; } }
verb bolt { grammar = "bolt"; default { chest.lock(); print("$ran"); $ran = 0; } }
verb free { grammar = "free"; default { chest.unlock(); print("$ran"); $ran = 0; } }
verb smash { grammar = "smash"; default { jar.open(); print("Smash."); } }
room shore {}
"""


def typed(line, shots=1):
    keys = " ".join("space" if c == " " else c for c in line)
    return f" {keys} Return .6 shot" + " Return .4 shot" * (shots - 1) + " Return .4"


SCRIPTS = {
    # 1 then 2 is 7: unlocked, then opened. Again: 0. Bolt does nothing while
    # it is open: 0. Shut: 3. Force, when it is not locked: 2. Shut, bolt: 3,
    # 4. Free, twice: 1, 0. Force: 2.
    "methods": "".join(typed(line) for line in (
        "force", "force", "bolt", "shut", "force", "shut", "bolt", "free", "free", "force",
        "examine chest")) + " shot",
    "others": typed("smash") + typed("examine jar", 2) + typed("open jar")
    + typed("unlock case with brass", 2) + typed("examine case", 2),
}

if __name__ == "__main__":
    if sys.argv[1:2] != ["--play"]:
        shutil.rmtree(OUT, ignore_errors=True)
        shutil.copytree(HERE + "/lib", OUT + "/lib")
        with open(OUT + "/hooks.qv", "w") as file:
            file.write(GAME)
    main("library-hooks", SCRIPTS, source=OUT + "/hooks.qv")
