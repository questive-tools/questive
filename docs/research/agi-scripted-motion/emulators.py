"""Plays a small game off screen on ScummVM and on a stock interpreter, for the
check.py of each game here."""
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
ROOT = os.path.abspath(HERE + "/../../..")
INTERPRETER = ("SIERRA.COM", "AGI", "AGIDATA.OVL", "HGC_FONT", "CGA_GRAF.OVL",
               "EGA_GRAF.OVL", "HGC_GRAF.OVL", "HGC_OBJS.OVL", "IBM_OBJS.OVL",
               "JR_GRAF.OVL", "VG_GRAF.OVL")


DIALOGS = {
    "scummvm": {"SAVE": "F5 .5 Return .5 a .3 Return .5 Return",
                "RESTORE": "F7 .5 Return .5 Return"},
    "dosbox": {"SAVE": "F5 .5 Return .5 Return .5 a .3 Return .5 Return",
               "RESTORE": "F7 .5 Return .5 Return .5 Return"},
}


def view(out, name, loops):
    """Writes a view of rectangles to the folder `out`, given as (width, height, colour)."""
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
    with open(f"{out}/{name}", "wb") as file:
        file.write(head + b"".join(struct.pack("<H", s) for s in starts) + body)


def remove(sheet):
    if os.path.exists(sheet):
        os.remove(sheet)


def play(out, steps, script, emulator, interpreter, cycles=3000):
    from PIL import Image
    from Xlib import XK, X, display
    from Xlib.ext import xtest
    if emulator == "dosbox" and not os.path.exists(f"{interpreter}/AGI"):
        sys.exit(f"{interpreter} has no AGI interpreter")
    work = f"{out}/{script}-{emulator}"
    os.mkdir(work)  # and so never one that holds something else
    shutil.copytree(f"{out}/game", work + "/game")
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
                     f"config -set cpu cycles={cycles}", "SIERRA"):
            command += ["-c", line]
    x = display.Display(name)
    # Keep the pointer, which ScummVM draws, off the reports.
    xtest.fake_input(x, X.MotionNotify, x=639, y=399)
    x.sync()
    log = open(work + "/log", "w")

    def start():
        player = subprocess.Popen(command, env=env, stdout=log, stderr=log,
                                  cwd=work, start_new_session=True)
        time.sleep(7)
        return player

    def stop(player):
        if player.poll() is None:
            # ScummVM can ignore a request to stop. This is only its own group.
            os.killpg(player.pid, signal.SIGKILL)
            player.wait()

    def send(kind, key):
        code = x.keysym_to_keycode(XK.string_to_keysym(key))
        xtest.fake_input(x, kind, code)
        x.sync()

    def tap(key):
        send(X.KeyPress, key)
        time.sleep(0.06)
        send(X.KeyRelease, key)
        time.sleep(0.06)

    for word, keys in DIALOGS[emulator].items():
        steps = steps.replace(word, keys)
    shots = []
    player = start()
    try:
        for step in steps.split():
            if step == "shot":
                png = subprocess.run(["import", "-window", "root", "png:-"],
                                     env=env, capture_output=True).stdout
                shot = Image.open(io.BytesIO(png)).convert("RGB")
                if emulator == "dosbox":  # its window is half the size
                    shot = shot.crop((0, 0, 320, 200))
                shots.append(shot)
            elif step == "RELAUNCH":
                stop(player)
                player = start()
            elif step == "drop":
                for key in "d r o p space s h e l l Return".split():
                    tap(key)
            elif re.fullmatch(r"[0-9.]+", step):
                time.sleep(float(step))
            elif step[0] in "+-":
                send(X.KeyPress if step[0] == "+" else X.KeyRelease, step[1:])
            else:
                tap(step)
        if player.poll() is not None:
            sys.exit(f"{emulator} ended before the script {script} did")
    finally:
        stop(player)
        server.terminate()
        server.wait()
        log.close()
        shutil.rmtree(work)
    sheet = Image.new("RGB", (4 * 404, (len(shots) + 3) // 4 * 254), "red")
    for n, shot in enumerate(shots):
        sheet.paste(shot.resize((400, 250)), (n % 4 * 404, n // 4 * 254))
    sheet.save(f"{work}.png")


def main(game, scripts, draw=None, source=None):
    """Compiles GAME/GAME.qv, whose art `draw(folder)` makes, or else the game
    `source`, which has its own, and plays each script in `scripts` that the
    command line names, or all of them, on both at once.

    A step of a script is a key to tap, +KEY or -KEY to press or release one,
    a number of seconds to wait, `shot`, `drop`, which types a command, SAVE,
    RESTORE, or RELAUNCH, which starts the interpreter afresh.

    Old sheets of the scripts to play are removed first, so a sheet that is
    there afterwards is new. Exits with status 1 if any run failed.
    """
    out = f"{ROOT}/target/{game}"
    if sys.argv[1] == "--play":
        play(out, scripts[sys.argv[2]], *sys.argv[2:])
        return
    os.makedirs(out, exist_ok=True)
    names = sys.argv[2:] or list(scripts)
    for script in names:
        for emulator in DIALOGS:
            remove(f"{out}/{script}-{emulator}.png")
    if source is None:
        draw(out)
        source = shutil.copy(f"{HERE}/{game}/{game}.qv", out)
    subprocess.run([f"{ROOT}/target/debug/qvc", "--force", source,
                    "-o", f"{out}/game"], check=True, stderr=subprocess.PIPE)
    runs = [(f"{script} {emulator}", subprocess.Popen(
        [sys.executable, sys.argv[0], "--play", script, emulator, sys.argv[1]]))
        for script in names for emulator in DIALOGS]
    failed = False
    for name, run in runs:
        status = run.wait()
        failed = failed or status != 0
        print(name, "failed" if status else "done")
    if failed:
        sys.exit(1)
