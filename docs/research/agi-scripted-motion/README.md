# Scripted motion probe

[`probe.py`](probe.py) writes the hand-assembled AGI 2 games used in [Scripted motion and one-shot animation on AGI 2](../agi-scripted-motion.md#the-probe). It needs only Python 3, and writes game data only. Sierra's interpreter files are not part of Questive and must not be committed.

```sh
python3 probe.py build motion            # 31 scenarios, one after another
python3 probe.py build motion 13-23      # some of them
python3 probe.py build motion 5-7 slow   # slowly, for run.py --hold
python3 probe.py build objects 1-7       # walks of another object
python3 probe.py build restore program   # or player, fixed or object
python3 probe.py build speed select6     # or native4, none6, check6, steer6 or patrol4
```

Each scenario plays itself for 22 cycles. In each cycle, logic 0 first logs what it finds, and at the end the game shows the log as text, a line for each cycle:

| Column | Meaning |
|---|---|
| 1, 2 | `ego`'s x and y |
| 3, 4 | its loop and cel |
| 5, 6 | `v6`, its direction, and `v2`, the edge it touched |
| 7 | the walk's result (1 reached, 2 blocked), plus 10 while a walk is under way, 20 after a restore, and 100 once the loop has ended |
| 8 | the cycle |

The line below counts the flags from 50 to 249 that are set, and gives the highest. F1 goes on to the next scenario, and Alt+Z quits.

The `objects` scenarios log object 1 instead of `ego`. Column 5 is its direction, column 6 is `ego`'s x, and column 7 has 100 added once `move.obj` has set its flag. There are 38, so play about 7 at a time, such as `1-7` with `--reports=7`. Some start their log later than cycle 1. [`results-objects-2.936.txt`](results-objects-2.936.txt) holds the output for interpreter 2.936. If the scenario numbers `run.py` prints skip one, it missed a report: play fewer at once.

The restore builds save in cycle 3 and restore in cycle 8. `program` saves under program control and gives control to the player before restoring. `player` does the opposite. `object` saves in cycle 4, while object 1 walks to 60, sends it to 20 in cycle 6, and restores in cycle 9. `fixed` is `program` with logic 0 taking control and clearing `v6` in every cycle after the restore. The speed builds show how many cycles ran in 30 seconds, as 256 times the first number plus the second.

## Running it

[`run.py`](run.py) plays a build off screen and without sound, and prints the numbers it reads from the screen:

```sh
python3 run.py build scummvm --reports=31
python3 run.py build dosbox INTERPRETERDIR --reports=31
python3 run.py build dosbox INTERPRETERDIR --enter --hold        # restore
python3 run.py build dosbox INTERPRETERDIR --cycles=300 --timeout=85  # speed
```

`INTERPRETERDIR` holds a legally obtained AGI 2 interpreter. `--enter` answers the save dialog. Two options test the arrow keys, and they are not the same:

- `--arrows` taps the right and left arrow keys all the time, each for 60 milliseconds.
- `--hold` holds the right arrow key down. A key starts to repeat only after half a second or so, longer than most walks take, so use it with a `slow` build. F1 and Enter interrupt the repeating, so the key is pressed again after each. Compare what `ego` does after the walk to see whether the key reached the game.

[`results-2.936.txt`](results-2.936.txt) holds the output for interpreter 2.936. The two interpreters differ in scenarios 2, 29, 30 and 31, as the research document explains. All 31 motion scenarios in one build take longer than the default 55 seconds, so split them or raise `--timeout`.

To run a build by hand, for example on physical hardware, copy the interpreter's files into its directory.

## Scripted walks

[`walks/walks.qv`](walks/walks.qv) is a Questive game that checks the implementation of `ego.walk` (see [the AGI backend](../../agi-backend.md#scripted-walks)). [`walks/check.py`](walks/check.py) draws its art, compiles it with `target/debug/qvc`, plays it off screen on ScummVM and on a stock interpreter at once, and writes screenshots of every result to `target/walks`:

```sh
cargo build
python3 walks/check.py INTERPRETERDIR              # all four scripts
python3 walks/check.py INTERPRETERDIR ends save    # some of them
```

It needs the same programs as `run.py`: `scummvm`, `dosbox-x`, `Xvfb`, ImageMagick's `import`, and Python's Pillow and python-xlib. Compare each script's two sheets by eye. The old sheets are removed first, and the script exits with status 1 if a run failed, which then has no sheet. A walk cut short by a report, such as those in `chain` and `cancel`, can differ by a pixel between the interpreters, as the keys are timed by the clock.

## One-shot animations

[`plays/plays.qv`](plays/plays.qv) checks `ego.play` in the same way (see [the AGI backend](../../agi-backend.md#playing-a-loop-once)), and `python3 plays/check.py INTERPRETERDIR` writes its sheets to `target/plays`. A walk of one pixel in each cycle times the plays beside it, so `x` in a report of a play's end, less the 20 the walk starts from, is how many cycles the play took. Both use [`emulators.py`](emulators.py) to run the interpreters.

## Combined reactions

[`reactions/reactions.qv`](reactions/reactions.qv) checks walks, plays and holds together (see [the AGI backend](../../agi-backend.md#scripted-reactions-together)). Its handlers log the order they run in, and F2 shows the log. [`reactions/check.py`](reactions/check.py) says what each report must be, and writes its sheets to `target/reactions`:

```sh
python3 reactions/check.py INTERPRETERDIR events holds loops1 loops2
python3 reactions/check.py INTERPRETERDIR save restart typed leave
```

`RELAUNCH` in a script stops the interpreter and starts it again, with the same saved games.

## Patrols

[`patrols/patrols.qv`](patrols/patrols.qv) checks walks of other objects (see [the AGI backend](../../agi-backend.md#patrols)). F1 starts the next of sixteen walks, and F2 reports how the last ended. [`patrols/check.py`](patrols/check.py) says what each report must be, and writes its sheets to `target/patrols`:

```sh
python3 patrols/check.py INTERPRETERDIR            # all seven scripts
python3 patrols/check.py INTERPRETERDIR ends save  # some of them
```

## The squall

[`squall/check.py`](squall/check.py) plays [the example](../../examples/the-squall/README.md) in the same way, and writes its sheets to `target/squall`: `stand` for a gust while standing, facing each way; `walk` for one while walking, for F4 pressed again and an arrow key held, and against the rock; `cove` for the cove's edge and messages; `gull` for the gull's patrol, during a gust and in both rooms; and `save` for a game saved while it flies. A picture taken in the middle of a fall can show a different cel on each interpreter, as the keys are timed by the clock.

## Contact

[`contact.py`](contact.py) tries ways to notice that `ego` touches another object, for [the research](../agi-scripted-motion.md#contact). It also needs `measure.py`, and writes its sheets to `target/contact`:

```sh
python3 contact.py INTERPRETERDIR                    # all thirteen games
python3 contact.py INTERPRETERDIR numbers slow1      # some of them
python3 contact.py INTERPRETERDIR without far near   # speed, best by themselves
```

## Contact in Questive

[`touches/touches.qv`](touches/touches.qv) checks `on touch` (see [the AGI backend](../../agi-backend.md#contact)). F10 goes from room to room, and F2 reports what touched. [`touches/check.py`](touches/check.py) says what each report must be, and writes its sheets to `target/touches`:

```sh
python3 touches/check.py INTERPRETERDIR            # all eight scripts
python3 touches/check.py INTERPRETERDIR ring gap   # some of them
```

## The crab

[`crab/check.py`](crab/check.py) plays [the example](../../examples/the-crab/README.md) in the same way, and writes its sheets to `target/crab`: `behind` and `front` for the crab passing on either side of the sailor; `hit` for one hit each time it passes, from each side; `walk` for an arrow key held through a fall; and `save` for a game saved before they touch.

## Cost

[`measure.py`](measure.py) measures the size, memory and speed of a game with and without scripted reactions, patrols and contact, on a stock interpreter only, in about 45 seconds:

```sh
python3 measure.py INTERPRETERDIR
```

It prints the sizes, and `target/measure` gets a sheet for each game with the other numbers.

**On physical hardware,** such as phaistos, copy the interpreter's files into `target/measure/NAME/game` for each of the nine games and start it there with `SIERRA`. Wait 30 seconds or more, press F2 and note the numbers, then press Enter. The count stops at 30 seconds, so it does not matter how long you wait. The memory report appears by itself 40 seconds after the start, or once the first message is dismissed. The squall itself, compiled with `qvc`, shows whether a fall looks right at that machine's speed.
