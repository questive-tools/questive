# AGI save and restore investigation

Investigated for M4 (#37): whether the original interpreter 2.936 can save and restore a single slot without prompting the player. It cannot reliably, so Questive uses the interpreter's standard dialogs (see [Saving, restoring and restarting](../DESIGN.md#saving-restoring-and-restarting)).

## Simple save

2.936 has an optional "simple save" mode. Sierra's recovered source dates it to August 1987 (`GETGAME.C` and `RESTGAME.C`). A logic turns it on with `set.simple(sN)` (action 0xAA), where string N holds a name, for example after `set.string(s1, m1)`. In this mode, the interpreter skips the save directory prompt, the description prompt and the restore confirmation, and uses the slot whose description matches the name. Space Quest II's logic 0 uses it.

A throwaway build of the compiler added `set.simple`, `save.game`, `restore.game` and `restart.game` to logic 0. It was tested on 2.936 in DOSBox-X and on ScummVM:

| Case | 2.936 | ScummVM |
|---|---|---|
| First save or restore in a session | A slot list headed "Use the arrow keys to move the pointer to your name. Then press ENTER" | Silent |
| Later saves and restores, from a hard disk | Silent | Silent |
| Running from drive A: or B: | After the first save, every save and restore asks "Please put your save game disk in drive a" | — |
| A new session with a save, restoring first | A slot list showing the name; Enter restores | — |
| Restoring with no save | An empty slot list; Enter then asks to restore an unnamed game from `\sg.12`. The empty description replaces the name, so simple save is off for the rest of the session | Nothing happens |
| Restart | Asks first, the interpreter's default; the save is kept | — |

The prompt texts are built into the interpreter, and a logic cannot tell whether a save exists, so it cannot avoid the empty-restore case. From a floppy, the usual way to run on an XT, a prompt appears on every save and restore. Simple save therefore gives no reliable benefit over the standard dialogs, which ask for a directory, a slot and a description when saving, and for a directory, a slot and confirmation when restoring.

## Physical hardware

The maintainer ran a test floppy on the NuXT described in [agi-backend.md](../agi-backend.md#physical-hardware), with one game using simple save and one using the standard dialogs. F5, F7 and F9, bound with `set.key(0, 63, …)`, `set.key(0, 65, …)` and `set.key(0, 67, …)` like Space Quest II's keys, worked as expected. The function keys could not be tested in DOSBox-X, where the test automation did not deliver them to the interpreter; Alt+S, Alt+R and Alt+T were used there instead. During M6.5 the cause was found to be the automation itself: under Xvfb, `xdotool` also pressed Alt with each function key. Sending the raw keycodes through the X test extension delivered them, and F5, F7 and F9 then worked in DOSBox-X too (see [agi-backend.md](../agi-backend.md#verification)).

## Save file names

Questive games do not yet set a game ID, so 2.936 names their saves `SG.1`, `SG.2` and so on. Two Questive games saving to the same directory would share saves. A game cannot simply set its own ID, because 2.936 quits when `set.game.id` gives an ID other than the one built into the interpreter. ScummVM keeps saves for each game it has been given separately, so it probably avoids the clash, but this has not been checked. This is tracked in #39.
