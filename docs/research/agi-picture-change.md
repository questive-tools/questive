# Changing a room's picture on AGI 2

An investigation for M6.5 (#86), which lets a room choose its picture before it is shown (`on draw`) and change it during play (see [Choosing a room's picture](../DESIGN.md#choosing-a-rooms-picture)). It reads Sierra's recovered source for an older interpreter (<https://github.com/lanceewing/agi>, commit `3762f8a6aa99453c834ece98c2d905d26f15d26f`), as earlier investigations did. The source predates 2.936, so every conclusion here must still be checked on 2.936, on ScummVM and on the NuXT before it is relied on.

## Drawing and showing

The interpreter draws into a buffer in memory and copies it to the screen only when told to.

- `draw.pic(vN)` (`Picture` in `PICTURE.C`) needs the picture loaded. It calls `RestoreAll`, which takes every drawn object out of the buffer, restoring the background saved under it; then `DrawPic`, which clears the buffer and draws the picture's visual, priority and control data; then `AllInBack`, which puts the objects back in the new buffer. It sets `picVisible` to false, and records `S_DRAWPIC` in the script buffer.
- While `picVisible` is false, the routine that copies a moving object to the screen (`CMOBJSBR.ASM`, near "is picture on screen?") does nothing, so nothing of the new picture reaches the screen.
- `show.pic` (`ShowPic`) closes any message window, copies the whole buffer to the screen (`BackToScrn`) and sets `picVisible`.

So `draw.pic` followed by `show.pic` replaces the visual, priority and control screens together, and keeps every object where it was, with its view, loop, cel and cycling. Nothing is displayed between the two, and the first frame shown is the new scene. Drawing more than one picture before `show.pic` displays only the last. The objects are put back without `FindPosn`, so an object the new picture blocks is not moved; the control screen only matters again when it next moves.

This is how the backend can carry out both kinds of assignment:

- In `on draw`, an assignment only sets the variable that holds the room's picture number. The room's entry code then loads, draws and discards that picture once, draws `ego` and the objects, and calls `show.pic`, as it does now with a fixed number. Only the chosen picture is ever drawn.
- During play, an assignment of a different picture is `load.pic`, `draw.pic`, `discard.pic` and `show.pic`, with the number kept in a variable of the backend's own, which is saved with the game. Assigning the picture already shown is skipped by comparing that variable.

## Memory

The interpreter allocates memory as a stack (`MEMMGR.C`). `load.pic` allocates the picture above everything loaded so far, and `discard.pic` (`DiscardPic`) frees it by moving the top of the stack back to it, which frees everything allocated after it as well. Loading, drawing and discarding a picture in a row, as the backend already does on entry, is therefore safe at any time: nothing is allocated between the load and the discard. The memory needed is that of the largest picture on top of the room's logic and views, only while it is drawn, as on entry. A room that changes its picture needs no more memory than one that draws its largest picture on entry.

## The script buffer

Every `load.pic`, `draw.pic` and `discard.pic` adds an entry to the script buffer (`AddScript` in `SCRIPT.C`), as do `load.logic` and `load.view`. `new.room` empties it. When it is full, the interpreter stops with "Script buffer overflow" (error 11). [agi-backend.md](../agi-backend.md#objects) gives its default size as 50 entries.

Each picture change during play adds three entries. Questive has no loops, and a room's handlers run once per visit, so the number of changes in a visit is bounded by the number of assignments in the code that can run, and `qvc` can count the worst case for each room and report a source-located error, or raise the size with `script.size`, before the buffer can overflow. Which of the two to do is left to the implementation, after measuring how many entries the tutorial's rooms use.

## Restoring

`Restore` (`RESTORE.C`) frees everything, sets `picVisible` to false and replays the script buffer: each `S_LOADPIC`, `S_DRAWPIC` and `S_DSCRDPIC` is carried out again, in order, so a room whose picture changed is drawn with each picture in turn, and ends with the last. It then draws the objects and copies the buffer to the screen once (`BackToScrn`). No picture drawn on the way is displayed, and no logic runs. A restored game should therefore show the picture on the screen when it was saved, with no earlier picture flashing up. Restoring takes longer the more changes a visit has made, which matters most on slow hardware.

## To check on 2.936, ScummVM and the NuXT

- A picture change keeps `ego` and the objects shown, with their positions, cels and cycling, and blocks `ego` with the new control lines.
- The first frame of a room whose `on draw` chooses a picture is that picture, with no frame of the default.
- A change during play is complete before a message printed after it.
- Restoring a game saved after a change shows the changed picture, without showing the default first.
- How many script buffer entries the tutorial's rooms use, and the free memory reported by `MEM` before starting the game on the NuXT.
