#!/usr/bin/env python3
"""Plays walks.qv off screen on ScummVM and on a stock interpreter.

    python3 check.py INTERPRETERDIR [SCRIPT...]

Compiles the game with target/debug/qvc, plays each script of keys on both at
once, and writes sheets of screenshots to target/walks: SCRIPT-scummvm.png and
SCRIPT-dosbox.png. INTERPRETERDIR and the programs needed are as for run.py.
"""
import io
import os
import re
import shutil
import signal
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(HERE + "/../../../..")
OUT = ROOT + "/target/walks"
INTERPRETER = ("SIERRA.COM", "AGI", "AGIDATA.OVL", "HGC_FONT", "CGA_GRAF.OVL",
               "EGA_GRAF.OVL", "HGC_GRAF.OVL", "HGC_OBJS.OVL", "IBM_OBJS.OVL",
               "JR_GRAF.OVL", "VG_GRAF.OVL")

# A step is a key to tap, +KEY or -KEY to press or release one, a number of
# seconds to wait, `shot`, or `drop`, which types a command.
SCRIPTS = {
    "ends": "F1 2.2 shot Return .2 F1 3.3 shot Return .2 F1 2.2 shot Return .2 "
            "F1 2 shot Return .2 F1 1 shot Return .2 F1 1 shot Return .2 "
            "F1 1 shot Return .2 F1 1.2 shot Return .2 F1 1 shot Return .2 "
            "F1 1.8 shot Return",
    # Walks chained under one hold; then the right arrow held during a walk.
    "chain": "F3 .8 shot Return .8 shot Return .8 shot Return .4 F2 .4 shot "
             "Return .3 F4 .3 +Right 1 F2 .4 shot Return 3 shot Return 1 "
             "-Right F2 .4 shot Return",
    # A walk begun by a command; one stopped by F8; one left by F6.
    "cancel": "drop .5 shot Return .3 F2 .4 shot Return 2 shot Return .3 "
              "F4 .8 F8 .4 F2 .4 shot Return .8 F2 .4 shot Return .3 "
              "F4 .4 F6 .8 shot Return 2.5 F2 .4 shot Return",
    # Saved during a walk, which ends; restarted; restored, and ends again.
    "save": "F4 .3 SAVE 4 shot Return .3 F9 .5 Return 1.5 F2 .4 shot Return "
            ".3 RESTORE 5 shot Return .3 F2 .4 shot Return",
}
DIALOGS = {
    "scummvm": {"SAVE": "F5 .5 Return .5 a .3 Return .5 Return",
                "RESTORE": "F7 .5 Return .5 Return"},
    "dosbox": {"SAVE": "F5 .5 Return .5 Return .5 a .3 Return .5 Return",
               "RESTORE": "F7 .5 Return .5 Return .5 Return"},
}


def view(name, loops):
    """Writes a view of rectangles, given as (width, height, colour)."""
    starts, body = [], b""
    for cels in loops:
        starts.append(5 + 2 * len(loops) + len(body))
        data = []
        for width, height, colour in cels:
            runs = [15] * (width // 15) + ([width % 15] if width % 15 else [])
            row = bytes(colour << 4 | run for run in runs) + b"\0"
            data.append(bytes([width, height, 0]) + row * height)
        at, table = 1 + 2 * len(data), b""
        for cel in data:
            table += struct.pack("<H", at)
            at += len(cel)
        body += bytes([len(data)]) + table + b"".join(data)
    head = bytes([1, 1, len(loops), 0, 0])
    with open(f"{OUT}/{name}", "wb") as file:
        file.write(head + b"".join(struct.pack("<H", s) for s in starts) + body)


def build():
    os.makedirs(OUT, exist_ok=True)
    plain = lambda colours: [[(8, 12, c)] * 4 for c in colours]
    view("small.agv", plain((1, 2, 3, 4)))
    view("six.agv", plain((1, 2, 3, 4)) + [[(8, 12, 5)], [(8, 12, 6)]])
    view("wide.agv", [[(8, 12, 1), (12, 12, 1), (8, 12, 1), (8, 12, 1)]]
         + plain((2, 3)) + [[(8, 12, 4), (11, 12, 4)]])
    view("gull.agv", [[(6, 4, c) for c in (9, 10, 12, 14)]])
    # White, with a line `ego` cannot cross from (120, 90) to (120, 130).
    with open(f"{OUT}/wall.agp", "wb") as file:
        file.write(bytes([0xF0, 7, 0xF2, 0, 0xF6, 120, 90, 120, 130, 0xFF]))
    shutil.copy(f"{HERE}/walks.qv", OUT)
    subprocess.run([f"{ROOT}/target/debug/qvc", "--force", f"{OUT}/walks.qv",
                    "-o", f"{OUT}/game"], check=True, stderr=subprocess.PIPE)


def play(script, emulator, interpreter):
    from PIL import Image
    from Xlib import XK, X, display
    from Xlib.ext import xtest
    work = f"{OUT}/{script}-{emulator}"
    os.mkdir(work)  # and so never one that holds something else
    shutil.copytree(f"{OUT}/game", work + "/game")
    read, write = os.pipe()
    server = subprocess.Popen(
        ["Xvfb", "-displayfd", str(write), "-screen", "0", "640x400x24",
         "-nolisten", "tcp"], pass_fds=[write], stderr=subprocess.DEVNULL)
    name = ":" + os.read(read, 16).decode().strip()
    env = dict(os.environ, DISPLAY=name, SDL_AUDIODRIVER="dummy",
               SDL_VIDEODRIVER="x11", HOME=work,
               XDG_CONFIG_HOME=work + "/config", XDG_DATA_HOME=work + "/data",
               XDG_CACHE_HOME=work + "/cache")
    env.pop("WAYLAND_DISPLAY", None)
    if emulator == "scummvm":
        os.mkdir(work + "/saves")
        os.makedirs(work + "/config/scummvm")
        with open(work + "/config/scummvm/scummvm.ini", "w") as file:
            file.write("[scummvm]\noriginalsaveload=true\n")
        command = ["scummvm", "--no-fullscreen", "--no-aspect-ratio",
                   "--gfx-mode=opengl", "--window-size=640,400",
                   f"--savepath={work}/saves", "--music-driver=null",
                   "-p", work + "/game", "--auto-detect"]
    else:
        for file in INTERPRETER:
            if os.path.exists(f"{interpreter}/{file}"):
                shutil.copy(f"{interpreter}/{file}", work + "/game")
        command = ["dosbox-x", "-defaultconf", "-fastlaunch", "-nomenu"]
        for setting in ("sdl output=surface", "render scaler=none",
                        "render aspect=false", "dosbox machine=ega",
                        "mixer nosound=true", "speaker pcspeaker=false",
                        "cpu core=normal"):
            command += ["-set", setting]
        for line in (f'mount c "{work}/game"', "c:",
                     "config -set cpu cycles=3000", "SIERRA"):
            command += ["-c", line]
    x = display.Display(name)
    # Keep the pointer, which ScummVM draws, off the reports.
    xtest.fake_input(x, X.MotionNotify, x=639, y=399)
    x.sync()
    log = open(work + "/log", "w")
    player = subprocess.Popen(command, env=env, stdout=log, stderr=log,
                              cwd=work, start_new_session=True)

    def send(kind, key):
        code = x.keysym_to_keycode(XK.string_to_keysym(key))
        xtest.fake_input(x, kind, code)
        x.sync()

    def tap(key):
        send(X.KeyPress, key)
        time.sleep(0.06)
        send(X.KeyRelease, key)
        time.sleep(0.06)

    steps = SCRIPTS[script]
    for word, keys in DIALOGS[emulator].items():
        steps = steps.replace(word, keys)
    shots = []
    try:
        time.sleep(7)
        for step in steps.split():
            if step == "shot":
                png = subprocess.run(["import", "-window", "root", "png:-"],
                                     env=env, capture_output=True).stdout
                shot = Image.open(io.BytesIO(png)).convert("RGB")
                if emulator == "dosbox":  # its window is half the size
                    shot = shot.crop((0, 0, 320, 200))
                shots.append(shot)
            elif step == "drop":
                for key in "d r o p space s h e l l Return".split():
                    tap(key)
            elif re.fullmatch(r"[0-9.]+", step):
                time.sleep(float(step))
            elif step[0] in "+-":
                send(X.KeyPress if step[0] == "+" else X.KeyRelease, step[1:])
            else:
                tap(step)
    finally:
        # ScummVM can ignore a request to stop. This is only its own group.
        os.killpg(player.pid, signal.SIGKILL)
        player.wait()
        server.terminate()
        server.wait()
        log.close()
        shutil.rmtree(work)
    sheet = Image.new("RGB", (4 * 404, (len(shots) + 3) // 4 * 254), "red")
    for n, shot in enumerate(shots):
        sheet.paste(shot.resize((400, 250)), (n % 4 * 404, n // 4 * 254))
    sheet.save(f"{work}.png")


if sys.argv[1] == "--play":
    play(*sys.argv[2:])
else:
    build()
    runs = [(f"{script} {emulator}", subprocess.Popen(
        [sys.executable, __file__, "--play", script, emulator, sys.argv[1]]))
        for script in sys.argv[2:] or SCRIPTS for emulator in DIALOGS]
    for name, run in runs:
        print(name, "failed" if run.wait() else "done")
