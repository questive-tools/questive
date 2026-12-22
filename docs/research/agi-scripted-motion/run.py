#!/usr/bin/env python3
"""Plays a probe game off screen and prints what it reports.

    python3 run.py GAMEDIR scummvm [options]
    python3 run.py GAMEDIR dosbox INTERPRETERDIR [options]

GAMEDIR is written by probe.py. INTERPRETERDIR holds a legally obtained AGI 2
interpreter, whose files are copied to a temporary directory with the game.

    --arrows        tap the right and left arrow keys all the time
    --hold          hold the right arrow key down all the time
    --enter         press Enter while there is no report, for save dialogs
    --cycles=N      DOSBox-X's CPU cycles (default 3000)
    --reports=N     stop after N reports (default 1)
    --timeout=N     stop after N seconds (default 55)
    --shot=FILE     save the last screen there, as a PNG
    --log=FILE      save the emulator's own output there

Needs Xvfb, Pillow, python-xlib, ImageMagick's import, and ScummVM or DOSBox-X.
"""
import io
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from PIL import Image
from Xlib import X, display
from Xlib.ext import xtest

INTERPRETER = ("SIERRA.COM", "AGI", "AGIDATA.OVL", "HGC_FONT", "CGA_GRAF.OVL",
               "EGA_GRAF.OVL", "HGC_GRAF.OVL", "HGC_OBJS.OVL", "IBM_OBJS.OVL",
               "JR_GRAF.OVL", "VG_GRAF.OVL")
SAVED = 12  # seconds after which --hold no longer answers the save dialog
F1, ENTER, LEFT, RIGHT = 67, 36, 113, 114  # raw X keycodes

args = [a for a in sys.argv[1:] if not a.startswith("--")]
opts = dict((a[2:].split("=") + [""])[:2] for a in sys.argv[1:] if a.startswith("--"))
game, emulator = args[0], args[1]
wanted, timeout = int(opts.get("reports", 1)), int(opts.get("timeout", 55))

work = tempfile.mkdtemp(prefix="agi-probe-")
shutil.copytree(game, work + "/game")
read, write = os.pipe()
server = subprocess.Popen(
    ["Xvfb", "-displayfd", str(write), "-screen", "0", "800x600x24",
     "-nolisten", "tcp"], pass_fds=[write], stderr=subprocess.DEVNULL)
name = ":" + os.read(read, 16).decode().strip()
env = dict(os.environ, DISPLAY=name, SDL_AUDIODRIVER="dummy",
           SDL_VIDEODRIVER="x11", HOME=work, XDG_CONFIG_HOME=work + "/config",
           XDG_DATA_HOME=work + "/data", XDG_CACHE_HOME=work + "/cache")
env.pop("WAYLAND_DISPLAY", None)
if emulator == "scummvm":
    os.mkdir(work + "/saves")
    command = ["scummvm", "--no-fullscreen", "--no-aspect-ratio",
               "--gfx-mode=opengl", "--window-size=640,400",
               f"--savepath={work}/saves",
               "--music-driver=null", "-p", work + "/game", "--auto-detect"]
else:
    for file in INTERPRETER:
        if os.path.exists(os.path.join(args[2], file)):
            shutil.copy(os.path.join(args[2], file), work + "/game")
    command = ["dosbox-x", "-defaultconf", "-fastlaunch", "-nomenu"]
    for setting in ("sdl output=surface", "render scaler=none",
                    "render aspect=false", "dosbox machine=ega",
                    "mixer nosound=true", "speaker pcspeaker=false",
                    "cpu core=normal"):
        command += ["-set", setting]
    for line in (f'mount c "{work}/game"', "c:",
                 f"config -set cpu cycles={opts.get('cycles', 3000)}", "SIERRA"):
        command += ["-c", line]
x = display.Display(name)
# Keep the pointer, which ScummVM draws, off the report's 31 columns.
xtest.fake_input(x, X.MotionNotify, x=690, y=400)
x.sync()
log = open(work + "/log", "w")
player = subprocess.Popen(command, env=env, stdout=log, stderr=log, cwd=work,
                          start_new_session=True)


def hold():
    # Down again each time, as another key ends this one's repeating.
    if "hold" in opts:
        xtest.fake_input(x, X.KeyRelease, RIGHT)
        x.sync()
        time.sleep(0.05)  # or the emulator sees no new press
        xtest.fake_input(x, X.KeyPress, RIGHT)
        x.sync()


def press(key):
    xtest.fake_input(x, X.KeyPress, key)
    x.sync()
    time.sleep(0.06)
    xtest.fake_input(x, X.KeyRelease, key)
    x.sync()


def screen():
    png = subprocess.run(["import", "-window", "root", "png:-"], env=env,
                         capture_output=True).stdout
    return Image.open(io.BytesIO(png)).convert("L").point(lambda p: 255 * (p > 100))


def decode(data, image, left, top, height):
    if left + 640 > image.width or top + 25 * height > image.height:
        return None
    cell = lambda r, c: tuple(
        data[left + 16 * c + 2 * i, top + height * r + j]
        for j in range(height) for i in range(8))
    font = {cell(24, c): str(c) for c in range(10)}
    blank = (0,) * (8 * height)
    if len(font) < 10 or blank in font:
        return None
    rows = ["".join(font.get(cell(r, c), " " if cell(r, c) == blank else "?")
                    for c in range(34)).rstrip() for r in range(25)]
    whole = rows[0][:3].isdigit() and not any("?" in row for row in rows[1:])
    return rows if whole else None


def text(image):
    """The digits on the screen, a line for each row, once a report is shown:
    its last row holds the ten digits, which give the font."""
    box = image.getbbox()
    if not box:
        return None
    data = image.load()
    # The report's first and last rows both start in the first column.
    for top in range(max(0, box[1] - 8), box[1] + 3):
        for left in range(max(0, box[0] - 8), box[0] + 1):
            for height in (14, 16):  # DOSBox-X's EGA text, and ScummVM's
                rows = decode(data, image, left, top, height)
                if rows:
                    return rows
    return None


reports, last, begun, arrow = 0, None, time.time(), 0
held = saved = False
try:
    while reports < wanted and time.time() - begun < timeout:
        image = screen()
        rows = text(image)
        if rows and rows[0][:3] != last:
            last = rows[0][:3]
            reports += 1
            print("scenario", last)
            print("\n".join(row for row in rows[1:24] if row))
            print(flush=True)
        if time.time() - begun < 3:
            continue  # keys before the game starts can stop ScummVM
        if not held:
            hold()
            held = True
        if rows:
            press(F1)
            hold()
        elif "enter" in opts and not saved:
            press(ENTER)
            hold()
            saved = "hold" in opts and time.time() - begun > SAVED
        if "arrows" in opts and not rows:
            press((RIGHT, RIGHT, LEFT)[arrow % 3])
            arrow += 1
        time.sleep(0.05)
    if "shot" in opts:
        image.save(opts["shot"])
    if reports < wanted:
        print(f"only {reports} of {wanted} reports", file=sys.stderr)
finally:
    # ScummVM can ignore a request to stop. This is only its own group.
    os.killpg(player.pid, signal.SIGKILL)
    player.wait()
    server.terminate()
    server.wait()
    if "log" in opts:
        shutil.copy(work + "/log", opts["log"])
    shutil.rmtree(work)
sys.exit(reports < wanted)
