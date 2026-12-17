# Shortcut keys on AGI 2

An investigation for #122, which adds `on key` handlers (see [Keyboard shortcuts](../DESIGN.md#keyboard-shortcuts)). The design leaves open which function keys reach a game on the stock interpreters, and how a key held down is seen. As earlier investigations did, this reads Sierra's recovered source for an older interpreter (<https://github.com/lanceewing/agi>, commit `3762f8a6aa99453c834ece98c2d905d26f15d26f`), whose input routines (`USERIN.C`) are missing, and checks the points that matter with a probe game (see [The probe](#the-probe)) on Sierra's AGI 2.936 in DOSBox-X and on ScummVM 2026.1.0. It has not been run on physical hardware yet.

## Mapping keys

`set.key(ASCII, SCAN, CONTROLLER)` adds a mapping to the interpreter's key map (`SetControl` in `CONTROL.C`). Each key event the interpreter reads is looked up in the map, and a mapped key becomes a controller event instead of a character (`Translate` in `EVENT.C`), so it is never typed into the input line. A function key has ASCII code 0 and its BIOS scan code: 59 to 68 for F1 to F10, and 133 and 134 for F11 and F12.

- **Capacity.** The map holds 40 or 50 entries (`EVENT.H` and `GAME.AH` disagree), one of which ends the list, so at least 39 mappings fit. `set.key` adds an entry every time it runs, even for a key already mapped, and does nothing once the map is full. The map is kept across a restart, a save and a restore, so a game maps its keys once (see [Keys](agi-inventory-input.md#keys)).
- **Controllers.** There are 50 controllers (`NUMCONTROL` in `GAME.H`), each a byte that is set when its key is read. All are cleared at the start of every cycle, before input is read (`main` in `MAIN.C`), by `new.room` (`NEWROOM.C`), by a restore that goes ahead (`RestoreGame` in `RESTGAME.C`) and by a restart (`ResetAll` in `INIT.C`). A save, or a restore or restart the player cancels, does not clear them.

## Results

From the probe, the same on 2.936 in DOSBox-X and on ScummVM 2026.1.0 unless stated:

| Test | Result |
|---|---|
| F1 to F10, each pressed once | Each counted once. |
| F11 and F12 | Never counted. The recovered source reads the keyboard with the BIOS's original services, `int 16h` functions 0 and 1 (`GetChar` in `MISC.ASM`), which do not return them, and ScummVM does not deliver them either. |
| F5, F7 and F9, mapped like the others | Counted like the others: neither interpreter takes them for itself. |
| F8 pressed twice quickly | Counted twice. |
| F6 held for 2 seconds, at a cycle every 0.1 seconds | Counted 17 times. |
| F6 held for 3 seconds, at a cycle every 0.3 seconds | Counted 9 times by its release, and once more in the cycle after. The X server repeated it about 60 times. |
| F6 pressed while a message is shown | Not counted, then or after the message is dismissed. |
| `ta`, F6, `ke`, F8 typed with the input line on | The input line shows `take`, and F6 and F8 are counted. |

So:

- **The keys.** F1 to F10 reach a game on both interpreters, and F11 and F12 do not. With F5, F7 and F9 kept for saving, restoring and restarting, a game can use F1 to F4, F6, F8 and F10, as the design expects.
- **Once per cycle.** A key's controller is set at most once a cycle, however many times the key is pressed or repeats in it: repeats beyond one a cycle are dropped, not queued, so a held key stops acting a cycle after it is released. A key held down therefore runs its handlers once a cycle while it repeats, at whichever is slower, the keyboard's repeat rate or the cycle rate. On the X server the tests used, repeating 25 times a second after 0.66 seconds, that is every cycle at the normal speed. A PC's keyboard repeats about 11 times a second by default.
- **Messages.** A key pressed while a message is shown is taken by the message, as the design says, and is not handled afterwards.
- **Typing.** A mapped function key does not disturb what the player is typing, as for Tab.

## The probe

A hand-assembled game written for this investigation. [`agi-shortcut-keys/probe.py`](agi-shortcut-keys/probe.py) writes it, and [its README](agi-shortcut-keys/README.md) describes the builds.

- **Logic 0.** It maps Alt+Z to quitting, and F1 to F12 to controllers 11 to 22. Each cycle, it counts the controllers that are set in v40 to v51, and shows the counts with `display` when one changes.
- **The room.** Entering it draws an empty picture and prints a message.
- **Variants.** One build turns the input line on, and shows the counts at the top of the screen. Another runs a cycle every 0.3 seconds instead of every 0.1.

The keys were sent through the X test extension under Xvfb, which repeats a held key like a host keyboard. On physical hardware, the NuXT described in [the AGI backend](../agi-backend.md#physical-hardware), with a real keyboard, all three builds counted F1 to F10 and never F11 or F12, as under DOSBox-X and ScummVM. How a held key is counted, with the keyboard's own repeat, is still to check there. An IBM 83-key keyboard has only F1 to F10.
