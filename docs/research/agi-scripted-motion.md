# Scripted motion and one-shot animation on AGI 2

This investigation is for #171. It covers how the interpreter moves objects under program control, plays a loop once, chooses loops and gives control to the player and back. These facts constrain the proposed [scripted reactions](../DESIGN.md#scripted-reactions) for `ego`. As earlier investigations did, this reads Sierra's recovered source for an older interpreter (<https://github.com/lanceewing/agi>, commit `3762f8a6aa99453c834ece98c2d905d26f15d26f`), only as a reference for its behaviour, and compares it with ScummVM's AGI engine (`engines/agi`, commit `50c69af`). Nothing here has been run yet: each point is to be confirmed on 2.936, ScummVM and physical hardware while implementing.

## One interpreter cycle

The main loop (`main` in `MAIN.C`) does the following, in order, each cycle:

1. It clears the controllers and reads input (`UserIn`). Under player control, the arrow keys set `v6`, ego's direction.
2. If ego is under program control, it copies ego's own direction into `v6`. Otherwise it copies `v6` into ego's direction.
3. It works out each moving object's direction from its motion (`GetObjDirs` and `ObjDir` in `ANIMATE.C`). For `move.obj` this is `MoveTo`, which can end the motion (see below).
4. It runs logic 0, which runs the current room's logic.
5. It animates (`Animate` in `ANIMATE.C`): for each object it picks the loop for its direction, advances its cel, and then moves every object (`MoveObjs` in `MOVEOBJS.C`) and draws them.

So anything logic 0 does takes effect in step 5 of the same cycle. Anything step 5 does, logic 0 sees on the next cycle.

## Program and player control

- `program.control` clears the interpreter's `userCtrl`, and `player.control` sets it and gives ego normal motion (`ProgramControl` and `PlayerControl` in `MOTION.C`). Under program control, the arrow keys do not change ego's direction (step 2 above). Typed input, `set.key` controllers and the save, restore and restart keys keep working, since they do not depend on `userCtrl`.
- `userCtrl` is not a variable or a flag. **`move.obj` on ego clears it, and the end of that motion sets it again** (`LMoveObj`, `MoveObjF` and `EndMoveObj` in `MOTION.C` and `MOVETO.C`). So a game that calls `program.control` and then moves ego gets player control back when the move ends, unless it takes control again. ScummVM does the same (`inDestination` and `motionMoveObjStop` in `motion.cpp`).
- `new.room` sets `userCtrl` (`NewRoom` in `NEWROOM.C`), so a room change always gives control back.
- ScummVM saves and restores its equivalent, `playerControl` (`saveload.cpp`). In 2.936, a restore reads back a block of interpreter data that starts at `saveStart` (`RestoreGame` in `RESTGAME.C`). The recovered source does not show whether `userCtrl` is in that block. **To verify on 2.936.** Until that is known, a game should not rely on the interpreter keeping program control across a restore. If it is not kept, an arrow key can set `v6` before logic 0 runs, and `program.control` does not clear it. Logic 0 must also set `v6` to the direction it wants, or to 0, in every such cycle. Ego's direction is copied from `v6` again after logic 0 and before ego moves, so that is enough to discard the key.
- One gap needs care. If a motion ends in step 5 (see below), `userCtrl` is already set when the next cycle reads input. An arrow key pressed then gives ego a direction before logic 0 runs. If logic 0 then calls `program.control` again, ego keeps that direction with normal motion and walks on by itself. To take control back cleanly, logic 0 must also stop ego, for example with `stop.motion`, which clears ego's direction and `v6`.

## Moving an object to a point

`move.obj(o, x, y, step, flag)` and `move.obj.v` give an object `MOVETO` motion. It saves the object's step size, uses `step` if that is not 0, and resets `flag` (`LMoveObj` and `MoveObjF`). Each cycle, `MoveTo` chooses one of the eight directions toward the target. It treats the target as reached when the object is within the step size of it on both axes, so the object can stop up to `step - 1` pixels short. When the motion ends, `EndMoveObj` restores the step size, sets `flag` and gives the object normal motion. For ego, it also clears `v6` and gives control back to the player.

The motion ends in only two ways:

- **Reaching the target**, in step 3.
- **Touching a screen edge or the horizon**, in step 5 (`MoveObjs`). `MoveObjs` clamps the object inside the screen, and below the horizon unless the object ignores it. It sets the edge variables as for any move: **for ego, `v2` is set to the edge**, as when the player walks into it. Then it calls `EndMoveObj`. ScummVM does the same (`checks.cpp`).

**Being blocked never ends it.** A control line, water or land the object may not enter, or another object it may not overlap, makes `MoveObjs` put the object back where it was, and `FindPosn` leaves it there. Its direction stays the same, so it tries again each cycle and never arrives, and `flag` is never set. A `block` rectangle (`ChkBlock` in `ANIMATE.C`) clears the direction instead, but `MoveTo` sets it again on the next cycle, with the same result. ScummVM behaves the same way. A game that waits for `flag` can therefore wait forever. So the compiler must notice that a moving object stays in one place and stop it itself, for example with `stop.motion`.

**Room exits.** A Questive room tests `v2` in its logic each cycle to take an exit (see [Moving between rooms](../agi-backend.md#moving-between-rooms)). If a scripted move reaches the edge, `v2` is set on the next cycle as if the player had walked there, and the exit would be taken. Logic 0 must clear `v2` before the room's logic runs on that cycle, as `ego.move_to` already does for its own reasons (see [Moving ego to a room](../agi-backend.md#moving-ego-to-a-room)).

## Playing a loop once

`end.of.loop(o, flag)` sets the object's cycle type to `ENDLOOP`, resets `flag`, and makes sure the object is updated and cycling (`EndOfLoop` in `CYCLE.C`). The cel it starts from is shown for a full cycle before the first advance (`NOADVANC`). `set.cel` clears `NOADVANC` (`LSetCel` in `VIEW.C`), so it must not run between `end.of.loop` and that first cycle. Each later advance (`AdvanceCel` in `ADVANCEL.C`) happens every `cycle.time` cycles. When the last cel is reached, it sets `flag`, stops cycling, gives the object `NORMAL` cycling again, and **sets the object's direction to 0**.

That last step matters when an object both moves and plays a loop. In the cycle where the loop ends, `MoveObjs` runs after `AdvanceCel` and does not move the object. A `MOVETO` motion sets the direction again on the next cycle, so the move goes on, one step late. The cost is that **a test that treats an object that has not moved as blocked must ignore the cycle in which its loop ended**.

`set.loop` fails with interpreter error 5 if the loop number is too large. However, the test is `l > loopcnt` (`SetLoop` in `VIEW.C`), so a loop equal to the number of loops passes the test and reads past the end of the view's loop table. A loop that might not exist must be checked before `set.loop`, for example against `number.of.loops`. `set.loop` keeps the current cel if the new loop has it.

## Moving and playing at once

**`move.obj` and `end.of.loop` cannot safely run on one object at the same time.** An object has one array of four bytes, `parms` (`ANIOBJ.H`), for the parameters of both its motion and its cycling. `move.obj` keeps the target column in `parms[0]` (`xt` in `MOVETO.C`), and `end.of.loop` keeps its completion flag there (`CYCLE.C`). Whichever starts second overwrites the first:

- `end.of.loop` after `move.obj` changes the target column to the number of the flag, so the object walks to the wrong place.
- `move.obj` after `end.of.loop` changes the flag to the target column. When the loop ends, the flag with that number is set, whatever the game uses it for, and the loop's own flag never is.

ScummVM stores the two separately but reproduces this deliberately, since Sierra's games depend on it (`motionActivated` and `cyclerActivated` in `motion.cpp`). It differs in one way: in the second case, it sets no flag at all.

**Steering an object without `move.obj`** avoids this. Under program control, `v6` is copied from ego's direction before logic 0 runs, and ego's direction from `v6` after it (`main` in `MAIN.C`, `interpretCycle` in ScummVM's `cycle.cpp`). An ego with normal motion therefore keeps moving in the direction logic 0 puts in `v6`, by its step size, and uses none of `parms`. Obstacles, edges, the horizon and `v2` work as for any move. Nothing gives control back by itself, because that is done only by `EndMoveObj`. Logic 0 has to notice the target, and has to set `v6` again after a loop ends, as that clears the direction. One limit is that `block` rectangles are tested before logic 0 runs, so setting `v6` each cycle would walk ego through them. Questive does not use `block`.

## Step size and cycle time

- **Only the end of a `move.obj` restores its step size** (`EndMoveObj`). `stop.motion`, `start.motion`, `normal.motion` and `player.control` end the motion without restoring it, in both Sierra's source and ScummVM (`cmdStopMotion` and the others in `op_cmd.cpp`). Ego would then go on walking at the scripted speed until the next room.
- **A `move.obj` that replaces another loses the original step size**, because it saves the current one, which is the first move's. Even when it ends normally, the object keeps the first move's speed.
- `cycle.time` stays as it was set when a loop ends or its cycle type changes.
- `new.room` sets the step size, step time and cycle time of every object to 1 in both interpreters.

## Choosing the loop

Without `fix.loop`, `Animate` picks the loop from the direction only for views with two, three or four loops (`twoLoop` and `fourLoop`), and changes it only on cycles in which the object moves. With one loop or five or more, it never changes the loop. This is already described in [Ego](../agi-backend.md#ego). `fix.loop` stops the selection, and `release.loop` allows it again. The selection does not depend on who controls the object, so a scripted walk of ego also turns it unless its loop is fixed.

So for a view with five or more loops, such as Dino Family's Graham with walking loops 0 to 3 and knockback loops 4 and 5, the interpreter will never turn the character as it walks. Something else has to choose loops 0 to 3. There are two options:

- **Compiler-managed selection in one view.** Logic 0 maps ego's direction to a loop with the same table as `fourLoop`, and calls `set.loop` when it changes. The cost is a test of `v6` and a few comparisons each cycle, but only in a game whose ego can have such a view. The selection has to match the interpreter's timing, which picks the loop on cycles in which the object moves.
- **Splitting the view.** The compiler would build a four-loop walking view and a view for the other loops, and switch between them with `set.view`. Walking then costs nothing per cycle, but each switch loads a view and may move ego (see [Changing ego's view](../agi-backend.md#changing-egos-view)). The split views also take two script buffer entries and two view numbers instead of one.

The per-cycle cost of the first option is to be measured on XT-class hardware (phaistos) before choosing.

## Room changes, saving and restarting

- `new.room` removes every object from the screen and resets its step size and timing (`NewRoom`). It does not reset an object's motion or cycle type. Those are reset by `animate.obj`, which a Questive room runs for ego on every entry: it sets normal motion, normal cycling, no fixed loop and no direction (`AnimateObj` in `ANIMATE.C`). Together with `userCtrl` being set again, a room change ends any scripted motion or one-shot loop of ego without setting their flags.
- A save holds every animated object's state, including its motion, its target and flag, its cycle type and whether its loop is fixed (`ReadSave(fd, aniObj)` in `RESTGAME.C`), as well as every variable and flag. So a game saved during a scripted move or a one-shot loop goes on with them after a restore, apart from the question about `userCtrl` above.
- A restart resets all of this as for a new game (`ResetAll` in `INIT.C`).

## To verify

- What happens to `userCtrl` across a save and a restore on 2.936.
- On 2.936: that `move.obj` and `end.of.loop` overwrite each other as described, and that ego under program control with normal motion follows `v6`.
- On 2.936 and ScummVM: scripted moves that end at the target, at a screen edge with and without an exit, at the horizon, against a control line and against another object; a one-shot loop alongside a move, ending before, after and in the same cycle; saving, restoring and restarting during each; and a room change during each.
- The per-cycle cost of compiler-managed loop selection on phaistos, compared with a game without it.
