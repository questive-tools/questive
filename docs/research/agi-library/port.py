#!/usr/bin/env python3
"""Moves tutorial chapter 11's game onto the prototype library in lib.

    python3 port.py                  # prints the sizes, before and after
    python3 port.py INTERPRETERDIR   # also plays it, off screen

Writes the changed copy to target/library-port/chapter and compiles it with
target/debug/qvc. The second form plays it on ScummVM and on a stock
interpreter, and writes sheets of screenshots to target/library-port.
INTERPRETERDIR and the programs needed are as for
../agi-scripted-motion/run.py.
"""
import os
import shutil
import subprocess
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(HERE + "/../../..")
A = ROOT + "/docs/tutorial/11-under-lock-and-key"
OUT = ROOT + "/target/library-port"
B = OUT + "/chapter"


def edit(f, *pairs):
    s = open(B + "/" + f).read()
    for a, b in pairs:
        assert s.count(a) == 1, (f, a)
        s = s.replace(a, b)
    open(B + "/" + f, "w").write(s)


def port():
    """Copies the chapter, and gives the copy the library's verbs and traits."""
    shutil.rmtree(B, ignore_errors=True)
    shutil.copytree(A, B)
    shutil.copytree(HERE + "/lib", B + "/lib")
    edit('island.qv',('use world::verbs;\nuse world::locks;\n','use lib::verbs::look;\nuse lib::traits::lockable;\nuse lib::traits::locked_door;\nuse world::verbs;\n'))
    os.remove(B+'/world/locks.qv')
    s = open(B+'/world/verbs.qv').read()
    read = s[s.index('// <held> is'):s.index('// Two objects')]
    more = s[s.index('// More ways'):]
    open(B+'/world/verbs.qv','w').write(read + """// More ways to say traverse, whose own are in the library.
verb traverse {
    grammar = "climb <object>", "go up <object>", "go down <object>";
}

""" + more)
    s = open(B+'/world/chest.qv').read()
    i = s.index('// The chest you can name.')
    j = s.index('// The chest as it is drawn')
    s = s[:i] + '''object chest : Lockable {
    words = "chest", "box";
    location = cave_mouth;
    key = key;
    description = "It is an old sea chest, bound with iron.";
    opens_text = "The lid creaks open.";

    method opened() {
        shut_chest.remove();
        open_chest.move_to(cave_mouth);

        if logbook.is_nowhere() {
            logbook.move_to(cave_mouth);
            latchkey.move_to(cave_mouth);
            print("A book slides out onto the floor of the cave, and a brass latchkey after it.");
        }
    }

    method closed() {
        open_chest.remove();
        shut_chest.move_to(cave_mouth);
    }
}

''' + s[j:]
    open(B+'/world/chest.qv','w').write(s)
    s = open(B+'/world/lighthouse.qv').read()
    i = s.index("// The beach's picture")
    j = s.index('// It is in the chest')
    s = s[:i] + '''object door : LockedDoor {
    words = "door";
    location = beach;
    key = latchkey;
    description = "It is a stout oak door, at the top of the path.";
    leads_to = lamp_room;
    arrive_x = 46;
    arrive_y = 146;
}

object lighthouse {
    on traverse {
        door.try_traverse();
    }
}

''' + s[j:]
    i = s.index('object stairs {')
    j = s.index('// The lamp room is on')
    s = s[:i] + '''object stairs : Described {
    words = "stairs", "steps";
    location = lamp_room;
    description = "They wind down inside the wall, all the way to the door.";

    on traverse {
        ego.move_to(beach, 138, 126);
    }
}

''' + s[j:]
    open(B+'/world/lighthouse.qv','w').write(s)


def size(folder, files):
    game = f"{OUT}/{os.path.basename(folder)}-game"
    subprocess.run([ROOT + "/target/debug/qvc", "--force", "island.qv", "-o", game],
                   cwd = folder, check=True)
    lines = sum(len(open(f"{folder}/world/{f}.qv").readlines()) for f in files)
    sizes = [os.path.getsize(f"{game}/{f}") for f in ("VOL.0", "WORDS.TOK")]
    print(f"{lines} lines in {', '.join(files)}; VOL.0 {sizes[0]}, WORDS.TOK {sizes[1]}")


def k(l): return " ".join("space" if c==" " else c for c in l)


def t(l,n=1): return " "+k(l)+" Return .6 shot "+"Return .4 shot "*(n-1)+"Return .4 "


def q(l): return " "+k(l)+" Return .6 Return .4 "
R4 = ".5 Return "*6


def go(key,wait): return f" {key} {wait} "+R4+".3 "
TO = " Return .3 Down 1.6 Down .3 "+go("Right",9)+go("",13)+"Right .3 "
BACK = go("Left",4)+go("",13)+"Left .3 "
GET = q("examine boat") + q("take key")
OPEN = q("unlock chest with key") + q("open chest") + "Return .4 "
S = {
    "chest": R4 + GET + TO + t("examine chest", 2) + t("open chest") + t("unlock chest with key")
    + t("open chest", 2) + q("take book") + t("lock chest with key") + t("close chest")
    + t("lock chest with key") + t("open chest") + q("unlock chest with key") + t("open chest")
    + " shot",
    "door": R4 + GET + TO + OPEN + q("take latchkey") + BACK + t("climb lighthouse")
    + t("unlock door with key") + t("unlock door with latchkey") + " SAVE .5 " + t("open door")
    + t("examine door", 2) + k("enter door") + " Return 2 shot Return .5 " + k("go down stairs")
    + " Return 2 shot " + R4 + " RESTORE 1.5 " + t("enter door") + t("open door"),
}


if __name__ == "__main__":
    if sys.argv[1:2] != ["--play"]:
        port()
        size(A, ["verbs", "locks", "chest", "lighthouse"])
        size(B, ["verbs", "chest", "lighthouse"])
    if len(sys.argv) > 1:
        sys.path.insert(0, HERE + "/../agi-scripted-motion")
        from emulators import main
        main("library-port", S, source=B + "/island.qv")
