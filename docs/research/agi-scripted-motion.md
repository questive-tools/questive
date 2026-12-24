# Scripted motion and one-shot animation on AGI 2

This investigation is for #171. It covers how the interpreter moves objects under program control, plays a loop once, chooses loops and gives control to the player and back. These facts constrain the design of [scripted reactions](../DESIGN.md#scripted-reactions) for `ego`. As earlier investigations did, this reads Sierra's recovered source for an older interpreter (<https://github.com/lanceewing/agi>, commit `3762f8a6aa99453c834ece98c2d905d26f15d26f`), only as a reference for its behaviour, and compares it with ScummVM's AGI engine (`engines/agi`, commit `50c69af`). The main points were then run on interpreter 2.936 and ScummVM, with [a probe game](#the-probe). Nothing here has been run on physical hardware.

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
- ScummVM saves and restores its equivalent, `playerControl` (`saveload.cpp`). In 2.936, a restore reads back a block of interpreter data that starts at `saveStart` (`RestoreGame` in `RESTGAME.C`). The recovered source does not show whether `userCtrl` is in that block, but **2.936 does keep it**: a game saved under program control is under program control after a restore, and one saved under the player's control is under the player's (see [the probe](#the-probe)). An interpreter that did not keep it would need care: an arrow key can set `v6` before logic 0 runs, and `program.control` does not clear it. Logic 0 must also set `v6` to the direction it wants, or to 0, in every such cycle. Ego's direction is copied from `v6` again after logic 0 and before ego moves, so that is enough to discard the key.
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

Without `fix.loop`, `Animate` picks the loop from the direction, and changes it only on cycles in which the object moves. With two or three loops it uses the table `twoLoop`, and with four `fourLoop`. With one loop it never changes the loop.

**With five or more loops, interpreters differ.** In the recovered source, and in ScummVM except for King's Quest IV, the loop never changes. But interpreter 2.936 itself, run in DOSBox-X, turned views of five and six loops with loops 0 to 3, just as it turned a view of four (see [the probe](#the-probe)). So the recovered source is not exactly 2.936 here. Questive's documents and compiler had relied on it, until #178 made logic 0 choose the loop (see [Views with five or more loops](../agi-backend.md#views-with-five-or-more-loops)).

`fix.loop` stops the selection, and `release.loop` allows it again. The selection does not depend on who controls the object, so a scripted walk of ego also turns it unless its loop is fixed.

So for a view with five or more loops, such as Dino Family's Graham with walking loops 0 to 3 and knockback loops 4 and 5, whether the character turns as it walks depends on the interpreter. For it to turn everywhere, something else has to choose loops 0 to 3. There are two options:

- **Compiler-managed selection in one view.** Logic 0 maps ego's direction to a loop with the same table as `fourLoop`, and calls `set.loop` when `ego` shows another loop. The cost is a test of `v6`, `current.loop` and a few comparisons each cycle, but only in a game whose ego can have such a view. The selection has to match the interpreter's timing, which picks the loop on cycles in which the object moves. Where the interpreter turns the view too, both choose the same loop, so neither undoes the other.
- **Splitting the view.** The compiler would build a four-loop walking view and a view for the other loops, and switch between them with `set.view`. Walking then costs nothing per cycle, but each switch loads a view and may move ego (see [Changing ego's view](../agi-backend.md#changing-egos-view)). The split views also take two script buffer entries and two view numbers instead of one.

**The first option is chosen, provisionally.** At about XT speed in DOSBox-X, it costs about 2% (see [the probe](#the-probe)). The plan was to measure it on XT-class hardware (phaistos) before choosing, but that machine is not available for now, so the measurement is deferred and does not hold up the implementation. An emulator's cycle count is not a physical measurement, and the choice can be revisited once phaistos is.

## Room changes, saving and restarting

- `new.room` removes every object from the screen and resets its step size and timing (`NewRoom`). It does not reset an object's motion or cycle type. Those are reset by `animate.obj`, which a Questive room runs for ego on every entry: it sets normal motion, normal cycling, no fixed loop and no direction (`AnimateObj` in `ANIMATE.C`). Together with `userCtrl` being set again, a room change ends any scripted motion or one-shot loop of ego without setting their flags.
- A save holds every animated object's state, including its motion, its target and flag, its cycle type and whether its loop is fixed (`ReadSave(fd, aniObj)` in `RESTGAME.C`), as well as every variable and flag. So a game saved during a scripted move or a one-shot loop goes on with them after a restore, apart from the question about `userCtrl` above.
- A restart resets all of this as for a new game (`ResetAll` in `INIT.C`).

## The probe

[`agi-scripted-motion/probe.py`](agi-scripted-motion/probe.py) writes hand-assembled games that play scenarios by themselves and log `ego`'s state each cycle, and [its README](agi-scripted-motion/README.md) describes them and how to run them. They were run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, which emulates 2.917 for such a game. [The log from 2.936](agi-scripted-motion/results-2.936.txt) is kept with them. ScummVM's was the same in every scenario, line for line, except for the flag noted below.

**`move.obj`:**

- With `end.of.loop(o0, f100)` after a `move.obj` to column 120, `ego` stopped at column 100, the flag's number.
- With `move.obj` to column 77 after `end.of.loop`, 2.936 set flag 77 when the loop ended, and never the loop's own flag. ScummVM set neither.
- After `stop.motion` during a `move.obj` with a step of 4, `ego` went on walking by 4. After a second `move.obj`, with a step of 2, had replaced the first and ended normally, `ego` also walked by 4.

**Steering through `v6`,** as [the design](../DESIGN.md#scripted-reactions) proposes:

- `ego` walked and played a loop at once, whichever started first and whichever ended first, and when both ended together. Walks stopped where they should, and no other flag changed.
- `ego` stood still for one cycle when its loop ended, and `v6` was 0 in the next. Setting `v6` again in that cycle continued the walk.
- Walks that an edge or the horizon cut short set `v2` and were blocked. Walks that ended exactly at an edge, or stopped short of it only because of the step, did not set `v2` and were reached.
- Walks against a control line were blocked after two cycles without moving forward. A loop that ended during a walk, or cels that widened beside the right edge, did not end the walk early.
- **Displacement.** The probe's first version worked out the distance left from where the walk started, modulo 256, and did not handle an `ego` that is moved by a change of cel. It now adds up the movement of each cycle, between 0 and 255. Cels that pushed `ego` past its target ended the walk, reached. Cels that pushed it back from a target 255 pixels away did not end the walk early, and it ended blocked at the edge. Cels that pushed it back from the right edge again and again, which would have gone on for ever, were blocked after 8 cycles without getting nearer than before. The limit of 8 is only the probe's. Moves of `ego` by `FindPosn`, as after a change of view, were not tried.
- **Tapped arrow keys.** Tapping the right and left arrow keys all the time changed none of the 20 walks. `ego` obeyed them again after a walk.
- **A held arrow key.** Holding the right arrow key down, with the game slowed to 0.3 seconds a cycle so that the key repeats during the walks, changed none of them either. This is weaker evidence: the key was seen to act after the walk in only 9 of the 20 on 2.936, and in 3 on ScummVM, so it may not have reached the game in the others. A key held while control returns is left to the tests of the implementation.

**Turning.** A view of six loops with compiler-managed selection showed the same loop and cel in every cycle as a view of four loops that the interpreter turns, through all eight directions and stops. Without it, 2.936 turned views of five and six loops in the same way, and ScummVM left them in loop 0. A view of eight loops, tried once, did the same.

**Turning after a change of view.** `ego` walked left in a view of one loop, and was given a view of six without turning. When logic 0 compared the loop shown with the loop wanted in each cycle, `ego` showed loop 1 at once on both, in the same cycles as with a view of four loops turned by the interpreter. When it chose a loop only as the direction changed, `ego` went on walking left in loop 0 on ScummVM, until it had stopped and walked on. On 2.936 the interpreter's own turning hid the mistake, so this has to be tested on ScummVM.

**Restoring.** Both interpreters kept program control, and the player's, across a restore in the same session. `ego` did not move after a restore under program control, with or without logic 0 clearing `v6`, while the right arrow key was held down from before the save until long after the restore. After a restore under the player's control, the same key moved it. On 2.936 the key's repeats make `ego` start and stop by turns, as each is another press.

**Speed.** `ego` walked to and fro among three other animated objects, with the logic `qvc` generates to show it standing still, for 30 seconds with no delay between cycles (`v10` = 0) and `cycles=300`, about the speed of an XT. Two runs of each gave the same counts:

| Build | Cycles | Per second | Slower by |
|---|---|---|---|
| Four loops, turned by the interpreter | 491 | 16.4 | |
| Six loops, turned by the interpreter | 491 | 16.4 | 0% |
| Six loops, logic 0 choosing the loop when the direction changes | 488 | 16.3 | 0.6% |
| Six loops, logic 0 comparing the loop shown in every cycle | 480 | 16.0 | 2.2% |
| As the third, with a scripted walk's checks in every cycle | 458 | 15.3 | 6.7% |

At normal speed the interpreter runs 10 cycles a second, so all of them leave time to spare in this small game. The walk's checks are only needed while a walk is under way. ScummVM does not limit its speed as an XT does, so it was not measured.

## Walks of other objects

For [patrols](../DESIGN.md#patrols), the probe has 38 more scenarios in which object 1 walks with `move.obj`, set up as `qvc` sets up an object it shows, while `ego` stands or is walked by the player. [The log from 2.936](agi-scripted-motion/results-objects-2.936.txt) is kept with them. ScummVM's was the same, line for line, except in scenario 6, as noted below.

- **To and fro.** The flag of `move.obj` is set before logic 0 runs, in the cycle after the object arrives. Another `move.obj` in that cycle turns the object without a pause. `ego`, walked by the player, was not affected: `move.obj` changes who has control only for `ego`.
- **Arriving.** The walk ends less than one step from its target. With a step of 3, a walk from 40 to 50 stopped at 49. A walk to where the object already stands ends in the next cycle, without turning it.
- **Diagonals.** A walk of 20 pixels right and 8 down, 2 at a time, went diagonally for 4 cycles and then right.
- **Turning.** Views of two and four loops turned with the first step of each leg. With two loops, an object that had walked left kept loop 1 as it walked up. **A view of six loops turned by itself only on 2.936** (scenario 6), as for `ego`. With logic 0 choosing the loop from `get.dir`, both turned it, as they did a view of four.
- **Control lines.** An object stopped at a line, kept its direction, and its flag was never set. With a check in logic 0 that its distance to the target had stayed the same for two cycles running, it stopped and walked back. An object that started against the line was stopped by the same check, and had already turned toward the line.
- **Cels of different widths beside a control line** move the object. When a wider cel would touch the line, `FindPosn` puts the object somewhere near, up to 4 pixels back and 4 rows away here. It then walks forward again, so it **goes round for ever**: a check for two cycles without movement had not ended the walk after 220 cycles (scenarios 27 and 28). Counting the times it was moved back without getting nearer than ever before, up to 8, ended it about 24 cycles after it first met the line, with a step of 2 and of 1, and it walked back (29 and 30).
- **An object that is not drawn** does not move. If its target is less than a step away, `move.obj` still sets its flag, as if it had arrived (31 and 33). The design's own flag for whether the object is shown gives a blocked walk in both cases (32 and 34).
- **Position before drawing.** An object that is not positioned again keeps the position it had in the last room (35), so `get.posn` alone would report a stale one.
- **Direction at the start.** `get.dir` straight after `move.obj` gives the way the object is about to walk, even if a control line then stops its first step, and 0 if it is there already. An object that faced right and was blocked at once going left was turned back by a handler that uses this (37).
- **Drawn elsewhere on the way,** with `erase`, `position` and `draw`, it went on to the same target.
- **Stopped or replaced on the way,** it walked its next leg with that leg's step.
- **Targets at the right edge,** with cels of one width or of three, were reached. With `ignore.horizon`, so was one above the horizon. With `ignore.objs`, the object walked through a standing `ego`.
- **Room changes.** A walk cut short by `new.room` did not go on in the next room, where `animate.obj` had run again. **The loop does carry over:** an object that had walked left was still in loop 1 in the next room, although `set.view` had run again.
- **Restoring** a game saved on the way, once the object had been sent elsewhere, brought back its position and its walk, which ended at the first target.

**Speed.** As in the table above, on interpreter 2.936 in DOSBox-X at `cycles=300`, for 30 seconds: with one of the three other objects walking to and fro, and logic 0 checking it in every cycle, there were 457 cycles, against 491 without, which is 6.9% slower. Two runs of each gave the same counts. The simpler check, for an object that has not moved, gave 471, but does not end every walk.

## Contact

For Stage 3 of #171, the question was how a game can notice that `ego` touches another object. [`contact.py`](agi-scripted-motion/contact.py) compiles small games with `qvc` and puts hand-assembled code into their logics. All of this was run on interpreter 2.936 in DOSBox-X and on ScummVM, except the speed.

**What the interpreter offers.** Objects that do not ignore each other stop each other (see [above](#moving-an-object-to-a-point)), but no variable or flag tells the game so. The tests `posn` and `obj.in.box` compare with places fixed in the logic, not with another object. `distance(oA, oB, vN)` does compare two objects.

**`distance`** gives |x1 − x2| + |y1 − y2|, where y is the bottom row and x the left column plus half the width of the current cel, rounded down. It gives 255 if either object is not drawn, and at most 254 otherwise. ScummVM's source says so (`cmdDistance` in `engines/agi/op_cmd.cpp`), and both interpreters gave the numbers worked out from that:

| From `ego`, 7 wide at (16, 167), to an object | Expected | Both gave |
|---|---|---|
| 16 wide at (0, 167), just to the left of it | 19 − 8 | 11 |
| 16 wide at (23, 167), just to the right of it | 31 − 19 | 12 |
| 16 wide at (10, 160) | 1 + 7 | 8 |
| 5 wide at (40, 100) | 23 + 67 | 90 |
| that was never shown | 255 | 255 |
| 10 wide at (145, 9) | 131 + 158, over 254 | 254 |

The first two show why it cannot decide whether two objects overlap. Both stand side by side with `ego`, without a gap, and the exact distance is 11.5. The width of the cel being shown matters too, so the result would change as an object is animated.

**Exact overlap.** The code therefore takes a body as the columns from the object's x on, as many as the first cel is wide, and compares x and width of the two. `distance` is only a quick test that they are far apart. Twelve objects stood around `ego`, 7 wide at (70, 120), and the code noted for each whether it ever touched and whether it ever did not:

| Object | Beside `ego` | Overlapping by one pixel |
|---|---|---|
| 16 wide, to the right | at x 77: never | at x 76: always |
| 16 wide, to the left | at x 54: never | at x 55: always |
| cels 16 and 25 wide in turn | at x 77 and x 54: never | |
| cels 16 and 9 wide in turn | | at x 76 and x 55: always |
| 4 rows above and below | | always |
| 5 rows above and below | never | |

All were as expected, and stayed so while `ego` showed a loop 10 wide.

**On entry.** `on enter` showed an object overlapping `ego` by one pixel and sent it away at once, 4 pixels in each cycle. `ego` came into the room twice. With the check after the entry code, in the same cycle, they touched on both visits. With the check before it, and so first made in the next cycle, they touched on the first visit only. A trace showed that the object had already moved by then on the second visit. On the first, both interpreters moved it a cycle later. Why was not looked into.

**Hit again and again.** In the prototype, an object goes to and fro through `ego`, who stands in its way, and each beginning of a touch knocks `ego` 8 pixels away from it, 2 in each cycle. The two could touch anew as soon as they had been apart for 1 cycle, or only after 10. This is how often `ego` was hit in the object's first pass, on both interpreters:

| The object's step | Apart for 1 cycle | Apart for 10 cycles |
|---|---|---|
| 1 | 10, from x 70 to 142 | 1 |
| 2 | 1 | 1 |
| 4 | 1 | 1 |

With a step of 1, the knockback is faster than the object. It opens a gap, and the object closes it a few cycles later and hits again, until `ego` is at the edge of the screen. With 10 cycles, `ego` is hit once, and the object passes through it. In both cases, `ego` was hit again when the object came back on its next pass, if it was still in the way.

**Cost.** In [`measure.py`](agi-scripted-motion/measure.py)'s game with one patrol, at about the speed of an XT, in two runs of each, which gave the same numbers:

| Code for contact | Cycles in 20 seconds | Slower by |
|---|---|---|
| None | 410 | |
| 95 bytes, the object always too far away | 397 | 3.2% |
| 95 bytes, the object always touching | 379 | 7.6% |

## To verify

- On 2.936 and ScummVM, nothing is left. The implementation was checked for walks with #179, for one-shot loops with #180, and for both together and a restore in a new session with #181 (see [the AGI backend](../agi-backend.md#scripted-reactions-together)). A walk against another object cannot happen in a Questive game, whose objects never block `ego`.
- On physical hardware: all of the above. On phaistos, once it is available: [the squall](../examples/the-squall/README.md), the speed builds, compared with the table above, and [`measure.py`](agi-scripted-motion/README.md#cost)'s games, compared with [the backend's table](../agi-backend.md#scripted-reactions-together).

**Checked only in the compiler's tests,** with a simulated interpreter:

- the step size and cel rate after a walk or play that was stopped, replaced, released, or ended by a change of view or room. The interpreters were seen to walk the right distance after a replaced walk, and to show each play for the right time;
- something in a walk's way for only one cycle, as a play ends beside it;
- the exact cel in each cycle: `walk_from` after a release or a change of view while walking, and no standing pose in a redraw or a message in the same handler;
- reactions in `on take`, and an exit taken with a loop locked. An exit is never taken in the cycle after a play ends, as the interpreter does not move `ego` in the cycle it ends in;
- handlers in rooms declared in several parts.
