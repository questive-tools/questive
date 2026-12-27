# AGI 2 backend

`qvc` compiles a checked game to AGI 2 game files. This document describes the generated files, how the game is lowered to AGI logic, the limits that produce errors, and how the output was verified. For why the backend generates AGI directly, see the [AGI backend decision](DESIGN.md#agi-backend-decision) and the [research](research/agi-backend.md).

The backend has two stages, kept separate from the engine-independent game representation (`src/game.rs`):

- **Resource validation** (`src/agi/picture.rs`, `src/agi/view.rs`) checks imported picture and view files against the [import contract](research/agi-resource-import.md#proposed-import-contract).
- **Lowering** (`src/agi/lower.rs`) turns the game into AGI logic resources. It assigns logic, picture and view numbers, applies AGI's limits and encodes message text, reporting source-located errors.
- **Serialization** (`src/agi/v2.rs`, with bytecode and logic encoding in `src/agi/logic.rs`) writes those resources as AGI 2 files.

## Generated files

| File | Contents |
|---|---|
| `LOGDIR` | One 3-byte entry per logic: volume (4 bits) and offset (20 bits), big-endian |
| `PICDIR` | One 3-byte entry per picture, in the same format |
| `VIEWDIR` | One 3-byte entry per view, in the same format |
| `SNDDIR` | Empty: there are no sounds yet |
| `VOL.0` | Every logic, then every picture, then every view, each with a 5-byte header (`12 34`, volume, little-endian length) |
| `WORDS.TOK` | The vocabulary (see [Words](#words)): 26 letter offsets, the words, and a terminator. A game with nothing to command has none |
| `OBJECT` | Room for 16 animated objects, a placeholder inventory item, `?`, and an item for each managed object, encrypted |

Before writing, `qvc` checks the output directory for entries with these names, ignoring case as DOS does. If any exist, it writes nothing and reports them, so a mistaken `-o` cannot destroy an existing game. With `--force` it removes those entries and creates new files, so a symbolic link is replaced rather than followed. Directories are never replaced, and other files, such as the interpreter's, are kept. Writing is not transactional: an error partway through can leave a mix of old and new files.

Logic messages are encrypted with the AGI key (`Avis Durgan`). The output contains game data only. To play it, add the files of an AGI 2 interpreter, or open the directory in ScummVM. Sierra's interpreter files and game data are not part of Questive and must not be committed or redistributed.

## Lowering

Each room becomes a logic, numbered from 1, including the rooms declared in areas. Rooms are numbered in declaration order, except that the rooms of a reopened area are numbered together, where the area is first declared (see [Areas](#areas)). Logic 0 is the main logic, which the interpreter runs every cycle. It starts the game in `ego`'s starting room, lets the player quit with Alt+Z (see [Leaving a game](#leaving-a-game)) and save, restore and restart with F5, F7 and F9 (see [Saving, restoring and restarting](#saving-restoring-and-restarting)), and runs the current room's logic:

```text
if (!isset(f200)) {     // the first cycle of a new game
    set(f200);
    assignn(v10, 2);    // normal speed
    if (!isset(f6)) {   // not after a restart, which keeps the key map
        set.key(0, 44, c1); // Alt+Z sets controller 1
        set.key(0, 63, c2); // F5
        set.key(0, 65, c3); // F7
        set.key(0, 67, c4); // F9
        set.key(9, 0, c5);  // Tab, in a game with commands
    }
    accept.input();     // in a game with commands (see Built-in commands)
    set(f201);          // if ego has a view: place it when it is first drawn
    assignn(v206, 0);   // if ego is given views: its own (see Changing ego's view)
    ...                 // initialize the global bindings
    new.room(START);    // ends this cycle
}
if (controller(c1)) {
    quit(0);            // asks the player first
}
if (controller(c2)) {
    save.game();
}
if (controller(c3)) {
    restore.game();
}
if (controller(c4)) {
    restart.game();     // asks the player first
}
if (controller(c5)) {   // in a game with commands
    status();           // the inventory screen
}
...                     // find what was typed, in some games (see Verbs)
call.v(v0);             // v0 is the current room
...                     // the commands (see Built-in commands and Verbs)
return();
```

A room logic runs its `on enter` handler while the interpreter's new-room flag, `f5`, is set, which it is during the first cycle in a room. First, the newly entered areas initialize their bindings (see [Areas](#areas)) and the room's `on draw` chooses its picture (see [Changing pictures](#changing-pictures)). A room with a picture then draws it, and if `ego` has a view, `ego` is drawn too (see [Ego](#ego)). The picture is then shown, so the whole scene is on screen before the areas' `on enter` handlers run and the room's bindings are initialized and its handler runs. A room without a picture draws and shows a black picture if `ego` has a view, any room shows an object (see [Objects](#objects)) or a managed object with a view can be in a room (see [Placed objects](#placed-objects)), because the interpreter puts no object on the screen until a picture has been shown (`picVisible` in Sierra's `PICTURE.C` and `CMOBJSBR.ASM`), and to clear the picture buffer (see [Moving between rooms](#moving-between-rooms)):

```text
if (isset(f5)) {
    assignn(v200, 0);   // the picture's number; picture commands take a variable
    ...                 // initialize newly entered areas' bindings (see Areas)
    ...                 // on draw, which may assign v200 another picture
    load.pic(v200);
    draw.pic(v200);     // clears the picture buffer, then draws
    discard.pic(v200);
    animate.obj(o0);    // if ego has a view
    load.view(0);       // load.view.v(v206) if ego is given views
    set.view(o0, 0);    // set.view.v(o0, v206) if ego is given views
    if (isset(f201)) {  // only at the start of the game
        reset(f201);
        position(o0, 80, 140);
    }
    if (isset(f203)) {  // in a game that moves ego to a position
        reset(f203);
        position.v(o0, v207, v208);
    }
    draw(o0);
    ...                 // the managed objects here (see Placed objects)
    show.pic();
    ...                 // the newly entered areas' on enter (see Areas)
    ...                 // initialize the room's bindings (see Bindings)
    print(m1);          // print("...")
    quit(1);            // quit(): quit without asking
}
if (equaln(v2, 2)) {    // every cycle: east = ROOM (see Moving between rooms)
    ...                 // leave areas (see Areas)
    new.room(ROOM);
}
return();
```

A room without a declared picture draws a black picture that `qvc` adds after the imported pictures, unless the game uses no picture, `ego` has no view, no room shows an object and no managed object with a view can be in a room. Such a game, as in M1, has no picture commands, and an `ego` without a view has no object commands.

`v10` is the interpreter's delay between cycles, in twentieths of a second. It starts at 0, which runs the game as fast as the computer allows, so that `ego` crosses the screen in under a second on a fast machine. Sierra's games start at 2, which their menus call normal speed, and so does every compiled game. Flags 200 and 201 are cleared when the game restarts, so a restart is a new game, as the [design](DESIGN.md#future-game-wide-initialization) requires, and `ego` starts at its starting position again. Each distinct message is stored once per logic.

## Pictures

A picture file is a raw, uncompressed AGI picture, as described in [Picture and view resources](DESIGN.md#picture-and-view-resources). Pictures that a room uses are numbered from 0 in declaration order and packaged unchanged. A picture that no room uses is still read and validated, but left out, with a warning.

Every picture is validated strictly, because how Sierra's interpreter handles malformed pictures is undocumented (see the [import contract](research/agi-resource-import.md#proposed-import-contract)):

- The file is a sequence of drawing commands `F0` to `FA`, each followed by argument bytes below `F0`, and ends with `FF`. Any other command byte, or anything after the `FF`, is an error.
- Colours are 0 to 15. A pen setting (`F9`) may only use the size, shape and splatter bits (`37`). A command's arguments must form complete points, or complete pattern-and-point groups for a splatter pen. A command with no arguments does nothing and is accepted.
- Every x coordinate is at most 159 and every y coordinate at most 167, including each end point of a relative line (`F7`).
- The file is at most 65,535 bytes, the largest resource a `VOL` header describes. This is checked first, and `qvc` reads at most one byte more than that, so choosing a huge file by mistake costs neither time nor memory.

An error points at the `file` string and gives the byte offset of the problem. If the file is invalid but recognisably in a related format, a second note says so and how to get a raw export: a file that still has a 5-byte `VOL` header with a matching length (as AGDS writes), a JSON file (as Agikit 0.8 writes), or an AGI 3 picture with packed colour numbers. These are identified only after validation fails, so a valid picture is never rejected for resembling one.

## Changing pictures

`v200` holds the number of the room's picture. It is set to the declared picture, or the black one, before the room's `on draw` runs, and `picture = NAME;` in `on draw` only assigns it another number, so only the picture chosen when `on draw` ends is drawn. Nothing is on the screen until `show.pic`, so the first frame of the room is the chosen picture (see the [investigation](research/agi-picture-change.md)). The black picture is added whenever a room declares no picture, even if its `on draw` always chooses one.

Anywhere else, `picture = NAME;` replaces the picture at once, unless it is the one shown:

```text
if (!equaln(v200, N)) {
    assignn(v200, N);
    load.pic(v200);
    draw.pic(v200);     // takes the objects out of the picture buffer, draws, and puts them back
    discard.pic(v200);
    show.pic();         // the whole new scene at once
}
```

`draw.pic` replaces the visual, priority and control screens together, and keeps every object where it is, with its view, loop, cel and cycling (`Picture` in Sierra's `PICTURE.C`). Objects are put back without being moved, even onto a place the new picture blocks. Loading, drawing and discarding in a row needs no more memory than drawing the room's largest picture on entry, as the interpreter frees the picture as soon as it is drawn. `v200` is saved with the game. Restoring replays the script buffer (see below), which draws each picture the visit drew again, off the screen, and shows the last.

**The script buffer.** The interpreter records every logic, view and picture loaded, and every picture drawn or discarded, since the last `new.room`, in a buffer of 50 entries, so that restoring can do them again, and stops the game when it is full (`SCRIPT.C`). `qvc` works out the most a visit to each room can record: 1 for the room's logic, 3 for its first picture, 1 for each view it loads, counting a view once however many objects use it, and 3 for each picture change on the path through its handlers with the most: its areas' `on enter`, its own `on enter`, and the `on exit` handlers of the exit that run the most before its `new.room`. A room that may record more than 50 is an error. In a game that changes `ego`'s view, the views a room loads include those `ego` may be given (see [Changing ego's view](#changing-egos-view)). `script.size` could make the buffer larger, but the recovered source only allocates the buffer once (`InitScript`), so it is not used. An assignment of the picture already shown records nothing, but is counted.

## Views

A view file is a raw, uncompressed AGI view, as described in [Picture and view resources](DESIGN.md#picture-and-view-resources). `ego` and the other objects can have views. Each view used is numbered from 0 in declaration order and packaged unchanged; a view that nothing uses is still read and validated, but left out, with a warning. How `ego` is shown is described in [Ego](#ego), and the other objects in [Objects](#objects).

Every view is validated strictly, following the [import contract](research/agi-resource-import.md#proposed-import-contract):

- The header gives at least one loop, and every loop has at least one cel. Every offset points inside the file.
- A cel is 1 to 160 pixels wide and 1 to 168 pixels high. Each of its rows is a sequence of runs, each a colour and a count of 1 to 15 pixels, adding up to at most the cel's width, and ends with `00`.
- A description, if present, ends with a `00` byte. Its bytes are not otherwise checked; `qvc` never displays it.
- The header, each loop's cel table, each cel and the description are separate structures that must not overlap. Two loops may share a cel table, and two cel tables may list the same cel, unless it is mirrored. Each cel may use the bytes up to the start of the next structure, or the end of the file, and unused bytes between structures are allowed.
- The file is at most 65,535 bytes, checked first, as for pictures.

**Mirrored cels.** A cel flagged as mirrored is shown flipped in a loop other than its source loop, the loop number stored in the cel. The source loop must exist and show the cel. Until 2.936 has been tested with more complicated sharing, a mirrored cel is limited to its source loop and one other, and the two loops must share one cel table, not list the cel from separate tables. This is enough for the usual four-direction view whose left and right loops are mirror images. Mirrored cels are also limited to loops 0 to 3, because the older interpreter keeps only two bits of the source loop number.

Sierra's interpreter flips a mirrored cel in place, rewriting its rows within the bytes the cel occupies and storing the loop it now faces, and an editor must leave room for that by padding the cel. `qvc` simulates the flip routine recovered from an older interpreter (`MirrorCell` in `CMOBJSBR.ASM`): it drops each row's leading transparent runs, reverses the remaining runs, and puts transparent runs of up to 15 pixels in front for the pixels the row left out at its end. The cel is flipped repeatedly, as when the player turns back and forth, until an encoding repeats; each result must fit in the cel's storage and in the routine's 2,048-byte buffer. The simulation stops after 16 flips of one cel or 4,096 flips in one view, and a view that has not repeated by then is rejected; valid cels repeat within a few flips.

The simulation tracks only the encoding, although the [import contract](research/agi-resource-import.md#proposed-import-contract) asks for the source loop and orientation to be tracked too. With two loops this loses nothing. Every flip switches the stored loop to the other loop, so after `k` flips the rows are the original flipped `k` times, and the stored loop is the source loop exactly when `k` is even. Which loops a game draws decides only how far the cel gets along this one sequence, never which flip comes next, and reloading the view starts the sequence again. A flip depends only on the rows and on the cel's width, height and transparent colour, which never change, so once an encoding repeats, every later encoding repeats one already checked. Each flip mirrors the pixels of every row, so the source loop always shows the cel as stored and the other loop always shows it mirrored. With a third loop, the stored loop would no longer follow from the number of flips: drawing loops 0, 1, 2 and then 0 again flips the cel three times and shows loop 0 mirrored. These rules are provisional until 2.936 has been tested with mirrored views.

An error points at the `file` string and gives the byte offset of the problem. A file that still has a 5-byte `VOL` header with a matching length, followed by a valid view, is identified, as is an AGI256 view (starting `0F F0`), which needs a modified interpreter.

## Views from PNG frames

A view declared with `directory` (see [Views from directories of PNG frames](DESIGN.md#views-from-directories-of-png-frames)) is built from its frames into a raw AGI view, which is then validated, numbered and packaged exactly as a view read from a file, so every rule in [Views](#views) applies to it too, and so do the warnings about walking cels of different widths (see [Ego](#ego) and [Moving between rooms](#moving-between-rooms)). [The lighthouse keeper](examples/lighthouse-keeper/README.md) is a runnable example, with the artist's workflow.

**Reading the images.** A frame must be a valid, still PNG file of at most 1 MiB, with an 8-bit or lower bit depth: palette, greyscale or RGB, with or without an alpha channel or a `tRNS` chunk. A 16-bit image is an error that asks for it to be saved with 8 bits per channel, because its colours cannot be compared exactly with the palette. PNG compresses losslessly, so the colours read are exactly the colours drawn. An animated PNG, with an `acTL` chunk, is an error. Each pixel is decoded to its colour and alpha, as the sample values stored in the file: `iCCP`, `sRGB`, `gAMA` and `cHRM` chunks are ignored, and no gamma or colour-space conversion is applied; the image's own palette indices, if it has any, mean nothing to the target. The size is checked from the PNG header before the image is decoded: it is 2 to 320 pixels wide and 1 to 168 pixels high.

**Transparency.** A pixel with alpha 0 is transparent and one with alpha 255 is opaque. Any other alpha is an error, in either palette mode, so that soft edges are not silently made hard. The colour stored in a transparent pixel is ignored.

**Double width.** AGI pixels are twice as wide as they are high, and artists draw them as two identical pixels side by side. The image's width must be even, and each pair of pixels, columns 0 and 1, 2 and 3, and so on, must be identical: both transparent, or both opaque with the same colour, as read from the file. A cel is half as wide as its image, so a 32 × 32 image gives a 16 × 32 cel, which may be 1 to 160 pixels wide and 1 to 168 high. A pair that differs is an error giving its coordinates. Nothing is resampled, so an image drawn at the wrong scale is reported rather than squashed.

**The palette.** Opaque colours are compared with the 16 colours of the EGA palette, whose index is the AGI colour:

| Index | Colour | Index | Colour |
|---|---|---|---|
| 0 | `#000000` black | 8 | `#555555` dark grey |
| 1 | `#0000AA` blue | 9 | `#5555FF` light blue |
| 2 | `#00AA00` green | 10 | `#55FF55` light green |
| 3 | `#00AAAA` cyan | 11 | `#55FFFF` light cyan |
| 4 | `#AA0000` red | 12 | `#FF5555` light red |
| 5 | `#AA00AA` magenta | 13 | `#FF55FF` light magenta |
| 6 | `#AA5500` brown | 14 | `#FFFF55` yellow |
| 7 | `#AAAAAA` light grey | 15 | `#FFFFFF` white |

With `palette = strict`, any other opaque colour is an error giving the colour and the coordinates of its first pixel. With `palette = normalize`, it is mapped to the palette colour at the smallest squared distance in 8-bit RGB, `(r₁ − r₂)² + (g₁ − g₂)² + (b₁ − b₂)²`, choosing the lower index if two are equally near. Each frame with mapped colours gets one warning, listing each colour, how many pixels use it and where the first is, and what it became, for example `#010100` to `#000000` (black). As for the error with `strict`, at most four colours are listed, with a count of the others. The pairs are checked before mapping, so two different colours that happen to map to the same index still make an error.

**The transparent colour.** An AGI cel names one colour as transparent, and pixels of that colour are not drawn. Each cel uses the lowest colour index that none of its opaque pixels use, whether or not the cel has transparent pixels, so a visible colour is never made transparent. A cel whose opaque pixels use all 16 colours therefore cannot be stored, even if it has no transparent pixels, and is an error.

**Encoding.** The view has the two header bytes `01 01` that the tutorial's views use, one loop table entry per loop in order, no description, and no mirrored or shared cels. Each loop's cel table lists its cels in order, and each cel follows its loop's table. Each row is encoded as runs of at most 15 pixels, the colour in the high nibble and the count in the low one, with adjacent pixels of one colour in one run, transparent pixels at the end of a row left out, and `00` at the end of the row. The view is then validated as any other. Its limits of 255 loops, 255 cels in a loop and 160 × 168 pixels in a cel are checked there, though the two-digit frame names already allow at most 100 loops of at most 100 cels, and the image size check keeps cels within 160 × 168.

**Size.** A view is at most 65,535 bytes, and its loop and cel tables hold 16-bit offsets, so the encoder enforces the limit while it builds the view rather than leaving it to validation. Frames are read, checked and encoded one at a time in loop and cel order, and each frame's decoded image is dropped once its cel is encoded, so at most one decoded image is held, of at most 320 × 168 pixels, however many frames the directory has. Sizes and offsets are computed with checked arithmetic, and the encoder rejects the view as soon as an offset or the view's length would exceed 65,535, before storing anything in 16 bits, so a large set of frames can neither wrap an offset nor grow the view without bound. The error, at the `directory` string, names the frame whose cel crossed the limit. The frames after it are still read and checked, so that every bad frame is reported, but nothing more is encoded.

## Ego

`ego` is animated object 0. If it has a view, every room logic adds it to the animated objects and draws it when the room is entered, because `new.room` removes every object from the screen. The interpreter then does the rest natively: the arrow keys move `ego` (pressing one again stops it), it is animated with the loop for its direction while it moves, and it is drawn in front of or behind parts of the picture according to the picture's priority screen. It cannot walk onto the picture's control lines that block movement (priority 0) or past the horizon. A view meant for walking has a loop for each direction, in the interpreter's order: right, left, down, up.

The interpreter chooses `ego`'s loop from its direction only when the view has two, three or four loops (`twoLoop` and `fourLoop` in Sierra's `ANIMATE.C`): with two or three it uses loops 0 and 1, and with four all four. With one loop it never changes the loop, and `ego` walks with loop 0. With five or more, interpreters differ, so logic 0 turns `ego` with loops 0 to 3, as if the view had four (see [Views with five or more loops](#views-with-five-or-more-loops)). These are the walking loops; any other loop, such as loop 2 of a three-loop view or loop 4 of a six-loop view, is never shown by walking and may hold a special animation of any size. The interpreter tests the whole width of `ego`'s bottom row, using the cel being shown, against block lines and the screen edges, so if the cels of a walking loop differ in width, how close `ego` can come to an obstacle on its right changes as the cels cycle, and `ego` can be stopped or moved back depending on which cel is showing. `qvc` therefore warns, at the `view` property of `ego`, or for a view `ego.set_view` gives it, where it is first given, about each walking loop whose cels differ in width, giving the loop and its narrowest and widest cels, whether or not the game has exits. Loops of different widths from each other are not warned about. The warning at an `east` exit described in [Moving between rooms](#moving-between-rooms) is separate, as it concerns a particular exit, so loop 0 can be warned about in both places.

The interpreter goes on cycling an object's cels whether or not it moves, so on its own `ego` walks on the spot when it stops. Sierra's games stop the cycling in their own logic, and so does logic 0 of every game where `ego` has a view, after the room's logic has run:

```text
get.posn(o0, v201, v202);          // where ego is now
reset(f202);
if (equaln(v6, 0)) {               // v6: ego's direction, 0 when stopped
    set(f202);
}
if (equalv(v201, v203) && equalv(v202, v204) && equalv(v6, v205)) {
    set(f202);                     // not moved or turned since last cycle
}
if (isset(f202)) {
    stop.cycling(o0);
    set.cel(o0, 0);                // the standing pose
}
if (!isset(f202)) {
    start.cycling(o0);
}
assignv(v203, v201);               // remember for the next cycle
assignv(v204, v202);
assignv(v205, v6);
```

`ego` is still when the player has stopped it, and when it walks into something without moving, such as a block line or an edge without an exit: its direction is unchanged, but so is its position. Space Quest II's logic 0 makes the same tests. Comparing the direction too means `ego` starts walking again at once: in the cycle a key is pressed, its direction changes before it has moved. While still, `ego` shows cel 0 of the loop for the direction it last faced. Using cel 0 of each loop as the standing pose is a convention of Questive's AGI backend, not part of the AGI view format, which gives no cel a special meaning; Sierra's games choose their own poses in their logic. A view for `ego` should draw it standing in cel 0 of each loop. Choosing other standing poses, or idle animations, is left for later. This runs after the room's logic because `set.cel` needs `ego`'s view, which `new.room` removes and the room's logic sets again. In a game that plays loops, `ego`'s cels are left alone while a loop is locked (see [Playing a loop once](#playing-a-loop-once)).

### Views with five or more loops

Interpreter 2.936 turns such a view with loops 0 to 3, but ScummVM never changes its loop (see [the research](research/agi-scripted-motion.md#choosing-the-loop)). So if `ego` can have one, logic 0 chooses the loop, as both do for a view of four:

```text
if (greatern(v6, 0)) {             // ego has a direction
    current.loop(o0, v203);
    if (greatern(v6, 1) && lessn(v6, 5) && !equaln(v203, 0)) {
        set.loop(o0, 0);           // right, and its diagonals
    }
    if (greatern(v6, 5) && !equaln(v203, 1)) {
        set.loop(o0, 1);           // left, and its diagonals
    }
    if (equaln(v6, 5) && !equaln(v203, 2)) {
        set.loop(o0, 2);           // down
    }
    if (equaln(v6, 1) && !equaln(v203, 3)) {
        set.loop(o0, 3);           // up
    }
}
```

- It compares the loop shown in every cycle, instead of waiting for `v6` to change: `ego.set_view` can leave `ego` walking on in loop 0 of its new view. A standing `ego` keeps its loop.
- It runs after the room's logic and the commands, which may change `ego`'s view, and before [the code for `walk_from`](#keeping-the-standing-cel-out-of-the-walk), which must see the loop turned to. The interpreter would choose the loop just after logic 0 ends, so `ego` turns in the same cycle as in a view of four loops. `v203` is free until logic 0 remembers `ego`'s position in it, last.
- If `ego` can also have a view of fewer loops, `number.of.loops(o0, v203)` runs first, and the outer test also needs `greatern(v203, 4)`.
- A game in which `ego` has no such view has none of this code, and compiles to the same bytes as before.

**Checked** on interpreter 2.936 in DOSBox-X and on ScummVM 2026.1.0, with a test game whose loops and cels each have a colour, read from the screen continuously. The results were the same on both. A view of six loops, walking from cel 1, turned in the four directions and the four diagonals, and stood in the loop it last walked with. Walking on in a view of one loop, in each of the four directions, and given the view of six, `ego` turned at once. Given it while standing, `ego` kept loop 0 until it walked, even the way it had walked before. It also turned after switching between views of one, four, five and six loops, on entering a room whose `on draw` gave the view, and after restoring and restarting. On entering that room, 2.936 showed loop 0 for a moment before `ego` turned, as it does with a view of four loops. `cargo test` compares every cycle with a view of four loops, in a model of both interpreters.

### Keeping the standing cel out of the walk

The interpreter's normal cycling goes through every cel of a loop, so cel 0 is part of the walk. For a view with `walk_from = 1` (see [Keeping the standing pose out of the walk](DESIGN.md#keeping-the-standing-pose-out-of-the-walk)), logic 0 leaves it out. The interpreter advances `ego`'s cel after the logics have run and before it draws `ego` (`Animate` and `AdvanceCel` in Sierra's `ANIMATE.C` and `ADVANCEL.C`), so in the cycle in which `ego` shows the last cel, setting cel 0 makes the interpreter advance to cel 1, and cel 0 is never drawn:

```text
if (!isset(f202)) {                // ego is walking (see above)
    current.cel(o0, v203);
    last.cel(o0, v204);
    if (equalv(v203, v204)) {
        set.cel(o0, 0);            // the interpreter goes on to cel 1
    }
    if (!equalv(v6, v205)) {       // only if the view's loops have
        set.cel(o0, 0);            // different numbers of cels:
    }                              // ego is turning,
    if (isset(f5)) {               // or has just entered the room
        set.cel(o0, 0);
    }
}
if (isset(f204)) {                 // only if ego.set_view gives such a
    reset(f204);                   // view (see below), or loops are played
    set.cel(o0, 0);
}
assignv(v203, v201);               // remember for the next cycle
assignv(v204, v202);
assignv(v205, v6);
```

- The interpreter also turns `ego` between the logics and the advance, and keeps its cel if the new loop has it. If the new loop is shorter, that can be its last cel, and the interpreter would advance to cel 0. `qvc` knows how many cels each loop has, so only a view of two or more loops whose lengths differ, among its first four, gets those two tests, and `ego.set_view` with such a view sets flag 204 after `set.view`, to start the walk again at the end of the cycle.
- If `ego` can also have views that differ in this, the tests are inside `if (equaln(v206, VIEW))` for each view with `walk_from = 1`.
- It is the last thing logic 0 does. A command's handler, which runs before it, may change `ego`'s view, and drawing or erasing an object in one redraws `ego` with the cel it has, which must not be cel 0 yet. It therefore comes just before the lines that remember `ego`'s position and direction, whose variables it uses until then, so it needs no variables of its own. Flag 204 is reserved only in a game where `ego.set_view` gives a view with `walk_from = 1`, or which plays loops and whose `ego` has such a view (see [Playing a loop once](#playing-a-loop-once)). There, every `ego.set_view`, in `on draw` too, resets it before anything else, so that a restart one view asked for is never applied to another given before the cycle ends.
- A game in which `ego` has no such view has none of this code, and compiles to the same bytes as before.
- `set.view` itself shows cel 0 if the new loop does not have `ego`'s cel, and drawing or erasing an object, or `show.pic`, can put that on the screen before the interpreter advances it, for as long as a message is open. So if `ego` is walking and shows cel 0 after `ego.set_view`, or on entering a room whose `on draw` chose the view, cel 1 is shown at once, if the loop has it, and flag 204 is set, so that the walk starts at cel 1:

```text
if (!isset(f202) && !equaln(v6, 0)) {
    current.cel(o0, v201);         // v203 in a command's handler
    if (equaln(v201, 0)) {
        last.cel(o0, v201);
        if (greatern(v201, 0)) {
            set.cel(o0, 1);
            set(f204);
        }
    }
}
```

This was run on interpreter 2.936 under DOSBox-X and on ScummVM 2026.1.0, with a test game, not part of the repository, whose cels each have a colour of their own, reading the colours from the screen about 80 times a second. The results were the same on both:

- With four loops of nine cels, `ego` walked `1 2 3 4 5 6 7 8 1 2 ...` in each direction for several rounds, and stood in cel 0 when stopped. Turning went on at the next cel.
- With loops of 6, 3, 5 and 4 cels, turning between them at different moments always started at cel 1, and cel 0 was never seen.
- `ego.set_view` while walking, among those views, one of two loops of three cels, one of a single cel, and one without `walk_from`, kept each view's own cycle. The view without it still walked through cel 0.
- Saving while walking, restoring and restarting: the restored `ego` walked on without cel 0, and after a restart it stood in cel 0.
- Walking from one room to another did not show cel 0, with the same view (checked on 2.936) or with a view with fewer cels from the room's `on draw`.
- A key handler that gave a walking `ego` another view, drew an object over it with `show` and then printed a message left `ego` in a step of its walk while the message was open, both for a view with loops of different lengths and for one too short for `ego`'s cel. Before cel 0 was kept back until the end of the cycle, both showed it standing there.
- A key handler that gave a walking `ego` a view with loops of different lengths and then one without `walk_from` left the second view's walk going on at the next cel, rather than starting again.
- Under DOSBox-X with `cycles=300`, about the speed of an XT, `ego` walked at 10 cycles a second both with and without `walk_from = 1`, in an empty room. It has not been run on physical hardware yet.

`cargo test` covers the same cases with a model of the interpreter's cycling, for turns and view changes at every cel.

### Placing ego

`ego` is moved to its starting position, `x` and `y`, only at the start of a game: flag 201 is set for the first room's entry and reset once `ego` has been placed. On later entries, `new.room` places it (see [Moving between rooms](#moving-between-rooms)).

On AGI, `x` is the column of `ego`'s left edge and `y` the row of its bottom edge, on the 160 × 168 picture. When the interpreter draws an object that cannot be where it is, it moves it (`FindPosn` and `GoodPos` in Sierra's `FINDPOSN.C`). It steps along a square spiral, one pixel left, one down, two right, two up, three left and so on, and stops at the first acceptable position, which is near the original one but not always the nearest. So that `ego` appears where the source says, the starting position must be one the interpreter accepts as it stands, checked against cel 0 of loop 0 of `ego`'s view, the cel it is first drawn with, and of each view an `ego.set_view` in the starting room's `on draw` can give it, as `on draw` runs before `ego` is placed (see [Changing ego's view](#changing-egos-view)). Every such `set_view` counts, even one that can never run, and views given anywhere else are not checked, as `ego` has left its starting position by then:

- the cel lies entirely on the picture: `x` is at most 160 minus the cel's width, and `y` is at least the cel's height minus 1 and at most 167;
- `y` is below the horizon, which is at row 36 when a room starts: `y` is at least 37.

Either error points at the coordinate's literal and gives its valid range, for the first view it does not suit, with a note at the `set_view` that gives `ego` that view if it is not `ego`'s own. A literal too large for any integer type is out of range like any other. The picture's control lines are not checked; if `ego` starts on one that blocks it, the interpreter moves it.

An `ego` without a view may still have a starting position. Nothing is drawn, and what an invisible, positioned `ego` means at run time is left open, but the position must still be on the picture: `x` from 0 to 159 and `y` from 0 to 167. The cel and horizon checks need a view, and are skipped if `ego`'s view is invalid, as that is reported on its own.

`qvc` validates each view once. Lowering uses the first cel's size found while validating it, and does not read an invalid view.

### Changing ego's view

`ego.set_view(VIEW);` (see [Changing ego's view](DESIGN.md#changing-egos-view)) gives `ego` another view as the game runs. In a game that uses it, `v206` holds the number of `ego`'s view. Only such a game reserves `v206`, so it has 217 variables for its bindings, and any other game 218 (see [Bindings](#bindings)). The main logic sets it to `ego`'s own view when the game starts, as it does after a restart, before the starting room's logic runs, and every room loads and sets the view it numbers when it is entered, with `load.view.v(v206)` and `set.view.v(o0, v206)`. A game without `set_view` uses `ego`'s view number directly, as before. Outside `on draw`, the statement shows the view at once:

```text
assignn(v206, VIEW);
load.view(VIEW);
set.view(o0, VIEW);
```

In `on draw`, which runs before `ego` is set up for the room, it only assigns `v206`, so `ego` enters with the view chosen last and the room being left is not changed. Like every variable, `v206` is saved with the game. Restoring reloads the views the saved script buffer loaded and gives each object the view it had (`RESTORE.C`), so `ego` keeps its view.

The interpreter does the rest (`SetView` and `SetCel` in Sierra's `VIEW.C`). It draws the new view when it next updates the objects on the screen, at the end of the cycle, so a message printed after `set_view` in the same handler appears over `ego` still drawn with its old view, which changes once the message is dismissed; both the stock interpreter and ScummVM do this. `ego` keeps its position. It keeps its loop if the new view has it, and otherwise shows loop 0, and keeps its cel if that loop has it, and otherwise shows cel 0. A standing `ego` already shows cel 0, which the code above sets every cycle it does not move, so it stands in cel 0 of its loop in the new view. A cel that would cross the right or top edge of the screen moves `ego` back inside at once. Other places a cel cannot be, on a control line `ego` may not cross or overlapping an object it may not, are found by `MoveObjs` (`MOVEOBJS.C`), which tests `ego` at each of its move steps whether or not it is moving, and moves it with `FindPosn` as described above.

`load.view` adds a script buffer entry only for a view the room has not loaded yet, so `ego` can be given views any number of times. Each room counts the views `ego` may be given while the player is in it, each once with the room's other views: those named by `set_view` in its `on draw` and `on enter`, in the `on enter` and `on exit` of the areas it is in, and in every object's handlers for commands, which run in any room. The view `ego` enters with may be any view it can have, so it is one more entry, unless every view `ego` can have is already counted. A room that may record more than 50 entries, without changing its picture, is reported as loading too many views.

[The gull's feather](examples/the-gulls-feather/README.md) is a runnable example.

### Suspending control, position and facing

`with ego.suspend_control { ... }` (see [Scripted reactions](DESIGN.md#scripted-reactions)) sets `f205`, takes control and stops `ego`, runs its statements, and gives control back:

```text
set(f205);
program.control();
assignn(v6, 0);
(the block's statements)
reset(f205);
player.control();
```

`ego.has_control()` is `!isset(f205)`. `program.control` only stops the arrow keys from changing `v6`, so other objects go on moving and cycling, and shortcuts and typed commands still work. In a game that uses either, logic 0 runs this before the room's logic:

```text
if (isset(f5)) {                   // a new room: new.room has given
    reset(f205);                   // the player control
}
if (isset(f205)) {
    program.control();
    assignn(v6, 0);
}
```

- The second test matters only when a hold outlasts its block, which needs a scripted walk or a play (see [Scripted walks](#scripted-walks) and [Playing a loop once](#playing-a-loop-once)). Then a restore cannot let an arrow key move `ego`.
- A block can end in a room change: `ego.move_to` in it runs `new.room`, and its last two instructions never run. So the hold is cleared in the new room, and before the second test, which would otherwise take control from the player for good.
- The `on exit` handlers such a move runs may have blocks of their own, which must not end the outer hold. In a room's logic `qvc` knows this, and generates only their statements. For a move in an object's handler for a command, which reaches the room's logic through `v209`, it does not, so there the block records first whether `f205` was set, and ends the hold only if it was not.

`ego.x()` and `ego.y()` use `get.posn`. In `on draw` and areas' initializers, `new.room` has already moved an `ego` that walked in to the edge it enters at, so `get.posn` is right for that too, but a starting position and one given to `ego.move_to` are set later, so the code also tests `f201` in the starting room, and `f203` in a game that reserves it. Global initializers use the starting position itself.

`ego.is_facing(DIRECTION)` tests `v210`, which holds 1, 3, 5 or 7 for `north`, `east`, `south` or `west`, as `v6` does. It is set to 3 when a game starts, as loop 0 faces right, and in a game that asks, logic 0 updates it from `v6` just before the room's logic, after the code above: 1 and 5 as they are, 2 to 4 as 3, and 6 to 8 as 7, as the interpreter chooses among four loops.

`f205` is reserved only in a game that uses `with ego.suspend_control` or `ego.has_control()`, and `v210` only in one that uses `ego.is_facing` or plays loops.

**Checked** on interpreter 2.936 in DOSBox-X and on ScummVM 2026.1.0, with a game that shows these values: a block stopped a walking `ego` and `ego` stayed where it was until steered again, also when an arrow key was held down from before the block; `has_control()` was false in a block and true after it, in a shortcut and in `on take`, and after a move to another room from a block; the player could then steer `ego`; `is_facing` followed walks in the four directions and one diagonal; the positions in `on draw` were right after a move with a position and after walking through an exit; and another object went on cycling. Saving, restoring and restarting were checked only in the compiler's tests.

### Scripted walks

`ego.walk(DIRECTION, DISTANCE, STEP)` (see [Scripted reactions](DESIGN.md#scripted-reactions)) does not use `move.obj`, for the reasons the design gives. Logic 0 steers `ego` with `v6`, under program control (see `src/agi/walk.rs`). For 8 pixels west, 2 at a time:

```text
assignn(v213, 8);                  // the distance left
assignv(v214, v213);               // the least that has been left
assignn(v211, 7);                  // the direction
assignn(v212, 2);                  // the step
assignn(v217, 0);                  // the setbacks
get.posn(o0, v215, v216);          // along the walk and across it
muln(v215, 255);                   // west and north: 255 - x, or 255 - y,
addn(v215, 255);                   // which grows as ego walks forward
reset(f209);                       // not stalled
reset(f208);                       // not blocked
reset(f207);                       // no walk has ended
set(f206);                         // a walk is under way
program.control();
step.size(o0, v212);
fix.loop(o0);
assignn(v6, 0);
if (!lessv(v213, v212)) {
    assignn(v6, 7);
}
```

In an object's handlers for commands, which run after logic 0 has found `ego` standing and stopped its cels, the last block also resets `f202` and runs `start.cycling(o0)`.

The interpreter moves `ego` after the logics have run. In each later cycle, before the room's logic, logic 0 does this while `f206` is set:

1. It compares `ego`'s position with the last. Forward movement is taken from `v213`, down to 0, and backward movement added, up to 255. A move back or aside adds 1 to `v217`, and getting nearer than `v214` sets it to 0. `f209` is set when `ego` has not moved. If it was already set, `ego` is stuck, and `v217` becomes 8. A cycle in which [a play](#playing-a-loop-once) ended, when `f213` is set, changes neither.
2. If `v2` is set, the walk is blocked, and `v2` is cleared, so that the room's exits are not taken. Otherwise, if `v213` is less than `v212`, the target is reached. Otherwise, if `v217` is 8 or more, the walk is blocked.
3. If the walk has ended, it sets `f207`, and `f208` if it was blocked, and ends it: it resets `f206`, sets `v6` to 0 and the step size to 1, runs `release.loop`, and runs `player.control` unless `f205` is set. Otherwise it runs `program.control` and sets `v6` to the direction again.

While a walk is under way, logic 0 neither updates `v210` nor chooses a loop for [views with five or more](#views-with-five-or-more-loops). In the first cycle in a room, it resets `f206` and `f207`, and stops `ego` if a walk was under way.

If `f207` is set, each room's logic runs the `on walk_end` handlers, outer areas first, after its exits and before its shortcuts. Every handler after the first tests `f207` again, as `walk` and `stop` reset it. Then `f207` is reset. This is there even in a room without handlers, so that no event is left for later.

A game that uses `with ego.suspend_control` ends its hold only when nothing is left to wait for:

```text
if (isset(f205) && !isset(f206) && !isset(f207)) {
    reset(f205);
    player.control();
}
```

This follows each `with` block, each handler that has an `ego.stop()`, and the `on walk_end` handlers, but is not in those handlers themselves, nor in an `on exit` that runs because a block moved `ego`. A block in any other handler records first whether `f205` was set, in a flag of its own, and if so it has joined a hold that is not its to end: if it stops the walk, the hold lasts until its handler ends. A block stops `ego` only if no walk is under way. `ego.has_control()` is `!isset(f205) && !isset(f206)`, and `ego.walk_blocked()` is `isset(f208)`.

`v211` to `v217` and `f206` to `f209` are reserved, and all of this code generated, only in a game that uses `ego.walk`, `ego.walk_blocked` or `on walk_end`. In any other, `ego.stop()` has no walk to end, and generates nothing for one.

**Checked** on interpreter 2.936 in DOSBox-X and on ScummVM 2026.1.0, with [a test game](research/agi-scripted-motion/README.md#scripted-walks) that both showed the same results for:

- walks to exactly an edge, past each edge and the horizon with exits there, against a block line, of no distance, and of a distance that is not a multiple of the step; and one whose cels push `ego` back from the right edge;
- walks chained by `on walk_end` under one hold, a walk started by `drop`, one stopped by a shortcut, and one left by `ego.move_to`;
- the right arrow key held down from a walk's start until after its end, which neither moved `ego` nor changed where it stopped;
- a walk saved half way, and restored after a restart, which went on to the same place.

Another object went on cycling. In a second game, not part of the repository, `set_view` moved `ego` back from about x 130 to 120 during a walk to 150, by giving it a view 40 pixels wide: with its old view given back at once it still reached 150, and with the wide view it was blocked at 120. No other object ever blocks a walk: `qvc` gives every object it draws `ignore.objs` (see [Objects](#objects)), so `ego` walks through them.

### Playing a loop once

`ego.play(LOOP, TIME)` (see [Scripted reactions](DESIGN.md#scripted-reactions)) uses the interpreter's `end.of.loop` (see `src/agi/play.rs`). For loop 4, with each cel shown for 3 cycles:

```text
if (!isset(f210)) {
    current.loop(o0, v218);        // the loop shown before
}
set(f210);                         // the loop is locked
set(f211);                         // a play is under way
reset(f212);                       // no play has ended
reset(f204);                       // only if the game uses it
reset(f214);                       // only in a game with slow plays:
assignn(v219, 1);                  // one cycle, for now
cycle.time(o0, v219);
assignn(v219, 3);                  // only for a TIME above 1
set(f214);
fix.loop(o0);
set.loop(o0, 4);
set.cel(o0, 0);
end.of.loop(o0, f213);
```

- `end.of.loop` keeps cel 0 at the first advance, or it would never be drawn. With a cycle time of 3 from the start, cel 0 would be kept for that advance and then for 3 cycles more. So a play starts with a time of 1, and if `f214` is set, logic 0 resets it in the next cycle and runs `cycle.time(o0, v219)`. Then every cel but the last is shown for exactly `TIME` cycles. `end.of.loop` comes last because `set.cel` would make it advance at once.
- If some view `ego` can have lacks the loop, a flag is first worked out from `v206`, and if it is not set the game prints `Questive runtime error: ego's view has no loop 4.` and quits. `ego.has_loop(LOOP)` is the same test, and is true at once if every view has the loop. Using `v206` instead of `number.of.loops` makes it right in `on draw` too, before `ego` has its view. A loop no view has is a compilation error, even in code that never runs.

The interpreter sets `f213` when it shows the last cel. It then stops cycling `ego` and, in that cycle, does not move it. In the next one, before the room's logic, logic 0 finds `f213` set, resets it and `f211`, and sets `f212`. If `ego` was walking, it also sets `v205` to 255, which is no direction: `ego` has not moved, but is not standing, and a loop released in this cycle must go on walking.

If `f212` is set, each room's logic runs the `on play_end` handlers just as it runs those of `on walk_end`, and after them.

**While `f210` is set,** logic 0 works out whether `ego` is still, and remembers its position and direction, as always. But it neither stops nor starts its cels, nor sets its cel, nor chooses its loop: each of those blocks also tests `f210`. The end of a walk runs `release.loop` only if `f210` is not set.

**`ego.stop()`** resets `f212` and, if `f211` is set, resets that too and runs `stop.cycling(o0)`. A cel that never advances never sets `f213`.

**`ego.release_loop()`** does this, and so does `ego.set_view` outside `on draw`, before anything else:

```text
if (isset(f210)) {
    reset(f210);
    reset(f211);
    reset(f214);                   // only in a game with slow plays
    assignn(v219, 1);
    cycle.time(o0, v219);
    normal.cycle(o0);
    number.of.loops(o0, v202);     // v204 in a command's handler
    assignn(v201, 0);              // v203 there
    if (greatern(v202, 1) && equaln(v210, 7)) {
        assignn(v201, 1);
    }
    if (greatern(v202, 3) && equaln(v210, 5)) {
        assignn(v201, 2);
    }
    if (greatern(v202, 3) && equaln(v210, 1)) {
        assignn(v201, 3);
    }
    if (greatern(v202, 1) && !greatern(v202, 3) && !equaln(v210, 3) && !equaln(v210, 7)) {
        assignv(v201, v218);
    }
    set.loop.v(o0, v201);
    set.cel(o0, 0);
    if (!isset(f206)) {            // no scripted walk is under way
        release.loop(o0);
    }
    if (!equaln(v6, 0) && !equalv(v6, v205)) {
        reset(f202);               // ego is about to walk
    }
    if (isset(f202)) {             // ego is standing
        stop.cycling(o0);
    }
    if (equaln(v6, 0)) {
        stop.cycling(o0);
    }
}
```

- For a view with `walk_from = 1`, it also shows cel 1 at once if `ego` is walking, as `ego.set_view` does (see [Keeping the standing cel out of the walk](#keeping-the-standing-cel-out-of-the-walk)).
- In a room's logic, `f202` is still the last cycle's. If the player or `ego.walk` has just given `ego` another direction, it is about to walk, so `f202` is reset first, and a message or a redraw in the same handler shows it walking.
- The time between cels is set back to 1 only here and by the next play. After a play has finished or been stopped, no cel advances until one of the two.
- A command's handler runs after logic 0 has found whether `ego` is still, so in a game that plays loops, logic 0 remembers `ego`'s position and direction last, after the commands, which may use those variables.

A hold ends only when `f211` and `f212` are not set either, and first releases the loop, before `player.control()`. In a game that plays loops, the test also follows each handler that has an `ego.release_loop()` or an `ego.set_view`, which can end a play. Leaving a room releases the loop after the areas' `on exit` handlers have run, because the interpreter keeps the loop's number from room to room, and logic 0 resets `f212` in the new room.

`v218`, `f210` to `f213`, and the facing, `v210`, are reserved, and all of this code generated, only in a game that uses `ego.play` or `on play_end`. `v219` and `f214` are reserved only if some `TIME` is not written as 1. `ego.release_loop()` alone generates nothing, as no loop can be locked. Games without plays compile to the same bytes as before.

**Checked** on interpreter 2.936 in DOSBox-X and on ScummVM 2026.1.0, with [a test game](research/agi-scripted-motion/README.md#one-shot-animations) that both showed the same results for:

- the length of a play, timed by a walk of one pixel a cycle beside it: 3, 6 and 21 cycles for four cels with a `TIME` of 1, 2 and 7, and 1 and 5 cycles for one cel with a `TIME` of 1 and 5;
- plays that end before, after and in the same cycle as a walk under one hold, one that ends while a walk is stopped by a block line, and plays chained by `on play_end`: the last cel stayed until the hold ended, and `ego` then stood in its walking loop;
- the last cel of a play kept while the player walked and turned `ego`, and the walk after its release, a play stopped by a shortcut, a view given by `drop`, and then the error for a loop that view lacks;
- a room change during a held play, after which `ego` stood and walked as usual, with no event;
- a play saved while `ego` was held still, and restored after a restart with an arrow key held down before and after, and another saved and restored without ever letting go of the key: `ego` did not move or turn, and `is_facing` did not change, until the play had ended.

Another object went on cycling in all of these.

[The squall](examples/the-squall/README.md) is a runnable example. Both interpreters showed the same results for a gust while standing and while walking, facing each way, for F4 pressed again and an arrow key held during one, against the rock, and against the cove's left edge, whose exit was not taken.

### Scripted reactions together

[Another test game](research/agi-scripted-motion/README.md#combined-reactions) runs the three sections above together. On interpreter 2.936 in DOSBox-X and on ScummVM 2026.1.0, every report was the expected one:

- a walk and a play that end in the same cycle, with handlers for both in an area and its room, when the first handler does nothing, walks, plays, stops, releases the loop, changes the view, has an empty block or leaves the room: only the handlers [the design](DESIGN.md#scripted-reactions) names ran, in its order, and none had control;
- a block that joins a hold, one that begins during a walk with only its own hold and outlasts it, a change of view and a replaced walk in the middle of a reaction, a view without `walk_from`, and an edge with an exit;
- in views of one to six loops, the loop shown after a play and a release, facing each way;
- a walk and a play saved together and restored in a new session of the interpreter, which ended in the same place;
- a restart, a typed `drop` whose handler stops the reaction, and a room change inside the block that starts it, after each of which the player had control and no event was left over.

**Cost.** [`measure.py`](research/agi-scripted-motion/measure.py) compares a room with three other objects, in which a six-loop `ego` walks all the time, with the same room and a reaction on F4 like the design's example. This is interpreter 2.936 in DOSBox-X, at `cycles=300`, about the speed of an XT, with no delay between cycles. Two runs gave the same counts:

| Game | Logic 0 | Room's logic | Memory in use | Cycles in 20 seconds | Per second | Slower by |
|---|---|---|---|---|---|---|
| No scripted reactions | 239 bytes | 136 bytes | 4,894 bytes | 470 | 23.5 | |
| With one, never used | 672 | 970 | 6,161 | 425 | 21.3 | 9.6% |
| Scripted walks all the time | 672 | 1,155 | 6,346 | 403 | 20.2 | 14.3% |
| The same, and plays all the time | 672 | 1,239 | 6,430 | 399 | 20.0 | 15.1% |

- The memory is what `show.mem` reports as `now`, of a heap of 57,728 bytes. It includes the 75 bytes of code that count the cycles, and the sizes do not. That code makes the same tests in every game, so it slows all four alike, and makes the percentages slightly smaller than they would be without it.
- Most of the cost comes from having the feature: about 4.5 milliseconds in each cycle, which logic 0 and the room's logic spend on finding that there is nothing to do. A reaction adds about 3 more. A cycle at normal speed takes 100, and all of these need about 50 or less, so none of them slows this small game down.
- A game reserves up to 10 variables, `v210` to `v219`, and 10 flags, `f205` to `f214`, for reactions.
- A game without scripted reactions pays nothing. Every example and tutorial game without them compiles to the same bytes as before #177.
- An emulator's cycle count is not a measurement of a real XT. Nothing here has been run on physical hardware.

### Patrols

`OBJECT.walk_to(X, Y, STEP)` (see [the design](DESIGN.md#patrols)) uses `move.obj.v`, which moves the object and tells when it has arrived. Each object that walks has six variables and six flags of its own, taken from those for bindings (see [Bindings](#bindings)): the target `vX` and `vY`, `vSTEP`, the distance `vLEFT`, the least it has been, `vNEAREST`, and `vBACK`, how often it has been moved back; and `fWALK`, `fARRIVED`, `fENDED`, `fBLOCKED`, `fSTALLED` and `fSHOWN`. It has one more variable, `vFACING`, if the game asks for its facing. A statement generates:

```text
assignn(vX, 120); assignn(vY, 140); assignn(vSTEP, 2);
reset(fARRIVED); reset(fENDED); reset(fBLOCKED);
set(fWALK);
assignn(vLEFT, 255); assignn(vNEAREST, 255); assignn(vBACK, 0);
reset(fSTALLED);
if (isset(fSHOWN)) {
    move.obj.v(oN, vX, vY, vSTEP, fARRIVED);
    get.dir(oN, v201);             // only if the game asks for its facing,
    ...                            // or its view has five or more loops
}
if (!isset(fSHOWN)) {              // found blocked in the next cycle
    assignn(vBACK, 8);
    assignn(vNEAREST, 0);
}
```

- `get.dir` gives the way of the first step at once, even if a control line then prevents it, and 0 if there is nowhere to go. For each of the four ways, `vFACING` is set, and `set.loop` turns a view of five or more loops, which not every interpreter does.
- `show` sets `fSHOWN` after its `draw`. If `fWALK` is set and `vBACK` is less than 8, it also forgets how near the object has come and runs `move.obj.v` again.
- `stop` resets `fENDED`, and if `fWALK` is set, resets it and runs `stop.motion`.

In each cycle, before the room's logic and after `ego`'s [scripted walks](#scripted-walks), logic 0 does this for each object whose `fWALK` is set:

1. If `fARRIVED` is set, the walk has ended.
2. Otherwise it works out the greater of the distances to the target along x and along y. If that is the same as `vLEFT`, it sets `vBACK` to 8 if `fSTALLED` is set, and sets `fSTALLED`. If it is greater, it adds 1 to `vBACK`. If it is less than `vNEAREST`, `vBACK` is 0 again. If `vBACK` is then 8 or more, the walk is blocked: it sets `fBLOCKED` and runs `stop.motion`.
3. If the walk has ended, it sets `fENDED` and resets `fWALK`. If not, it reads `get.dir` again.

In the first cycle in a room, it first resets `fWALK`, `fENDED` and `fSHOWN` of every object that walks, and sets `vFACING` to 3, right. The room's set-up runs `set.loop(oN, 0)` for each, before `set.cel`. If the game asks for an object's `x()` or `y()`, it also runs `position(oN, 0, 0)`, even if the object never walks.

The room's logic runs the `on walk_end` handlers of objects in declaration order, after both of `ego`'s events and the end of a hold, and before the shortcuts. Every handler of an object after its first tests `fENDED` again.

**Checked** on interpreter 2.936 in DOSBox-X and on ScummVM 2026.1.0, with [a test game](research/agi-scripted-motion/README.md#patrols). Every report was the expected one on both:

- walks with steps of 1, 2, 3 and 5, some with targets that are not a multiple of the step away, along both axes at once, to the left and right edges, above the horizon, and to where the object already was;
- walks that a block line stopped on the way, and at the start with the object facing the other way; one with cels 5, 12 and 8 pixels wide, which the line moved about until it was found blocked, and which then walked back; and one with those cels to the right edge;
- an object that is not shown, with a target less than a step away, one shown elsewhere on its way, and one stopped;
- walks of two objects that end before, with and after a held walk of `ego`: the handlers ran in the order above, and only those after the hold had control;
- views of one, two, three, four and six loops, going right, left, down and up;
- leaving the room on the way and coming back, a walk saved and restored in a new session of the interpreter, and a restart.

[The squall](examples/the-squall/README.md)'s gull is a runnable example. On both interpreters it turned at each end of its patrol, flew on while a gust had `ego`, started again in each room, and went on after a game saved during its flight was restored.

`cargo test` checks these and more in its model of the interpreter, such as fifteen objects walking at once.

**Cost.** [`measure.py`](research/agi-scripted-motion/measure.py) also measures the first game of [Scripted reactions together](#scripted-reactions-together) with one of its three other objects walking to and fro, in the same way. Each was run once:

| Game | Logic 0 | Room's logic | Memory in use | Cycles in 20 seconds | Per second | Slower by |
|---|---|---|---|---|---|---|
| No patrol | 239 bytes | 136 bytes | 4,962 bytes | 470 | 23.5 | |
| One, in a view of one loop | 461 | 536 | 5,584 | 410 | 20.5 | 12.8% |
| One, in a view of six loops | 473 | 584 | 5,919 | 404 | 20.2 | 14.0% |

Both ask for the object's facing. That is about 6 to 7 milliseconds more in each cycle, of the 100 a cycle takes at normal speed. A game without `walk_to`, or anything else about walks of objects, compiles to the same bytes as before #197. Nothing here has been run on physical hardware.

### Contact

`on touch(OBJECT)` (see [the design](DESIGN.md#contact)) is worked out in the logic of each room that has a handler for the object, its own or an area's, and may show the object. Each object with such a handler anywhere in the game has a variable, `vWAIT`, and a flag, `fBEGUN`, taken from those for bindings after those of [objects that walk](#patrols) (see [Bindings](#bindings)). For `ego` 7 pixels wide and an object 16 wide, both in views whose cels are all as wide as the first, the room's logic has this after its entry code and exits, and before every handler:

```text
reset(fBEGUN);
distance(o0, oN, vF);
if (vF < 23) {                     // 255 if the object is not drawn
    get.posn(o0, vA, vB);
    get.posn(oN, vC, vD);
    assignv(vE, vC); addn(vE, 16); // just past the object
    assignv(vF, vA); addn(vF, 7);  // just past ego
    if (vE > vA && vF > vC) {
        assignv(vE, vD); addn(vE, 5);
        assignv(vF, vB); addn(vF, 5);
        if (vE > vB && vF > vD) {
            if (vWAIT == 0) { set(fBEGUN); }
            assignn(vWAIT, 11);
        }
    }
}
if (vWAIT > 0) { subn(vWAIT, 1); }
```

- `vA` to `vF` are temporary variables, which the handlers use again.
- `vWAIT` is 10 after each cycle in which the two touch, and so 0 again after 10 in which they do not. The entry code sets it to 0 at its end, so whatever touches on entry begins to.
- **The bound for `distance`** is one more than the most it can be when the two touch: less than the width of the one on the left, plus half the widest cel of the other, whichever of them is on the left, plus 4 rows.
- **The widths** are those of the first cel of loop 0. If `ego` can have views of different widths, each `addn(vF, WIDTH)` is made only if `v206` holds that view (see [Changing ego's view](#changing-egos-view)).
- **A body more than 96 pixels wide** could make the sum pass 255. Then `vE` or `vF` is set to 255 instead, which is past every column.

The code for every object comes first, so all of them are settled before a handler can move one. The handlers follow those of `on walk_end(OBJECT)`, objects in declaration order, and come before the shortcuts. All the handlers of one object run if `fBEGUN` is set, outer areas first. Only `new.room` stops them.

**Checked** on interpreter 2.936 in DOSBox-X and on ScummVM 2026.1.0, with [a test game](research/agi-scripted-motion/README.md#contact-in-questive). Every report was the expected one on both:

- objects 16 wide beside `ego`, 7 wide, on the left and on the right, overlapping by one pixel and just not, in front and behind at 4 rows and at 5, and with cels 25 and 9 wide shown in turn;
- the same while `ego` played a loop 10 wide, and with a view 20 wide given by `ego.set_view`, taken back and given again;
- an object slower than, as fast as and faster than the knockback, which hit `ego` once each time it passed, and one whose left edge is left of `ego`'s and its middle right of it, which pushed `ego` left;
- objects that were apart for 9 cycles, which did not touch again, and for 10, which did;
- two objects touched in the moment in which `ego`'s walk ended, when the first handler had control again, and in the middle of a walk, when neither had;
- an object overlapping `ego` by one pixel which `on enter` sends away at once, on a first and a second visit;
- an object that is not shown; a game saved while touching and restored in a new process; and a restart.

[The crab](examples/the-crab/README.md) is a runnable example. On both interpreters it knocked the sailor right as it came from the left and left on its way back, once each time it passed, standing and with an arrow key held. It passed just in front of him and just behind him without touching him, and hit him after a game saved before that was restored in a new process.

`cargo test` checks these and more in its model of the interpreter, such as bodies from 1 to 160 pixels wide at places all over the screen.

**Cost.** [`measure.py`](research/agi-scripted-motion/measure.py) also measures the game with one patrol above with `on touch`, and with `ego` standing still, 90 pixels wide, beside the patrol, so that the two always touch. Drawing the wide `ego` makes these last two games slow. Each was run once:

| Game | Room's logic | Memory in use | Cycles in 20 seconds | More in each cycle |
|---|---|---|---|---|
| One patrol | 536 bytes | 5,584 bytes | 410 | |
| With `on touch`, far away | 634 | 5,682 | 400 | 1.2 ms |
| A wide `ego` beside it | 536 | 7,184 | 136 | |
| With `on touch`, always touching | 634 | 7,282 | 132 | about 4.5 ms |

One cycle more or less in the last two is about 1 millisecond. A room without a handler for contact, and logic 0, have no code for it. A game without `on touch` compiles to the same bytes as before #202. Nothing here has been run on physical hardware.

## Objects

An unmanaged object (see [Decorative animated objects](DESIGN.md#decorative-animated-objects)) is an animated object of its own, and so is a managed object with a `view` (see [Placed objects](#placed-objects)). They are numbered together from 1, after `ego`, in the order of their first declarations. The generated `OBJECT` file gives the interpreter 16 animated objects, so a 16th such object is an error. A managed object without a view takes no number, and a game without managed views numbers its unmanaged objects as before M8. Each view used by `ego` or another object is numbered from 0 in declaration order.

A room logic sets up every object its code may show, right after drawing the picture and `ego` and before any handler runs. That includes the `on enter` of each area the room is in and the `on exit` of each area one of its exits leaves (see [Areas](#areas)), whose code is part of the room's logic:

```text
animate.obj(oN);
load.view(VIEW);
set.view(oN, VIEW);
set.cel(oN, PHASE);        // N modulo the number of cels in loop 0
ignore.objs(oN);
ignore.horizon(oN);
```

`OBJECT.show(X, Y)` is then `erase(oN); position(oN, X, Y); draw(oN);`. `position` needs the object not to be drawn. `erase` does nothing if it is not drawn, and `draw` does nothing if it already is (`Erase` and `DrawObj` in Sierra's `DRAW.C`), so the same three commands show an object the first time and move it after that. Neither changes the object's cel. Setting the phase once on entry, rather than in `show`, is what lets a repeated `show` keep it, since AGI logic cannot test whether an object is drawn. An object is only set up if the handler's code can show it: one shown only in a branch that can never run is not.

`animate.obj` gives the object normal cycling, through the cels of its loop, every interpreter cycle. It does nothing for an object that is already animated, and otherwise resets the object's control bits (`AnimateObj` in `ANIMATE.C`), so the other settings come after it. `set.view` keeps the object's loop and cel when they are valid for the new view (`SetView` and `_SetLoop` in `VIEW.C`), and an object other than `ego` never moves, so its loop stays 0.

- An object with `ignore.objs` neither collides with other objects nor stops them (`Collide` in `COLLIDE.C`), so `ego` walks through it.
- Without `ignore.horizon`, `FindPosn` (in `FINDPOSN.C`) moves an object below the horizon when it is drawn. With it, an object can be in the sky.
- An object's priority comes from the band its bottom row is in, as for `ego`, so `ego` passes in front of an object it is lower on the screen than, and behind one it is higher than.
- Only the object's bottom row is checked against the picture's control lines (`CanBHere` in `CMOBJSBR.ASM`). A priority 0 block line, which the tutorial's pictures use, stops every object whose priority is not 15. `ignore.blocks` only affects priority 1 lines, so it is not used. An object whose bottom row touches a block line is moved to a nearby position when it is drawn, along the spiral described in [Ego](#ego). `qvc` does not check positions against the picture.
- `qvc` checks that the object is on the screen at its position whatever cel of loop 0 it shows: `X` is at most 160 minus the width of the widest cel, and `Y` is at least the height of the tallest cel minus 1 and at most 167.
- Objects never set the variable that records `ego` reaching an edge, so they never take exits.

`new.room` unanimates and erases every object, so each entry starts with none shown. Saving records the object table and the script buffer, and restoring reads them back, reloads the views the script lists and redraws the objects that were drawn, without running any logic. A restored scene shows the same objects, still cycling. The script buffer holds 50 entries by default, and `load.view` adds one only the first time a view is loaded in a room.

Views are loaded eagerly. Every view of an object the room's `on enter` may show is loaded on entry, even if the `show` is in a branch that does not run then, such as one for something already found, and it stays in memory until the room is left, when `NewRoom` frees everything loaded since logic 0 (`FreeAll` in `NEWROOM.C`). A room that may show many objects with different, large views therefore needs memory for all of them at once, however few it shows, and on a machine with little memory the interpreter can run out where loading only the views shown would not. The tutorial's views are small. Loading each view only when it is first shown would need the generated code to track which views are loaded, and is left as a possible optimization.

## Moving between rooms

The interpreter sets `v2` during the cycle in which `ego` walks into an edge of the screen: 1 for the top, 2 the right, 3 the bottom and 4 the left (`MoveObjs` in Sierra's `MOVEOBJS.C`). Walking up to the horizon counts as the top edge. `v2` is 0 in every other cycle. After its entry block, a room logic tests `v2` once for each of the room's exits, in declaration order, and calls `new.room` for the exit's room. `north` is the top edge, `east` the right, `south` the bottom and `west` the left. `new.room` ends the cycle, so at most one exit is taken. An exit to the room itself calls `new.room` for that room, so the room is entered again: its picture and `ego` are drawn, and `on enter` runs.

`new.room` itself puts `ego` at the opposite edge of the new room (`NewRoom` in Sierra's `NEWROOM.C`). Leaving by the top puts `ego` at `y` 167, by the right at `x` 0, by the bottom at `y` 37, just below the default horizon, and by the left at `x` 160 minus `ego`'s width. The other coordinate is unchanged. Flag 201 is not set after the start of the game, so the room logic leaves this position alone. If `ego` cannot stand there, for example on a block line, the interpreter moves it along the spiral described in [Ego](#ego) when it is drawn. `qvc` does not check arrival points against the picture. The interpreter considers only the row of `ego`'s feet, so `ego` can arrive inside an area that block lines enclose on every side but the edge, and can then only leave by that edge. At an edge without an exit, the interpreter simply stops `ego`.

The interpreter shows loop 0 of `ego`'s view whenever `ego` walks right. If the cels of that loop differ in width, `ego` may never reach the right edge. When a wider cel would cross it, `SetCel` (Sierra's `VIEW.C`) moves `ego` back inside and sets `REPOS`, so that `MoveObjs` does not move it that cycle and does not record an edge. On its own, the interpreter keeps moving `ego` back each time the loop cycles to the wider cel, and an `east` exit cannot be taken. The standing logic in logic 0 (see [Ego](#ego)) changes this in a way that depends on the order of the cels. When a cycle leaves `ego` where it was, the logic shows cel 0 and stops the cycling, and `ego` walks on with cel 0, which can take it to the edge. But if showing cel 0 moves `ego` back too, the logic sees it move and restarts the cycling, and `ego` can stay near the edge without reaching it. With cels 5, 12 and 8 pixels wide, in that order, `ego` reached the edge and took the exit; with 12, 5 and 8, it did not (see [Verification](#verification)). `qvc` warns at the first `east` exit whenever the widths differ, as cels of one width are the only arrangement known to be reliable. The other edges are not affected: `x` is the left edge of the cel and `y` its bottom row, so the left, top and bottom edges do not depend on the cel's size, and `set.view`, which keeps `ego`'s loop and cel on entry, would move `ego` back inside the right or top edge in the same way if its cel crossed one.

`new.room` does not clear the picture buffer, which holds the last room's picture with `ego` drawn into it. `NewRoom` forgets the background saved from under each object rather than restoring it (`obj->save = NULL`), so `ego` is left behind in the buffer where it stood. A room without a picture would show both, so `qvc` adds a picture of its own, drawn by every room without an imported one when any room has a picture, `ego` has a view, a room shows an object, even only in code that can never run, or a managed object with a view can be in a room. It fills the screen with black (`F0 00 F8 00 00 FF`: black, then a fill from the top-left corner of the screen, which `draw.pic` has just cleared to white) and leaves the priority screen empty. It is numbered after the imported pictures. A game with a picture in every room does not need it, and nor does a game with no pictures, no view for `ego`, no objects shown and no objects placed, as nothing is ever drawn.

## Areas

An area has no logic of its own. Its handlers and the initialization of its bindings are generated into the logic of every room that can run them, and its bindings are stored for the whole game (see [Bindings](#bindings)).

An area's rooms, including those of the areas nested in it, are numbered together, so their numbers are consecutive, from the area's first room to its last. The backend numbers rooms by walking the tree of areas: the rooms and areas declared directly in the game, or directly in an area, in the order of their first declarations, with each area's rooms numbered where the area first appears. A room's area comes from the merged declarations, not from its number, and an area reopened after other rooms, in the same file or another, still has consecutive rooms: in `area shore { room beach {} } room inn {} area shore { room cove {} }`, `beach` is 1, `cove` 2 and `inn` 3. When no area is reopened, this is declaration order. `new.room` sets `v1` to the number of the room being left before setting `v0` to the new one (`NewRoom` in Sierra's `NEWROOM.C`). At the start of a game and after a restart, which clears the variables, `v0` is 0, so the starting room sees `v1` 0, the number of logic 0 and of no room. On entry, a room enters each of its areas unless `v1` is one of the area's rooms, which means the player was already in it. As the [design](DESIGN.md#areas-and-runtime-lifetime) requires since M6.5, every newly entered area initializes its bindings before any of them runs its `on enter`, so the test is made twice for each area, outermost first each time:

```text
assignv(v32, v1);       // v32: the first free temporary
subn(v32, FIRST);       // the area's first room
if (greatern(v32, LAST - FIRST)) {
    ...                 // initialize the area's bindings
}
...                     // the same for each area further in
assignv(v32, v1);       // then again, outermost first
subn(v32, FIRST);
if (greatern(v32, LAST - FIRST)) {
    ...                 // the area's on enter
}
...
```

Arithmetic wraps modulo 256 (see [Integers](#integers)), so `v1 - FIRST` is greater than `LAST - FIRST` exactly when `v1` is outside the area's rooms, whether below or above them. This needs neither `||`, which the backend does not generate, nor any bookkeeping of the backend's own, so nothing extra is saved, restored or reset. The temporary is free again once the condition has been tested, so the area's code may reuse it. `v1` does not change while the room's logic runs, so both tests give the same answer. Each test is left out if it has nothing to run: an area whose bindings are all `let`s with known values has no first test, and one with no `on enter`, or one that generates no code, has no second. An area with neither is not tested at all and needs no temporary, so an area that only groups rooms costs nothing. After the areas, the room's bindings are initialized and its `on enter` runs, so each step sees what the steps before it did. A self-transition, or a transition between two rooms of the same areas, finds `v1` inside every range and enters none.

Which areas an exit leaves is known when the game is compiled: those its room is in and the exit's room is not. The exit's test of `v2` runs their `on exit` handlers, innermost first, before `new.room`, so they run while the old room is still on the screen, and their bindings, which are only ever assigned by code that can see them, still hold their values. Each exit has its own copy of the handlers it runs.

Because areas have no logic of their own, their code is duplicated. An area's `on enter`, and the initialization of its bindings, is in the logic of every room in the area, and in the areas nested in it. Its `on exit` is in the logic of every room in it with an exit leading out of it, once for each such exit. A large area handler therefore makes every one of those logics larger, and each logic can hold at most 64 KiB of code and 255 distinct messages; the area's messages count towards every one of them, though each logic stores a message only once, however many copies of the code print it. Exceeding either limit is an error at the room, or at the message that does not fit, as for a room's own code (see [Limits](#limits)). Moving area handlers into logics of their own, called with `call`, would avoid the duplication, and is left for when games need it. Restoring a saved game runs no logic of a room's entry or exits (see [Saving, restoring and restarting](#saving-restoring-and-restarting)), so it enters and leaves nothing, and the saved values of every area's bindings come back with the other variables and flags.

An area with no rooms is never entered: its handlers are not generated, and its bindings have no storage, though they are still checked, and any known values are still checked against the range.

A room or area reopened in several fragments (see [Open named declarations](DESIGN.md#open-named-declarations)) is one room or area to the backend. Its bindings, from every fragment, are initialized in declaration order, and the handlers of its fragments for one event run one after the other, in declaration order, where a single handler would. When there are several, each handler's body is a block of its own, so its local bindings give their slots back before the next handler runs.

## Leaving a game

Every game compiled for AGI can be left by pressing Alt+Z. The interpreter asks for confirmation ("Press ENTER to quit. Press ESC to keep playing." on 2.936), so a stray key press does not end the game. This is the AGI target's standard way out, like Sierra's own games, not a language feature: it needs no source code, and `quit()` still quits without asking. Logic 0 maps the key to a controller when a game is first started (see [Saving, restoring and restarting](#saving-restoring-and-restarting)) and tests it every cycle; while a message window is waiting for Enter, the key is not seen.

## Saving, restoring and restarting

Every game compiled for AGI can be saved with F5, restored with F7 and restarted with F9, as in Sierra's games, which bind the same keys with `set.key` (see [the design](DESIGN.md#saving-restoring-and-restarting)). Like Alt+Z, these need no source code. The interpreter provides the dialogs. On 2.936, saving asks for a directory, a slot and a description, and restoring for a directory and a slot; both then ask for confirmation. ScummVM shows its own save and load screens. Restarting asks for confirmation on both. Games do not yet set a game ID, so on 2.936 their saves are called `SG.1`, `SG.2` and so on (see #39).

What each command does, from Sierra's recovered source (`RESTGAME.C`, `RESTART.C`, `RESTORE.C`, `MAIN.C` and `NEWROOM.C`):

- Saving writes the variables, flags, animated objects, inventory and the script of resources loaded and pictures drawn since the last `new.room`, then carries on with the cycle.
- Restoring reads them back, reloads the resources and redraws the picture and objects from the script, sets the restore flag, `f12`, and runs logic 0 again from the start in the same cycle. It does not call `new.room`, so the new room flag, `f5`, is not set. `f200` was saved set, so the new game block does not run either. Neither the bindings' initialization nor `on enter` runs again, and every global and room binding keeps its saved value. A saved game never has `f5` set: `new.room` clears the controllers and the interpreter clears `f5` at the end of the same cycle, so no key can save during it.
- Restarting, once confirmed, clears the variables, flags and controllers, sets the restart flag, `f6`, and runs logic 0 again from the start. `f200` is clear, so the new game block initializes the global bindings and enters the starting room. Saved games are files, so they are kept.
- Restarting keeps the interpreter's key map (`ResetAll` in `INIT.C` does not clear it), and saving and restoring keep it too. The map has room for 40 or 50 mappings, and `set.key` does nothing once it is full. So the new game block maps the keys only when `f6` is clear: on the first start, and not again after a restart, when the mappings are still there. Mapping them on every restart, as games did before #109, added four duplicates each time. 2.936 and ScummVM 2026.1.0 were both checked to keep the mappings across a restart, and across a save, a restart and a restore (see [Keys](research/agi-inventory-input.md#keys)). Chapter 8, compiled this way and restarted twice, still opened the save, restore, restart and quit dialogs with F5, F7, F9 and Alt+Z on both.

## Message text

The written text of a message must be printable ASCII (U+0020 to U+007E), as the [design](DESIGN.md#source-encoding-and-text-repertoire) requires, and must not contain `%`. Other characters are source-located errors.

The interpreter's `print` treats `\` as an escape for the next character, so a backslash, written `\\` in a string literal, is stored as two backslashes.

An [interpolated](DESIGN.md#string-interpolation) binding whose value is known when the game is compiled is written into the message as text. Otherwise an integer is shown with the interpreter's `%vN`, which shows variable `N` in decimal. A boolean is a flag, which the interpreter cannot show, so before the `print` it is copied as `true` or `false` into one of the interpreter's strings, s1 to s11, with `set.string`, and shown with `%sN`. A boolean shown more than once in one message, through the same binding, uses one string; a message can show at most 11 different booleans whose values are not known, and more is a source-located error. s0 is left alone, and nothing else uses the strings yet. The interpreter reads every digit after `%vN` or `%sN` as part of `N`, and a `|` after `%vN` as the start of a width, so a digit or `|` that follows one is escaped with `\`. These sequences were tested on 2.936 and ScummVM, and a game using interpolation, compiled by `qvc`, showed what it should on 2.936; see [the investigation](research/agi-interpolation.md#compiled-interpolation).

`%` is rejected because interpreter 2.936 cannot display it reliably. This is a limitation of the target, not of the language; see [Percent signs on AGI 2](DESIGN.md#percent-signs-on-agi-2). It handles `%` substitutions such as `%v42`, where `\` escapes the `%`, and then formats the resulting text a second time, printf-style. The following game was generated through the library with messages bypassing the M1 checks, and run on 2.936 under DOSBox-X and in ScummVM 2026.1.0:

| Stored message | 2.936 displays | ScummVM displays |
|---|---|---|
| `A=%v42 (B)` | `A=0 (B)` | not tested |
| `C=%x (D)` | `C= (D)` | not tested |
| `E=100%` | `E=100F=backslash`, running into the next message | not tested |
| `F=back\slash` | `F=backslash` | not tested |
| `A=\%v42 (B)` | `A=%v42 (B)` | `A=%v42 (B)` |
| `C=\%x (D)` | `C=7373 (D)`, overflowing the window | `C=%x (D)` |
| `E=100\%` | `E=100%`, with a stray character beside the window | `E=100%` |
| `F=back\\slash` | `F=back\slash` | `F=back\slash` |
| `A=\%\%v42 (B)` | `A=%%v42 (B)` | not tested |
| `C=\%\%x (D)` | `C=%7373 (D)` | not tested |
| `G=\%\%d \%\%s \%\%\%\% (H)` | `G=%29555 % %%%% (H)` | not tested |
| `I=a%%b (J)` | `I=ab (J)` | not tested |

The window is sized from the text after the first stage, which is why `C=\%x (D)` overflows it. `%x` and `%d` print values from the interpreter's stack, `%s` a string, and other `%` sequences are displayed unchanged. No escape produces a literal `%` before a conversion letter, and a trailing `%` reads past the end of the message. Whether some `%` sequences are safe, for example a `%` followed by a space, has not been established, so all are rejected (#17). ScummVM displays every escaped message literally, so testing in ScummVM alone would have missed this.

A message may show at most 569 characters; a longer one is a source-located error. An integer whose value is not known counts as 3 characters, the most 255 takes, and a boolean as 5, for `false`. The interpreter formats a message into a buffer of 600 bytes, wrapping it at 30 characters a line, and stops only once it has more than 19 lines. A line without a space to wrap at takes a newline as well as its 30 characters, so text of more than 580 characters can be written past the end of the buffer before the interpreter finds it too long. In testing, a message of 642 characters without spaces stopped 2.936, while those of 570, 571 and 577 showed "Message too verbose" and the game went on. A window holds 19 lines of 30 characters, but the interpreter always starts a new line after one that fills the window, so a message whose last line is full takes a twentieth, empty line: 569 characters without spaces showed in 19 lines, and 570 did not. ScummVM shows longer messages in a taller window, including the one of 570 characters, so it is no guide to this limit. A message of 569 characters or fewer can still be too long for the window if wrapping leaves its lines short; that is not checked. The details are in [the investigation](research/agi-interpolation.md#the-formatters-buffer).

## Integers

Integers are the interpreter's unsigned 8-bit values, 0 to 255. Every compile-time-known value (see [the design](DESIGN.md#values-and-expressions)), such as a literal, a `let` binding or `200 + 100`, is checked against that range, at each step, and a known zero divisor is an error (see `src/fold.rs`). Arithmetic done while the game runs wraps modulo 256, as the interpreter's `addn`, `subn` and `mul.n` do: `255 + 1` is 0 and `0 - 1` is 255. `div.n` and `div.v` round down. AGI has no remainder command, so `A % B` is `A - A / B * B`.

## Bindings

Integer bindings are variables and boolean bindings are flags (see `src/agi/code.rs`). They are allocated in declaration order from v32 to v199 and v206 to v255, and f32 to f199 and f203 to f255. That leaves out what the interpreter uses (v0 to v26 and f0 to f16, with a margin up to 31) and the backend's own bookkeeping (v200 to v205 and f200 to f202, v206 in a game that changes `ego`'s view, see [Changing ego's view](#changing-egos-view), v210 and f205 in games that ask about `ego`'s facing or suspend control, see [Suspending control, position and facing](#suspending-control-position-and-facing), v211 to v217 and f206 to f209 in a game with scripted walks, see [Scripted walks](#scripted-walks), v210, v218, v219 and f210 to f214 in a game that plays loops, see [Playing a loop once](#playing-a-loop-once), v207, v208 and f203 in a game that moves `ego` to a position, and v209 in a game whose objects' handlers move `ego`, see [Moving ego to a room](#moving-ego-to-a-room)). The positions of managed objects with views come first, two variables for each (see [Placed objects](#placed-objects)), then the global bindings and the objects' own, together in declaration order, then every area's bindings, each area's after the last, in declaration order, except those of an area with no rooms, which is never entered. Area bindings keep their slots for the whole game. So every area's bindings count against the slots, together, even those of areas whose lifetimes never overlap, such as sibling areas, or areas in different parts of the game: the language gives them separate lifetimes, but the current allocator does not use that. Letting areas that are never active at the same time share slots is an optimization left for later. Only one room's bindings are live at a time, so every room's bindings start where the areas' end. A binding declared in a handler or a block, including an area's handler, takes the next free slot when its declaration's code is generated, after the room's bindings and the locals still live, or, in an object's handler, after the bindings of the room with the most (see [Object handlers](#object-handlers)), and gives it back at the end of its block, so sibling blocks reuse the same slots. A shadowed binding keeps its slot. Temporaries are allocated after the live locals. Saving and restoring cannot observe a local: a handler runs within one interpreter cycle, the save and restore keys are only handled between cycles, and each declaration initializes its binding every time it runs. A `let` binding with a known value has no storage: its uses are replaced by its value. A `let` whose value is worked out at run time, from a `var`, has storage like a `var`, which is set when it is initialized and never assigned again. An object's own `var` has storage only if something in the game refers to it, and its `let` never does, as its value is always known. An object's bindings are set with the global ones, in logic 0, when the game starts or restarts. If the slots run out, the first binding or expression that does not fit is an error.

[The two lamps](examples/the-two-lamps/README.md) was played on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0: each lamp kept a state of its own, other handlers read and changed it, restarting set the first values again, and restoring brought back the saved ones. The two gave the same responses.

Global bindings are initialized in logic 0, in the first cycle of a new game, before `new.room`. A restart clears the flags, including f200, so they are initialized again. A room's bindings are initialized when the new room flag is set, which includes entering the room from itself, after its picture and `ego` are shown and its newly entered areas' bindings are initialized and their `on enter` handlers have run, and before its own `on enter` runs (see [Areas](#areas)).

Expressions are worked out in temporary variables and flags, which follow the bindings of the logic they are in and are reused once a statement or a tested condition no longer needs them. A condition made only of comparisons and flag tests joined by `&&` is tested directly; others are evaluated into a flag first, with nested `if`s that skip the right operand of `&&` or `||` when the left one decides the result. An `if` with `else` records in a flag whether a branch has been taken, so that a long `else if` chain stays flat.

Before dividing by a variable, the code tests it for zero. If it is zero, the game prints `Questive runtime error: division by zero.` and quits with `quit(1)`, the same command `quit()` uses, rather than letting the processor's divide error stop the interpreter. A compile-time-known divisor is never zero, so it is not tested.

## Inventory items

Each managed object (see [Objects, locations and inventory](DESIGN.md#objects-locations-and-inventory)) is an inventory item in the `OBJECT` file, numbered from 1 in declaration order, after the placeholder item 0, `?`, in room 0. The file is laid out as [The OBJECT file](research/agi-inventory-input.md#the-object-file) describes. A game without managed objects has only the placeholder, and its `OBJECT` file is the same as before M8.

- **Rooms.** An item's room is where the object starts: the logic number of its room, 255 if it starts carried, or 0 if it starts nowhere. These are the interpreter's own conventions. Restarting reloads the file, so every object returns to its starting room before the new game block runs any global initializer.
- **Names.** A portable object's item has its `name`. Any other object's item has an empty name; it can never be carried, so the inventory screen never shows it.
- **Name characters.** A name is printable ASCII without `%`, as messages are (see [Percent signs on AGI 2](DESIGN.md#percent-signs-on-agi-2)), because the inventory screen passes it to `printf` as the format.
- **Name length.** A name has 1 to 18 characters, so that two names fit on a row of the inventory screen, and at least one of them is not a space, so that it is not a blank entry. Spaces around a name are kept.

The location methods (see [Moving objects and testing where they are](DESIGN.md#moving-objects-and-testing-where-they-are)) use the interpreter's own item commands, so the item table holds every object's location, and saving, restoring and restarting need no code of Questive's:

| Method | AGI |
|---|---|
| `OBJECT.move_to(ego)` | `get(iN)` |
| `OBJECT.remove()` | `drop(iN)` |
| `OBJECT.move_to(ROOM)` | `assignn(vT, ROOM); put(iN, vT)` |
| `ego.has(OBJECT)`, `OBJECT.is_in(ego)` | `has(iN)` |
| `OBJECT.is_in(ROOM)` | `assignn(vT, ROOM); obj.in.room(iN, vT)` |
| `OBJECT.is_nowhere()` | `assignn(vT, 0); obj.in.room(iN, vT)` |

`put` and `obj.in.room` take the room in a variable, so the room's logic number is first assigned to a temporary variable (see [Bindings](#bindings)). A query is tested directly in a condition; inside a larger boolean expression, it is evaluated into a temporary flag like any other test. Global initializers can test where objects are: restarting reloads the `OBJECT` file before the new game block runs them.

## Placed objects

A managed object with a `view` (see [Objects, locations and inventory](DESIGN.md#objects-locations-and-inventory)) is an animated object, numbered with the unmanaged ones (see [Objects](#objects)), and is drawn as they are: cycling through loop 0 from the same phase, ignoring other objects and the horizon. Its location is its inventory item's room (see [Inventory items](#inventory-items)), and its position is kept in two variables of its own, its column and its row, which come before every binding (see [Bindings](#bindings)). The new game block sets them to the declared position, if there is one, before it initializes the global bindings, so restarting puts every object back. Saving and restoring keep them, with the rest of the variables.

The rooms an object can be in are worked out when the game is compiled: the room it starts in, and every room a `move_to` anywhere in the game moves it to, or every room if the player can drop it (see [Built-in commands](#built-in-commands)). Each of those rooms sets the object up on entry, after `ego` and before `show.pic`, and draws it if it is there once `on draw` has run, so it is in the room's first frame:

```text
animate.obj(oN);
load.view(VIEW);
set.view(oN, VIEW);
set.cel(oN, PHASE);
ignore.objs(oN);
ignore.horizon(oN);
if (obj.in.room(iM, v0)) {     // v0: the room the player is in
    position.v(oN, vX, vY);
    draw(oN);
    get.posn(oN, vX, vY);
}
```

`draw` moves an object that cannot stand where it is placed, such as on a block line, to a nearby position (`FindPosn` in `FINDPOSN.C`). `get.posn` records where it ended up, so the object keeps that position, and is drawn there again on the next visit without being moved further. `qvc` checks a declared position, and one given to `move_to`, against every cel of loop 0, as for `show` (see [Objects](#objects)): `x` is at most 160 minus the width of the widest cel, and `y` at least the height of the tallest cel minus 1 and at most 167.

A move first changes the item's room as in [Inventory items](#inventory-items), and `move_to(ROOM, X, Y)` then assigns the position's variables. Outside `on draw`, in a room the object can be in, the screen is then brought up to date: the room the player is in is the one whose logic is running.

| Move | Then |
|---|---|
| To this room | `erase(oN); position.v(oN, vX, vY); draw(oN); get.posn(oN, vX, vY);` |
| Anywhere else | `erase(oN);` |

`erase` does nothing for an object that is not drawn, and `position.v` needs one that is not, so the same commands draw an object that arrives, and redraw one that moves within the room. In `on draw`, a move only changes the item's room and the variables, and the room's entry code draws the object afterwards. In a room the object can never be in, nothing is drawn or erased. `new.room` erases every object, saving records which are drawn and where, and restoring draws them again (see [Saving, restoring and restarting](#saving-restoring-and-restarting)).

A test game, not part of the repository, with chapter 8's beach, cove, crab and gull, was run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with the generated F5, F7 and F9. An unmanaged gull was shown on the beach, a portable crab started on the beach with a position, and a bird, a managed object with the gull's view, started nowhere with a position. On both:

- The beach showed the gull and the crab at their positions in its first frame.
- On the first visit to the cove, `bird.move_to(cove);` drew the bird at its declared position as soon as it ran, after the cove's message, and `crab.move_to(beach, 50, 145);` changed nothing on the screen.
- Back on the beach, the crab was drawn at its new position in the first frame. `bird.move_to(beach, 120, 50);` drew the bird there at once, and `crab.move_to(ego);` erased the crab.
- On the next visit to the cove, `on draw` had moved the crab there, and it was drawn in the first frame, at the position `on draw` gave it.
- Restarting showed the beach as at the start, with the crab and without the bird. Restoring a game saved on the beach after the bird landed showed the bird and not the crab.

## Words

The words the player can type are in `WORDS.TOK`, laid out as [WORDS.TOK](research/agi-inventory-input.md#wordstok) describes: sorted, in lower case, each sharing its first characters with the word before, except the first word of each letter. Each word has a group, the number `said()` matches, so words in the same group are synonyms:

| Words | Group |
|---|---|
| `the`, `a`, `an` (see [Built-in commands](DESIGN.md#built-in-commands)) | 0, ignored by the parser |
| `take`, `get` | 2 |
| `drop` | 3 |
| `inventory`, `i` | 4 |
| An object's `words` | 5 for the first object with words, then one more for each, in declaration order |
| Each word of the sentences of the game's [verbs](#verbs), including one that is also in a row above | One of its own, after those |

Groups 1 and 9999 have meanings of their own in `said()`, so they are not used. A game that declares no verbs, adds no sentences to `take` and `drop`, has no handler for a command in a room or an area, and in which no managed object has a `name` or `words`, has nothing to command, and keeps the empty vocabulary of games before M8, so the tutorials' files are unchanged. Every other game lists `a` and `i`, which the parser skips when they are not listed, and has the [built-in commands](#built-in-commands). A word has at most 33 characters, so that `take ` or `drop ` and the word fit on the input line of every interpreter: 2.936 takes 40 characters, but ScummVM 2026.1.0 only 38 (see [WORDS.TOK](research/agi-inventory-input.md#wordstok)).

A game with words was run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0: both loaded its `WORDS.TOK` and played as without words. The probe that established the layout read the same encoding on both (see [the probe](research/agi-inventory-input.md#the-probe)), and `cargo test` checks that `qvc` writes the bytes the probe wrote for the same vocabulary.

## Built-in commands

A game with commands (see [Words](#words)) turns input on with `accept.input` in the new game block, and maps Tab to a controller that shows the interpreter's inventory screen with `status()` (see [the design](DESIGN.md#built-in-commands)). Other games compile as before, without an input line. The inventory screen lists the names of the items carried, which are exactly the portable objects the player carries (see [Inventory items](#inventory-items)).

Logic 0 runs the commands after the room's logic, in a cycle in which the player has typed a line, which sets flag 2. The room's logic has then run in full, including its `on enter` in the first cycle in a room. A line typed in a cycle in which the room changes is discarded (see [Typed input](research/agi-inventory-input.md#typed-input)). Each object with words has two commands, tested with `said()`, which compares the line's words, without the ignored ones, with the groups it is given. A match sets flag 4, so later `said()` tests fail, and a line matches one command at most:

```text
if (isset(f2)) {                    // a line was typed
    if (said(2, G)) {               // take, get: G is the object's group
        if (has(iN)) {              // if it is portable
            print("You already have that.");
        }
        if (!has(iN)) {
            if (!obj.in.room(iN, v0)) {
                print("You don't see that here.");
            }
            if (obj.in.room(iN, v0)) {
                get(iN);            // or, if it is not portable, print("You can't take that.")
                erase(oM);          // if it has a view
                print("Taken.");
            }
        }
    }
    if (said(3, G)) {               // drop
        if (!has(iN)) {
            print("You aren't carrying that.");
        }
        if (has(iN)) {              // if it is portable
            put(iN, v0);            // if it has a view, the room set it up on entry
            get.posn(o0, vX, vY);   // at ego's feet
            position.v(oM, vX, vY);
            draw(oM);
            get.posn(oM, vX, vY);   // where it was drawn
            print("Dropped.");
        }
    }
    ...                             // the other objects
    if (said(4)) {                  // inventory, i
        status();
    }
    if (!isset(f4)) {               // nothing matched
        if (greatern(v9, 0)) {      // the position of the first unknown word
            print("I don't understand that word.");
        }
        if (!greatern(v9, 0)) {
            print("I don't understand.");
        }
    }
}
```

AGI logic has no `else`, so each branch tests the opposite of the one before, and comes after it only when the earlier branch cannot change what the later one tests. An empty line, or one of ignored words only, leaves flag 2 clear, and gets no response. `v9` is only read when flag 2 is set; a line of known words leaves it 0.

`get.posn(o0, ...)` gives `ego`'s position: the column of its left edge and the row of its bottom edge, so a dropped object stands at `ego`'s feet, and `draw` moves it nearby if it cannot stand there. A portable object with a view can therefore be in any room, and every room sets it up on entry and draws it if it is there, as for an object moved to the room (see [Placed objects](#placed-objects)). Its view is loaded with the room's others, and counted in the room's script buffer entries. Dropping it then only positions and draws it, so dropping and taking it again any number of times in one visit neither loads its view again nor sets its cel. A portable object with a view needs `ego` to have one.

Setting the object up again on each drop would be harmless for its view, but not for its phase. `LoadView`, in Sierra's `VIEW.C`, adds a script buffer entry only for a view not yet loaded; `animate.obj` does nothing to an object already animated (`AnimateObj` in `ANIMATE.C`); and `set.view` keeps the loop, and so the cel, if the new view has it (`SetView` in `VIEW.C`). `set.cel`, though, would restart the object's cycling at its first cel.

A test game, not part of the repository, with chapter 8's beach and cove, a portable shell without a view, a portable crab with chapter 8's crab view, a rock that is not portable, a candle that starts carried and has no words, and an object whose word has 33 characters, was run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, typing with `xdotool`. On both:

- `take shell` showed "Taken." and then "You already have that.", as did `get seashell`. `take rock` showed "You can't take that.", `xyzzy` "I don't understand that word.", `rock` "I don't understand.", and `the` nothing.
- `take crab` erased the crab. After walking `ego` to the rock, `drop crab` drew it at `ego`'s feet.
- `i` and Tab showed the inventory screen with "a shell" and "a candle", and any key returned to the game.
- `take` and `drop` with the 33-character word, a line of 38 characters, worked. With a 35-character word, 2.936 kept the whole 40-character line, but ScummVM kept 38 characters and answered "I don't understand that word.", which set the limit (see [Words](#words)).
- A game saved after dropping the crab and restored after a restart showed the crab at `ego`'s feet again, and the inventory as it was saved. The restart had put it back where it was declared.

A second test game, with two crabs sharing chapter 8's crab view and a gull with chapter 8's gull view, all portable, was run the same way on both. In one room, the player took all three, then dropped and took them again, one at a time in turn, 100 times. Neither interpreter reported a full script buffer. Each dropped object stood at `ego`'s feet. Dropping all three, saving, restarting and restoring showed them there again, and the gull could then be taken.

## Object handlers

An object's `on take` and `on drop` run in logic 0, in the command block, in place of the default action, once the command's checks have passed (see [Built-in commands](#built-in-commands) and [the design](DESIGN.md#overriding-take-and-drop)). The handlers of every fragment follow each other, each in its own block. Only a portable object with words can be taken or dropped, so the handlers of any other object never run: `qvc` warns about them, and generates no code for them. Its handlers for the game's own verbs run in the same way, where [Verbs](#verbs) shows, and need only words, or a `name` too where the sentence has `<held>`.

```text
if (said(2, G)) {                   // take
    ...                             // the checks, as before
        if (obj.in.room(iN, v0)) {
            reset(fD);              // if more than one `default()` could run
            ...                     // the handlers' code, where `default()` is:
            if (!isset(fD)) {
                set(fD);
                get(iN);            // the default action
                erase(oM);
                print("Taken.");
            }
        }
}
```

`default()` runs the default action where it is, without the checks, so it acts on the object as it is then. In `on drop`, the default action erases the object before positioning it at `ego`'s feet, in case a statement before it moved the object into the room, which drew it. A handler with a single `default()` needs no flag, as no other one can run.

The handlers run in whichever room the player is in, after its logic, with its bindings and its areas' still live. Their local bindings and temporaries therefore come after the bindings of every area and of the room with the most, so that they never overwrite one (see [Bindings](#bindings)). They see only the global bindings.

Statements in the handlers do what they do anywhere else, adjusted for not knowing the room:

- **Moving an object** with a view erases it, which does nothing if it is not drawn (`Erase` in Sierra's `DRAW.C`), and, for a move to a room, draws it if `v0` is that room. Every room a handler can move an object to sets the object up on entry, as for a move in a room's handlers (see [Placed objects](#placed-objects)).
- **Showing an unmanaged object** places it as in a room's handler, and every room sets the object up on entry, as the handler can run in any of them. Its view counts against every room's script buffer entries.
- **Changing the picture** is an error. Each picture change takes 3 of the interpreter's 50 script buffer entries until the player leaves the room, and a command can be typed any number of times in one visit, so no number of entries is enough.

Their messages are in logic 0, with the built-in commands' responses, and count against its 255 messages.

A test game, not part of the repository, on chapter 8's beach and cove in an area with a binding, was run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with the same results on both:

- A crab whose `on take` declares a local, runs `default()` and counts pinches in a global was taken with "Taken." and "The crab pinches you. Pinches: 1.", and erased. Its `on drop`, which moves it beside the rock with `move_to`, drew it there at once, with no "Dropped.".
- A lantern whose `on drop` only prints stayed carried.
- A stone with an `on take` in each of two fragments, the first removing it before `default()`, printed "Taken." once, then both handlers' messages, and was carried.
- A pebble whose `on take` shows an unmanaged gull, without `default()`, showed the gull and stayed on the beach.
- A gull whose `on drop` moves it into the room before `default()` was drawn at `ego`'s feet with "Dropped.".
- After saving, restarting and restoring, the inventory listed the crab, the stone and the lantern. Walking to the cove and back printed the area binding's value unchanged, so the handlers' locals had not overwritten it.

## Traits

Traits (see [the design](DESIGN.md#traits-and-object-state)) are settled before any code is generated, by `src/check/traits.rs`, so nothing in the game files says that an object has one. An object is checked and compiled as if everything its traits give it were written in it, with `self` as its name:

- each of its traits' bindings that is used takes a variable or a flag for each object (see [Bindings](#bindings));
- each handler is compiled once for each object that has it, in logic 0, where its messages count once however many objects print them;
- a property that a trait declares is replaced by its value wherever `self.NAME` is written, so it takes no variable or flag, and costs what the value would cost there;
- a method's code is copied to each place that calls it, as a block, so it costs what it would cost written there, in each of them, and nothing if it is not called. Its local bindings take storage only while the block runs, and its messages count again in the logic of each room that calls it.

Tests compile the same objects with traits and written out, with and without properties and methods, and the logics have the same sizes. [The measurements](research/agi-traits.md#cost-for-each-object) say what an object costs. A trait that no object has adds nothing.

[The night watch](examples/the-night-watch/README.md) was played on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with objects that share a trait's handlers, replace one, and start with another first value, and with restarting and restoring. The two gave the same responses.

[The lighthouse stores](examples/the-lighthouse-stores/README.md) was played on the same two, with properties of three types, a handler whose second object is a property, and with restarting and restoring. The two gave the same responses.

[The lamplighter](examples/the-lamplighter/README.md) was played on them too, with methods called from a trait's handlers, a command's handler in a room and a key, one that adds to the trait's and one that replaces it, and with restarting and restoring. The two gave the same responses.

A picture change in a method is an error where a handler that cannot have one calls it, with a note at the call.

## Keyboard shortcuts

Each key a game handles with `on key` (see [the design](DESIGN.md#keyboard-shortcuts)) is mapped once, in logic 0's new game block with the standard controls' keys, and not again after a restart, which keeps the interpreter's key map. A function key has no ASCII code: F*N* has scan code 58 + *N*, and is mapped to controller 10 + *N*, so F1 to F10 use controllers 11 to 20, after the standard controls' 1 to 5. The interpreter translates a mapped key into a controller event, so it is never typed into the input line (see [Shortcut keys on AGI 2](research/agi-shortcut-keys.md)).

Each room's logic tests the controllers of the keys handled in the room and in the areas it is in, after its entry code and its exits, in ascending key number. For each key, it runs the areas' handlers, outermost first, then the room's, each fragment's in order, in its own block:

```text
if (controller(c_f2)) {
    ...                             // the room's on key(F2)
}
if (controller(c_f6)) {
    ...                             // the outer area's on key(F6)
    ...                             // the inner area's
    ...                             // the room's, each fragment's in turn
}
```

The standard controls are tested in logic 0 before it calls the room's logic, and the typed commands are handled after it, so a key pressed with a command runs first. An exit's `new.room` ends the logic before the keys are tested, and clears the controllers, as a restore or restart that goes ahead does, so no key pressed in the same cycle is handled afterwards.

The handlers are generated in the room's logic, as the room's and its areas' other handlers are, so their local bindings and temporaries use what the room's bindings leave free, and an area's handler is generated in every room of the area. Each room counts what they do in its script buffer entries, as for its other handlers: the views `ego` may be given, and the objects they show or move to a room, which the room sets up on entry.

These are errors:

- **F5, F7 and F9**, which save, restore and restart the game. A game can handle F1 to F4, F6, F8 and F10.
- **Changing the picture**, as in an object's handlers: each picture change takes 3 of the interpreter's 50 script buffer entries until the player leaves the room, and a key can be pressed any number of times in one visit. It is reported once for each assignment, even in an area's handler, which is generated in each of its rooms.

[Keyboard shortcuts](examples/keyboard-shortcuts/README.md) is a runnable example. It was run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with ScummVM using the original save and load dialogs, with the same results on both:

- F6, the area's key, changed `ego` from the keeper to the gull, the crab and the keeper again, on the shore and in the cove. Pressed while `ego` walked, it changed the view without stopping it, and the view was kept from room to room.
- F8 printed the shore's three tide messages in turn, and the cove's one message each time. Back on the shore, the tide started again from out, as the room's binding was initialized again.
- Saving as the crab in the cove, changing to the keeper and restoring showed the crab again, and the keys worked as before. Restarting gave the keeper back, with F6 going on to the gull.
- F5, F7 and F9 saved, restored and restarted the game as before.

## Moving ego to a room

`ego.move_to(ROOM)` (see [the design](DESIGN.md#moving-ego-to-a-room)) in an `on key` handler is generated in the room's logic, as the room's exits are. It runs the `on exit` of each area the room is in and `ROOM` is not, innermost first, with the same code as an exit to `ROOM`, then clears `v2` and calls `new.room`. With a position, it first sets `v207` and `v208` to it, and sets `f203`:

```text
...                     // leave areas (see Areas)
assignn(v2, 0);         // ego keeps its position
assignn(v207, 10);      // ego.move_to(ROOM, 10, 100) only
assignn(v208, 100);
set(f203);
new.room(ROOM);
```

The interpreter sets `v2` whenever `ego` touches an edge, whether or not the room has an exit there, and it is still set when the keys are tested in the same cycle. `new.room` would then put `ego` at the opposite edge, so the move clears it. Exits leave it set, so that they keep doing so.

Without a position, `ego` arrives where it is. With one, every room's entry, in a game that has such a move, tests `f203` after `on draw` has chosen `ego`'s view and before `ego` is drawn, clears it and positions `ego` from `v207` and `v208`. The entry runs in the cycle the move happens, after the interpreter's rescan, so no later entry finds the flag set and a game is never saved with it set. A restart clears it, like every flag. `v207`, `v208` and `f203` are reserved only in a game that moves `ego` to a position (see [Bindings](#bindings)).

`new.room` ends the logic, and the cycle's other keys, and logic 0's commands, are not handled: its rescan starts logic 0 again with the controllers cleared and without the typed line. It keeps `ego`'s loop, cel and direction, and `set.view` on entry keeps the loop and cel if the view has them (`NewRoom` in Sierra's `NEWROOM.C`, `SetView` in `VIEW.C`), so `ego` arrives facing the same way, and walking on if it was. Each room starts with an empty script buffer, so moving between rooms any number of times never fills it. Each room counts the picture changes of the `on exit` handlers its keys' moves can run in its script buffer entries, as for its exits (see [Changing pictures](#changing-pictures)).

In an object's handlers for commands, which run in logic 0 after the room's logic, in whichever room the player is in, the move sets `v209` to the destination's logic number, and the position as above if it has one, and calls the room's logic again:

```text
assignn(v207, 10);      // ego.move_to(ROOM, 10, 100) only
assignn(v208, 100);
set(f203);
assignn(v209, ROOM);
call.v(v0);             // leaves for ROOM, and does not return
```

In a game with such a move, each room's logic starts, before its entry code, by testing `v209` against each room the objects' handlers can move `ego` to, and leaves for it as a key's move does, with the room's own code for its areas' `on exit` while the room is still shown:

```text
if (equaln(v209, ROOM)) {
    assignn(v209, 0);
    ...                 // leave areas (see Areas)
    assignn(v2, 0);
    new.room(ROOM);
}
if (isset(f5)) {
    ...                 // the entry code
}
```

The test comes first so that a command typed in the cycle the room is entered, while `f5` is set, does not run the entry code again. `new.room` ends both logics, and logic 0's other commands are not handled. `v209` is 0 at any other time, so a game is never saved with it set. Each room counts the picture changes of the `on exit` handlers these moves can run in its script buffer entries, as for its exits. `v209` is reserved only in a game whose objects' handlers move `ego` (see [Bindings](#bindings)).

[Postcards from the island](examples/postcards/README.md) is a runnable example. It was run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with ScummVM using the original save and load dialogs, with the same results on both:

- F2 stepped through the four rooms and back to the beach, each with its own picture, with `ego` where it stood. Entering the caves printed their `on enter` message, and leaving them their `on exit` message over the pool, before the beach was shown.
- Pressed while `ego` walked, F2 moved it without stopping it, facing the same way. Walking left into the cave mouth's left edge, which has no exit, and pressing F2 put `ego` at the pool's left edge, not its right: the move cleared `v2`. On the beach, the same arrived at the cove's left edge still walking, and the cove's west exit took `ego` back to the beach at its right edge, as walking there does.
- F3 put `ego` by the boat from the pool, and again from the beach, which was entered afresh.
- Taking the shell printed `Taken.` and the handler's message, then the caves' `on exit` message, and arrived on the beach with `ego` where it stood in the pool and the shell in the inventory.
- Restoring a game saved on the beach after moving to the cove brought back the beach, and restarting gave back the starting position and an empty inventory.
- At XT speed, with DOSBox-X's `cycles=300`, the moves and their messages came in the same order. The new picture is copied to the screen visibly, as on any room change at that speed.

## Verbs

A game that declares a [verb](DESIGN.md#verbs) matches what the player types in another way, described in [the research](research/agi-verbs.md): one `said()` for each verb and object would take the slowest machines too long. Logic 0 first finds the objects, whatever the sentence, and then the sentence, whatever the objects. So does a game that adds sentences to `take` or `drop`, which are matched as the verbs' are. A game with neither, and without handlers for commands in rooms and areas, has the code of [Built-in commands](#built-in-commands), unchanged.

Before it calls the room's logic, logic 0 keeps the command and its objects in variables. Here `vV` is the command, `vA` and `vB` its objects, and `vP2` and `vP4` the objects named by the 2nd and 4th words of the line, one for each place where any sentence has an object:

```text
assignn(vV, 0);                     // so new.room, which runs logic 0 again
if (isset(f2)) {                    // with f2 clear, discards a command
    assignn(vV, 2);                 // not understood, so far
    if (greatern(v9, 0)) {
        assignn(vV, 1);             // a word is not known
    }
    if (!greatern(v9, 0)) {
        assignn(vP2, 0);
        assignn(vP4, 0);
        if (said(1, G, 9999)) {     // any word, one of the object's, the rest
            assignn(vP2, N);        // the object's inventory item
            reset(f4);              // so that later tests can match
        }
        ...                         // the other objects, there and as the 4th word
        if (greatern(vP2, 0) && said(TAKE, 1)) {
            assignn(vV, 3);         // take; drop is 4 and inventory 5
            assignv(vA, vP2);
        }
        ...                         // the other built-in commands
        if (greatern(vP2, 0) && greatern(vP4, 0) && said(UNLOCK, 1, WITH, 1)) {
            assignn(vV, 6);         // the game's first verb
            assignv(vA, vP2);
            assignv(vB, vP4);
        }
        ...                         // every other sentence
    }
}
```

Group 1 matches any word, so the variables are tested first: the interpreter does not run a test after one that fails, and `look <object>` cannot mark `look around` matched. The order of the sentences therefore does not matter, as no line matches two of them.

**In rooms and areas**, a handler for a command needs the room's bindings, so it runs in the room's logic, after its shortcuts' handlers, which come last otherwise. In each room, `qvc` knows which handler that is for each command: the room's, or else the innermost area's. It responds only if the first object has no handler of its own, for the second object or for any. Logic 0 finds that out once, for every room, with the rest of the line, and keeps it in a flag, `fO`, which only a game with such handlers has:

```text
reset(fO);
if (equaln(vV, 6)) {                // for each command a room or area handles
    if (equaln(vA, CHEST) && equaln(vB, KEY)) {
        set(fO);                    // the chest has an on unlock(key)
    }
    ...
}
```

An object without a `name` counts as having its own `take` and `drop`, as the player cannot carry it. A handler that can never respond has no code, and `qvc` warns about it: one for which every object that could be named has its own, or an area's in which every room has a more specific one. The room's logic makes the checks that logic 0 would, but prints nothing if one fails: it leaves the command, and logic 0 gives the response.

```text
if (equaln(vV, 6) && !isset(fO)) {
    get.room.v(vA, vR);
    ...                             // the checks, without responses
            assignn(vV, 0);         // so that logic 0 does nothing more
            ...                     // the room's on unlock
}
```

`default()` there runs a verb's `default` block as it does in an object's handler. For `take` and `drop`, the object is only known when the game runs, so it uses `get.v` and `put.v`, and then a test for each object with a view that could be the one named, to erase or draw it.

After the room's logic, logic 0 runs any command that is left. `take` and `drop` run the same code as in a game without verbs, chosen by `vA` rather than by `said()`. A verb checks where its objects are, and then runs what responds, an object's handler or its `default` block:

```text
if (equaln(vV, 6)) {                // unlock <object> with <held>
    get.room.v(vA, vR);             // 255 if it is carried
    if (equaln(vR, 255)) {
        assignv(vR, v0);            // which is as good as here
    }
    if (!equalv(vR, v0)) {
        print("You don't see that here.");
    }
    if (equalv(vR, v0)) {
        get.room.v(vB, vR);
        if (!equaln(vR, 255)) {
            print("You aren't carrying that.");
        }
        if (equaln(vR, 255)) {
            if (equaln(vV, 6) && equaln(vA, CHEST) && equaln(vB, KEY)) {
                assignn(vV, 0);     // so that nothing else responds
                ...                 // the chest's on unlock(key)
            }
            if (equaln(vV, 6) && equaln(vA, CHEST)) {
                assignn(vV, 0);
                ...                 // the chest's on unlock
            }
            ...                     // other objects' handlers
            if (equaln(vV, 6)) {
                ...                 // the default block
            }
        }
    }
}
```

An object's handlers for a second object come before its handler for any, so the most specific one responds. A verb that no object has a handler for runs its `default` block without the last test. `default()` in a handler is the `default` block's code again, in that place, with local bindings of its own, and a flag if more than one could run, as for `take`. So a block that many handlers run is in logic 0 as many times. If the block may stop a scripted walk or a play, the hold it ends (see [Suspending control](#suspending-control-position-and-facing)) ends with the handler, not with the block, as the handler may start another.

`vR` is one of the variables used for matching, which is over by then. The variables come before the game's bindings, and there are at most 12: the command, its two objects, and one for each of the 9 words after the first.

**Long sentences.** If a sentence fits on the input line with some objects but not with others, taking the shortest of each one's words, `qvc` warns, and shows the longest line and the word that makes it too long. It is not an error, as the player can still use the sentence for the other objects. In a place for `<held>`, only portable objects count. As each word of a sentence has a group of its own, a large grammar can reach group 9999, which is skipped, as it matches the rest of a line.

What a `default` block's statements do is the same as in [an object's handlers](#object-handlers): it runs in whichever room the player is in, its locals come after every room's bindings, and it cannot change the picture.

Four games were typed at on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with [`check.py`](research/agi-verbs/check.py): [`commands.qv`](research/agi-verbs/commands.qv), [`responses.qv`](research/agi-verbs/responses.qv), [`rooms.qv`](research/agi-verbs/rooms.qv) and [the keeper's chest](examples/the-keepers-chest/README.md). Both interpreters gave the same responses, which were those of the design, for:

- sentences of one to four words, with a word that is both a verb's and an object's (`light light`), a word where another sentence has an object (`look around`), and a sentence that starts with a built-in command's word (`take cover`);
- objects that are elsewhere or not carried, including when both are wrong, unknown words, incomplete sentences, and `take`, `get`, `drop` and `i`;
- a shortcut pressed with Enter that removes the object, puts it back or takes the key away, which the command then sees, and one that leaves the room, which discards the command;
- a `default` and an object's handler that move `ego` to another room;
- an object with handlers for two second objects and one for any, in two fragments, with `default()` twice in one of them, which ran once, and with local bindings in the handler and the `default` block, which kept their values;
- handlers in a room, in the area it is in and in one nested in that, for commands with no object, one and two, where the object, then the room, then the innermost area responded, with bindings of the area, the room, the handler and the `default` block;
- `take` in an area and `drop` in a room, after the usual checks, whose `default()` took the object that was named, erased it, and drew it at `ego`'s feet;
- sentences added to `take` and `drop`, with the checks, handlers and responses of `take` and `drop`;
- a room's handler that moves `ego` to another room, which has its own handlers: the command did not run again there;
- a handler whose `default()` stops the walk a hold waits for, and which then starts another: the player had no control until that one ended.

Whether a shortcut and a line were read in one cycle cannot be seen on the screen. The lowering tests, which run the generated code in a simulator, check that case, and saving, restoring and restarting. Nothing with verbs has been run on physical hardware yet.

## Limits

These produce compilation errors:

- More than 255 rooms (logics 1 to 255), or more than 254 in a game with managed objects, as an item in room 255 is carried.
- More than 255 managed objects (items 1 to 255), or more than 44 portable ones, the most names the inventory screen shows.
- An inventory name that is empty, only spaces, longer than 18 characters, or not printable ASCII, or that contains `%` (see [Inventory items](#inventory-items)).
- A word longer than 33 characters, which would not fit on ScummVM's input line, of 38 characters, after `take ` or `drop ` (see [Words](#words)), a verb's sentence of more than 10 words, the most the interpreter reads, or one that would not fit on those 38 characters even if the objects' words had one character each (see [Verbs](#verbs)), or a vocabulary whose `WORDS.TOK` would be larger than 65,535 bytes, as its letter index holds 16-bit offsets. The error is at the first word, in alphabetical order, that does not fit, or, if that is a built-in word such as `take`, at the object's or verb's word before it (see [Words](#words)). A word that is too long is left out of the vocabulary, so it is not also counted against its size.
- More different words in verbs' sentences than there are groups for them, about 65,500 (see [Words](#words)). The size of `WORDS.TOK` or of logic 0 is a lower limit in practice.
- More than 250 verbs, which are numbered in one variable after the built-in commands (see [Verbs](#verbs)).
- More than 256 pictures used, counting the black picture `qvc` adds for rooms that do not declare one (pictures 0 to 255). Picture assignments can use pictures no room declares, so there can be more pictures than rooms.
- More than 255 distinct messages in one room, or in logic 0, which holds the built-in commands' responses and the messages of every object's handlers for commands and of every verb's `default`.
- A room whose logic exceeds 64 KiB, or a logic 0 that does, with the global bindings' initializers, the code that matches what the player types, the built-in commands, the objects' handlers and the verbs' `default` blocks.
- A picture change in an object's, a room's or an area's handler for a command (see [Object handlers](#object-handlers)), in a verb's `default` block, or in an `on key` handler (see [Keyboard shortcuts](#keyboard-shortcuts)) or an `on walk_end`, `on play_end` or `on touch` handler (see [Scripted walks](#scripted-walks) and [Contact](#contact)).
- An `on key` handler for F5, F7 or F9, the standard controls' keys (see [Keyboard shortcuts](#keyboard-shortcuts)).
- A position given to `ego.move_to` that some cel `ego` can arrive with would not fit at, on the screen and below the horizon (see [Moving ego to a room](#moving-ego-to-a-room)).
- Game data larger than one volume file (1 MiB). Splitting data across volumes is not supported yet.
- An invalid picture or view, or one larger than 65,535 bytes (see [Pictures](#pictures) and [Views](#views)).
- An `ego` starting position the interpreter would move `ego` from (see [Ego](#ego)).
- A loop given to `ego.play` or `ego.has_loop` that no view `ego` can have has (see [Playing a loop once](#playing-a-loop-once)).
- A first value of an object's own binding that is not known when the game is compiled (see [the design](DESIGN.md#traits-and-object-state)).
- A known integer outside 0 to 255, or a known zero divisor (see [Integers](#integers)).
- More integer or boolean bindings, with the values an expression works out on the way, than there are free variables or flags (see [Bindings](#bindings)).
- A room that may record more than 50 entries in the interpreter's script buffer, by changing its picture too often (see [Changing pictures](#changing-pictures)), or by loading too many views, including those `ego` may be given (see [Changing ego's view](#changing-egos-view)).
- More than 256 views used (views 0 to 255), including those `ego.set_view` gives `ego`.

Whether a message fits in a message window is not checked.

## Verification

`cargo test` builds every tutorial game twice, and checks that the two builds are identical and that the games of chapters 1 to 8 still hash to the files they had before M8 (`tests/tutorial.rs`). The lowering tests also compile games with commands and object handlers repeatedly in one process, where every hash map is seeded differently, and compare the results.

Hello World (`tests/golden/hello`) was run on:

- **Interpreter 2.936** from the GOG release of *Space Quest II*, under DOSBox-X 2026.01.02 with only the interpreter files copied next to the generated data. The message window shows "Hello, World!", and pressing Enter returns to DOS.
- **ScummVM 2026.1.0** on the generated data alone, as a fan-made AGI game. The message window shows "Hello, World!", and pressing Enter quits.

Chapter 2's game (`docs/tutorial/02-a-room-of-your-own`), the first with a picture, was run on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. Both draw the whole beach picture, with the same colours and shapes, and show the message window over it; pressing Enter returns to DOS or closes ScummVM. `cargo test` checks that the picture is packaged unchanged. It was later run on physical hardware too (see [Physical hardware](#physical-hardware)).

Every game's logic 0 changed in M2 step 4, to set normal speed and map Alt+Z. Hello World and chapter 2 were run again on both interpreters afterwards and behave as before: the message window appears, and Enter returns to DOS or closes ScummVM.

Chapter 3's game (`docs/tutorial/03-meet-ego`), the first with a view, was run on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, driving the keyboard with `xdotool`. On both:

- `ego` appears at its starting position with the picture, before the message window, and stays there once it is closed.
- The arrow keys walk `ego` in each direction, at about 10 pixels a second, with the loop for its direction animated. Without the speed setting, on 2.936 it crossed the screen in under a second.
- The shoreline's block line stops `ego` walking into the sea, and the box around the boat stops it walking into the boat.
- Behind the rock, only `ego`'s head shows over it; in front of it, `ego` is drawn over the rock.
- Turning between left and right five times in a row shows the mirrored left loop and the right loop correctly each time, with no damage to either.
- Alt+Z shows "Press ENTER to quit. Press ESC to keep playing." Esc returns to the game, and Enter returns to DOS or closes ScummVM.

A game whose room has no picture and whose `ego` has chapter 3's view was run on both interpreters as well. Before `show.pic()` was added for this case, `ego` was invisible on both. With it, `ego` is drawn on a black background and walks left, right and down without leaving trails.

Room transitions were checked the same way, on both interpreters:

- Chapter 4: walking off the beach's right edge, below the rock, enters the cove, with its picture, its message and `ego` at its left edge at the same height. The pool's block line stops `ego`. Walking off the cove's left edge returns to the beach, at its right edge, with its message again.
- A game with the beach and a room without a picture, which has exits east to itself and west to the beach: the room without a picture is black rather than showing the beach. Walking off its right edge enters it again at its left edge, with its message, and walking off its left edge returns to the beach.
- A game with two rooms without pictures, linked by `south` and `north`: walking off the bottom arrives just below the horizon, and walking up to the horizon arrives at the bottom.

In the last game, before rooms without a picture drew the black picture, 2.936 left an image of `ego` behind in each room, where it stood when it left, as `NewRoom` does not erase objects. ScummVM did not.

Standing still was checked in chapter 4 on both interpreters, comparing screenshots 0.6 seconds apart. When stopped with an arrow key, facing right or left, against the shoreline's block line, and against the bottom edge, which has no exit, the two screenshots were identical, with `ego` in its standing pose. While it walked, and after an arrow key started it again, they differed. Walking into the cove still worked. In a game with the beach and a room without a picture, which has exits east to itself and west to the beach, `ego` stood still at the start of the game, walked on into the room without a picture, walked on again after entering it again over its own east exit, stood still when stopped there, and walked again when an arrow key was pressed: the position and direction remembered from the last room do not hold `ego` still in the next one. On the NuXT described in [Physical hardware](#physical-hardware), compiled from commit `6c7cafb`, `ego` also stood still in its standing pose when it stopped, including when it walked into an obstruction, and walked again when an arrow key was pressed. This was checked by the maintainer.

Test games, not part of the repository, with plain green and magenta pictures, checked these cases on both interpreters:

- Cels of different sizes. Before logic 0 showed `ego` standing, with a view whose loop 0 cels are 5, 12 and 8 pixels wide, `ego` walked right up to the right edge and stayed there, moving back and forth, and the `east` exit was never taken, as described in [Moving between rooms](#moving-between-rooms). With the standing logic, the same view took the exit at about the time cels of one width would, but a view whose loop 0 cels are 12, 5 and 8 pixels wide, with the widest first, reached the edge and was still there, its cels changing, when the test ended more than 5 seconds later. With loop 0 cels all 8 pixels wide but 12, 22 and 16 high, `east` worked: `ego` arrived at the left edge and walked on, with no transition back. Walking left with cels 12, 5 and 9 pixels wide took the `west` exit and arrived at the right edge, entirely on the screen, and walked on. Walking off the bottom with cels 7 by 16 and 10 by 10 arrived below the horizon.
- Arrival on block lines. Arriving at the left edge on a block line running down from row 100 to 140 at column 3, `ego` was placed just right of the line. Arriving below the horizon on a block line along row 37 placed `ego` with its feet just below the line. Both walked on normally. Arriving at the right edge inside a box of block lines open to that edge, `ego` was placed inside it, could not walk out through its sides, and left through the open edge.
- Edges without exits. In chapter 4, walking `ego` into the beach's bottom and left edges and its bottom-left corner, which have no exits, repeatedly and from different positions, did nothing. Walking off the right edge then entered the cove once: its message appeared once, and nothing more happened after it was closed.

`cargo test` checks that chapter 3's picture and view are packaged unchanged.

Bindings and expressions were checked with a test game, not part of the repository, on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. Its room tests, one by one, and prints a message for any that fails:

- wrapping: `255 + 1` is 0, `0 - 1` is 255 and `16 * 16` is 0, worked out at run time with `+=`, `-=` and `*=`;
- `200 / 7` and `200 % 7`, by a variable;
- each comparison, with the known value on either side;
- `&&` and `||` that skip a division by a variable holding 0;
- `!` and `==` on booleans, and an `else if` chain;
- a room binding initialized before `on enter`, and a global binding initialized with a division by a variable;
- `($a + 3) * ($seven - 5) % 4`.
- runs of two to five `!` on a boolean binding, and `!!` and `!!!` on comparisons. The compiler leaves at most one `!` marker (`0xFD`) on each test, since how Sierra's interpreter treats consecutive markers has not been established; they were not tested.

Both showed only "ALL PASS". The room then divides by a variable holding 0: both showed `Questive runtime error: division by zero.`, and pressing Enter returned to DOS or closed ScummVM, without the message after the division.

Saving, restoring and restarting were checked with a test game, not part of the repository, built from chapter 4's beach and cove, on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. A global counts entries to the cove, and each room prints a message that depends on it. Each room also has a room binding whose value is checked in `on enter`. On both interpreters:

- after a visit to the cove, the game was saved on the beach, and the cove was visited again, which showed "Cove: visit 2";
- restoring showed the beach with `ego` where it was when saved, and no message: `on enter` did not run;
- walking into the cove again showed "Cove: visit 2", not 3, so the global had its saved value;
- restarting asked first, then showed the beach's new game message with `ego` at its starting position, and the cove then showed "Cove: visit 1";
- the restore dialog still offered the save;
- no room binding check failed.

A second test game checked room bindings and repeated restarts. The beach has an integer and a boolean binding, which `on enter` changes from their initial values, and the cove has bindings of the same types in the same slots, which its `on enter` sets to other values. A scratch build of the compiler added a diagnostic key, which reran a room's checks of its bindings in the current cycle, without a room transition. On both interpreters:

- the game was saved on the beach after its `on enter`, and in the cove the diagnostic key showed the cove's values in the shared slots;
- restoring from the cove showed the beach with no message, and the diagnostic key then showed the beach's changed values, not their initial values or the cove's;
- after three restarts in a row, each showing the beach's new game message, F5 and F7 each opened one dialog per key press. Cancelling F9 left `ego` where it was, with no message. A restore then worked, the diagnostic key showed the saved values, and F5 still opened one dialog.

Until M6.5, the test automation could not deliver function keys to DOSBox-X (see [the investigation](research/agi-save-restore.md#physical-hardware)), so the runs on 2.936 used builds that also bound Alt+S, Alt+R and Alt+T to the same commands, through controllers of their own, and its diagnostic key was Alt+D. ScummVM did not pass Alt+D to the game, so there it was D. The generated F5, F7 and F9 bindings have not yet been checked on the NuXT after repeated restarts. In an earlier build in which Alt+S and F5 set the same controller, 2.936 showed each save and restart dialog twice for one key press; the cause was not established. ScummVM was run with the generated game and F5, F7 and F9, using its option for Sierra's own save and restore dialogs so that the keyboard could drive them. With its default screens, F5 showed ScummVM's save screen. The cause was found during M6.5: under Xvfb, `xdotool key F5` also pressed Alt, because of how the server's keymap lists the function keys, so DOSBox-X received Alt+F5, which the game does not bind. ScummVM ignored the Alt. Sending the function keys' raw keycodes through the X test extension delivers them unchanged, and the M6.5 runs below used the generated F5, F7 and F9 on both interpreters.

`let` bindings with run-time values were checked with a test game, not part of the repository, on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with the scratch build's diagnostic key described above. A global `let $first = $visits + 7;` was checked on every entry to the beach, and the beach's `let $arrival = $visits * 10;` showed 0, 20 and 40 on successive visits, as `$visits` grew. The game was saved when `$arrival` was 20, and restored after the next visit had made it 40: the diagnostic key then showed 20. After a restart, the beach showed 0 again. The global's check never failed.

Local bindings were checked the same way, with another test game on 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. The beach's `on enter` declared `var $n = $visits * 3 + 1;` and, in a block, a `var $visits = $n;` shadowing the global and a `let` initialized from it, followed by a sibling block whose `var` reused the same slot and checked that it started from its own initializer, and a check that the shadowed global was unchanged. Successive visits showed n=1, 4 and 7. The game was saved with `$visits` at 2. After another visit made it 3, a restore brought back 2, which the diagnostic key confirmed, and a restart showed n=1 again. None of the checks failed.

Chapter 5's game (`docs/tutorial/05-the-turning-tide`), the first tutorial game with bindings and conditionals, was run on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, walking `ego` between the beach and the cove five times. On both, the beach showed its first message and then the returning one, and the cove showed the tide out, coming in, high and going out in turn, then out again. The crab's message appeared after the going-out message on the fourth visit, and not on the fifth.

Chapter 6's game (`docs/tutorial/06-out-of-sight`), the first tutorial game with local bindings, a standalone block and shadowing, was run the same way on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, walking `ego` between the beach and the cove five times. On both, the beach's gull message went from a few gulls to crowded ledges, then a headland white with gulls at high tide on the third visit, crowded again on the fourth and white on the fifth. The cove's showed one gull drifting over the cliff, then gulls gliding over it on the next three visits, and a noisy cloud on the fifth. The tide and the crab were as in chapter 5.

Decorative objects were checked with a test game, not part of the repository, on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. Its view had three cels of different colours. On the beach, two objects were shown in the sky, above the horizon, and a third was shown in the sky and then shown again on the sand, which `ego` walked along. On both interpreters:
- the sky objects appeared above the horizon;
- the third object appeared only on the sand, with nothing left in the sky;
- the three objects always showed three different cels;
- `ego` walked through the object on the sand without stopping;
- the cove showed none of them, and they were back on returning to the beach;
- restoring a game saved on the beach brought the scene back with the objects cycling, after `ego` had walked off;
- after a restart, the objects were set up again.

On 2.936, the test used a build that also bound Alt+S, Alt+R and Alt+T, as described above.

A second test game had no pictures, and its `ego` had no view, so the black picture was all it drew. Its view had three cels of different sizes and colours: 8 by 6, 3 by 10 and 5 by 2 pixels. Four objects were shown at the extremes `qvc` allows for it: columns 0 and 152 and rows 9 and 167. On both 2.936 and ScummVM:
- all four objects were on the black screen, and the four corners of the screen were visible;
- the right-hand objects ended at the right edge of the screen, and the top ones started at its top row, without being clipped or moved;
- each object cycled through its three cels, kept its left and bottom edges, and was out of step with the others.

Built before rooms without a picture drew the black picture in such a game, the same game showed nothing on 2.936. Without a view for `ego`, the player cannot leave the room, so in such a game the black picture matters only for showing objects; changing rooms with objects was checked in the first game. A column of 153 is reported as an error.

Chapters 5 and 6 with the crab and the gulls, compiled from commit `570095a`, were run on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with ScummVM using the original save and load dialogs. A script drove each chapter through two runs, the same on both interpreters. On 2.936 it used a scratch build that also bound Alt+S, Alt+R and Alt+T, as described above. Both interpreters behaved the same, in both chapters:
- The crab first appeared on the fourth visit to the cove, with the tide going out, behind the tide's message. Its own message followed, and once the messages were closed it waved its claws. It was not there on the first three visits or on the fifth, and the fifth visit left nothing behind.
- Walking `ego` along a row just above the crab's took it through the crab without stopping, with the crab drawn over `ego`'s legs, since `ego` was higher on the screen. The rock pool keeps `ego` from being lower than the crab beside it, so the other order could not be seen.
- In chapter 6, the beach showed 2, 4, 4, 4 and 6 gulls on its first five visits, for populations of 5, 8, 9, 11 and 14, and the cove 1, 2, 2, 2 and 3. Every gull was on the screen behind the room's first message. Gulls shown together were at different points of their flapping, and some shared a pose at times.
- A game saved on the beach just before the fourth visit to the cove, and one saved in the cove with the crab showing, after its messages, were restored after a fifth visit. The crab save brought back the cove with the crab, waving, and in chapter 6 its two gulls, without any message or the discovery running again. The other brought back the beach, with its four gulls in chapter 6, and walking into the cove then found the crab again, with both messages.
- Restarting with the crab showing went back to the beach with its first message and no crab, and after four more visits to the cove, the crab was found again. In chapter 6, the beach showed two gulls again after the restart.

Showing an object again in the same room, which neither chapter does, was checked with the first test game above.

The slot list of both interpreters' save and restore dialogs starts at the most recently saved slot, not at the first.

Areas were checked with a test game, not part of the repository, on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with ScummVM using the original save and load dialogs. Its rooms have no pictures, and `ego` has chapter 3's view. Room `top` is in no area; `a1` is in area `outer`; `b1` and `b2` are in area `inner`, nested in `outer`; and `c1` is in area `other`. The game starts in `b1`. Every handler prints a message, which says whether the values it sees are the expected ones: `inner`'s `let $snap = $visits` takes the value `outer`'s `on enter` has just given `$visits`, `b2` adds 1 to `inner`'s `var $n = 10`, `inner`'s `on exit` sets a global to 5 and reports `$n`, and `outer`'s `on exit` and `top`'s initializer report the global. On 2.936, saving, restoring and restarting were bound to Alt+S, Alt+R and Alt+T for the test, because the function keys did not reach the interpreter from the driving script; the game was otherwise the same. A script drove two runs, the same on both interpreters, which showed the same messages: These runs were made with M6's order of area entry, in which each area initialized its bindings and ran its `on enter` before the next area was initialized, so `$snap` took the value 1 on a fresh entry. Since M6.5, every newly entered area initializes its bindings first (see [Areas](#areas)), so the same game now gives `$snap` 0 on a fresh entry and on restart, as the M6.5 run described after this list showed. The observations below are those of the M6 runs:

- Starting in `b1` showed "Enter outer.", then "Enter inner." with `$snap` 1, then `b1`'s message with `$n` 10.
- `b1` to `b2`, within `inner`, showed only `b2`'s message, with `$n` now 11, and `b2` back to `b1` only `b1`'s, with `$n` 11.
- `b2` to `c1`, across two levels into a sibling area, showed "Exit inner." with `$n` 11, "Exit outer." seeing the global set to 5, "Enter other." and `c1`'s message. During "Exit inner.", `ego` was still at the right edge of `b2`, where it walked off; during "Enter other.", it was at the left edge of `c1`.
- `c1` back to `b2` showed "Exit other.", "Enter outer.", "Enter inner." with `$snap` 1 again, and `b2`'s message with `$n` 11: both areas' bindings were initialized afresh.
- `b1` to `a1` showed "Exit inner." and `a1`'s message; walking off `a1`'s top edge, which leads back to `a1`, showed only `a1`'s message.
- `a1` to `top` showed "Exit outer." and `top`'s message, both seeing the global set to 5 by an earlier exit from `inner`. `top` to `a1` showed "Enter outer." and `a1`'s message, and `a1` to `b1` "Enter inner." with `$snap` 1 and `b1`'s message with `$n` 10.
- A game saved in `b2`, after `$n` became 11, with `ego` standing, was restored after walking on to `c1`. The restore showed `b2` with no message. Walking to `b1` then showed only `b1`'s message, with `$n` 11, and on to `a1` "Exit inner." with `$n` 11 and `a1`'s message: the area chain and its bindings were restored, and nothing was entered again.
- Restarting from `a1`, which is in `outer` like the starting room, showed "Enter outer.", "Enter inner." with `$snap` 1 and `b1`'s message with `$n` 10: after a restart, `v1` is 0, so every area of the starting room is entered.

The same game, with `inner`'s `on enter` reporting whether `$snap` is 0 or 1, was compiled from commit `d506f6d`, with M6.5's order, and run again on 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with the generated F5, F7 and F9 on both. One script drove both, and they showed the same 34 messages:

- Starting in `b1` showed "Enter outer.", then "Enter inner." with `$snap` 0, then `b1`'s message with `$n` 10: `inner`'s bindings were initialized before `outer`'s `on enter` ran.
- `c1` back to `b2`, entering both areas afresh, showed "Exit other.", "Enter outer.", "Enter inner." with `$snap` 0, and `b2`'s message with `$n` 11.
- `top` to `a1` to `b1` showed "Enter outer." and `a1`'s message, then "Enter inner." with `$snap` 1 and `b1`'s message with `$n` 10: entering `inner` alone, its binding saw the `$visits` that `outer` had kept since it was entered.
- The exits, the global and `top`'s initializer behaved as in the M6 runs, and a game saved in `b2` and restored in `c1` showed no message, then continued in `inner` with `$n` 11.
- Restarting from `a1` showed "Enter outer.", "Enter inner." with `$snap` 0 and `b1`'s message with `$n` 10.

Chapter 7's game (`docs/tutorial/07-into-the-caves`), the first tutorial game with areas, compiled from commit `d920232`, was run on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with ScummVM using the original save and load dialogs. As for the test game above, saving, restoring and restarting were bound to Alt+S, Alt+R and Alt+T in the game run on 2.936, which was otherwise the same. A script drove three runs, the same on both interpreters, which showed the same messages:

- Every transition the chapter offers. Walking from the cove into the cave mouth showed "You light the candle you brought with you", over the cave mouth's picture with `ego` already at its left edge, and then the cave mouth's message. Walking between the cave mouth and the pool showed only the rooms' messages. The pool's second visit said the candle was burning low, the third that it went out, and a fourth that the pool was pitch dark; the cave mouth then said the candle was out. Walking out into the cove showed "You stumble out into the daylight, blinking." over the cave mouth's picture, with `ego` still at its left edge, and then the cove's messages. The next trip showed "You light a new candle", as the island's `$cave_trips` was kept, and the new candle lasted as long as the first. The pool was still on the first trip, with the tide coming in, and brimming on the second, after the cove turned the tide to high. Leaving with the candle lit showed "You blow out your candle".
- Saving and restoring. A game was saved at the pool on the first trip, with one visit of the candle used, and another in the cove after leaving the caves. After a second trip into the caves, restoring the cove save showed the cove with no message: the caves' `on exit` did not run. The next trip lit a new candle, and the pool was brimming, as the tide had been saved high. Restoring the pool save from the second trip showed the pool with no message. The next visit to the pool said the candle was burning low, and the pool was still: the candle and the tide had their saved values. Leaving the caves then showed "You blow out your candle", so the restored game knew it was in the caves.
- Restarting from the cave mouth showed the beach's first message, without any message from the caves' `on exit`. The next trip into the caves lit "the candle you brought with you": the island's trip count had started again.
- The gulls and the crab, walking between the beach and the cove without going into the caves. The beach showed 2, 4, 4, 4 and 6 gulls on its first five visits, and the cove 1, 2, 2, 2 and 3, as in chapter 6. The crab appeared in the rock pool on the fourth visit to the cove, with its message. In the first run on ScummVM, the crab appeared on the visit to the cove from the beach after the second trip into the caves, as each return from the caves enters the cove and turns the tide. On 2.936, that run ended before reaching the beach, for the reason below.

Walking out of the cave mouth into the cove, `ego` arrived close to the foot of the cliff. On 2.936, in one run, the block line along the foot of the cliff, which sloped down to the left, stopped `ego` walking left from there, and walking down first was needed. This was a matter of the pictures, not of the compiled logic, and was fixed in #89 by making that block line level, at the cliff's lowest point, and bringing the floor of the cave mouth down to the same height at its left edge. With the fix, on both interpreters, `ego` arrived on the floor of the cave mouth from the cove, arrived on the sand below the cliff from the cave mouth, still after the exit message shown over the cave, and walked straight on to the beach. The runs above and the NuXT's were made before the fix.

Chapter 7 with dark caves, compiled from commit `d506f6d`, in which each cave room chooses a lit or a dark picture in `on draw`, was run on 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with the generated F5, F7 and F9. A script walked into the caves and back and forth until the candle went out, saved at the dark pool, walked through both dark rooms and out to the cove, went in again with a new candle, restored the dark save from the lit pool, and restarted from the dark cave mouth. Both interpreters showed the same messages. The display was recorded at 60 frames a second, and every frame was compared with the rooms' lit and dark pictures:

- When the candle went out, 2.936 showed the lit pool for one frame and then the dark pool, before the message: the room's `on enter` changes the picture in front of the player. ScummVM, which updates the screen only when the game waits, showed the dark pool straight away.
- Every later entry to the cave mouth or the pool went from the previous room's picture to the dark picture, with no frame of the lit one, on both interpreters.
- Restoring the dark save while the lit pool was on the screen went from the restore dialog to the dark pool, with no frame of the lit one, on both interpreters, and no handler ran.
- The next trip after leaving the caves, and the first trip after restarting, showed the lit cave mouth.

Chapter 9 (`docs/tutorial/09-a-light-to-carry`), the first tutorial game with things to carry and typed commands, compiled from commit `47c8509`, was run on 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0, with the generated Tab, F5, F7 and F9. One script drove both, and their screenshots showed the same messages, pictures and objects:

- `take the shell`, `get shell`, `drop seashell` and `i` worked, with the shell disappearing when taken and reappearing at `ego`'s feet when dropped. The other responses were "You already have that.", "You aren't carrying that.", "You don't see that here.", "I don't understand that word." for `take xyzzy`, and "I don't understand." for `shell take`.
- A game saved with the shell carried was restored after dropping it: the shell was off the beach and in the inventory again. After a restart, it was at its declared place, and the inventory showed `nothing`.
- Without the candle, the cave mouth and the pool were dark. With it, both were lit and charted.
- On the second visit to the pool, the candle burned low. On the third, it went out, the pool went dark and the inventory showed `nothing`.
- Back in the cove, a new candle lay beside the rock pool, though the first had been dropped elsewhere and taken again on the way.

Its logics take 636 bytes for logic 0, and 928 to 1,295 for each room's.

Chapter 10 (`docs/tutorial/10-the-keepers-logbook`), the first tutorial game with verbs of its own, as added for #215, was run on 2.936 under DOSBox-X and on ScummVM. One script drove both, and their screenshots showed the same messages, pictures and objects:

- `look` was answered by the beach, the cove and the mouth of the cave, and in the underground pool by the caves' handler. `examine` was answered by the boat, the lighthouse, the shell, the key, the chest and the logbook.
- Examining the boat put the key on the sand, once. Unlocking the chest with it, with and without the candle, changed the shut chest to the open one and put the logbook beside it. `unlock chest with candle` got the verb's default.
- `pick up the key` and `put down book` took and dropped them, and dropping the key at the pool ran the pool's `on drop`.
- A game saved with the chest open was restored after a restart: the chest was open, and the key, the candle and the logbook were in the inventory.

Chapter 11 (`docs/tutorial/11-under-lock-and-key`), the first tutorial game with traits, as added for #230, was run on both in the same way, with the same messages, pictures and objects on each:

- `examine` described the chest and the door from their own properties, shut and then open. The iron key opened the chest and not the door, which got the verb's default.
- Unlocking the chest printed the trait's message and then the chest's own, and showed the open chest, the logbook and the latchkey. The door was still locked afterwards. Unlocking it printed only the trait's message.
- `climb lighthouse` moved `ego` to the lamp room only once the door was open, and `go down stairs` moved it back to the beach.
- A game saved after opening the chest, but before the door, was restored from the lamp room: the door was locked again, in what `examine` and `climb` said.
- In a copy that starts in the lamp room, the lamp hid `ego` behind it, and the control lines kept it in the room.

Chapter 12 (`docs/tutorial/12-off-the-shelf`), the first tutorial game that imports the standard library, as added for #244, was run on both in the same way, with the same messages, pictures and objects on each:

- The chest was locked, then unlocked, and opened only by a command of its own. It showed the open chest, the logbook and the latchkey. It could not be locked while it was open. Closed, it showed the shut chest again, and it was locked, unlocked and opened once more without letting anything out.
- The door answered `open`, `climb lighthouse` and `enter door` while it was locked, shut and open, and took `ego` to the lamp room only when it was open. `go down stairs` moved it back to the beach, where the door could be closed again.
- `open lamp` was answered by the lamp, and `open boat` by the library's verb.
- A game saved before the door was unlocked was restored after it had been opened and closed: it was locked again.

Chapter 13 (`docs/tutorial/13-a-word-with-the-locals`), the first tutorial game with a character and a patrolling object, as added for #259, was run on both in the same way, with the same messages, pictures and objects on each:

- The chapter was played as it is, from the beach to the oilcan. The crab was in the cove on the fourth visit and not before, and on the beach afterwards, where it marched to and fro while `ego` walked and commands were typed.
- In a copy whose tide goes out from the start, `talk to crab` was answered differently in the cove, with and without the shell, and after the trade. The crab would not trade in the cove, kept the oilcan until the trade, and gave back what it did not want.
- A game saved on the beach before the trade was restored after it: the crab went on marching, the oilcan was back in its place and could not be taken, and the trade could be made again.
- On ScummVM, the bottom 8 rows of the picture are covered once a command has been typed, as in chapter 12. 2.936 shows them all. The crab marches above them.

Chapter 14 (`docs/tutorial/14-a-light-in-the-dark`), the complete game, as added for #260, was run on both in the same way, with the same messages, pictures and objects on each:

- The chapter was played as it is, from the beach to the ending and on to the morning after, without saving or restoring. Lighting the empty lamp, and giving the crab the shell too early, used up nothing.
- The closing room showed the night picture, `ego`, and the crab. It stayed until `ego` walked off, and nothing could be dropped there. The lighthouse and the supply boat could be examined, and the lighthouse could not be entered. Walking off to the left and to the right both led to the beach by day, where a message says that it is morning, and the crab and the lighthouse answered as they do once the lamp is lit.
- A game saved in the lamp room with the oilcan was restored from the closing room: the lamp was empty and the oil was carried again, and the lamp was filled and lit once more.

### The finished game

Gull Island, the game of tutorial chapter 14, was measured for #262, as commit `164668f` compiles it. [`measure.py`](research/gull-island/measure.py) decodes its logics, and [`play.py`](research/gull-island/play.py) plays [its walkthrough](tutorial/14-a-light-in-the-dark/WALKTHROUGH.md) and has 2.936 report its memory in each room.

The files are 23,292 bytes together, of which the logics are 19,086, 9 pictures 2,116, 11 views 1,309, `WORDS.TOK` 417 and `OBJECT` 148.

| Logic | Bytes | Code | Messages | Most memory in use there |
|---|---|---|---|---|
| 0, with the commands and objects of the whole game | 10,232 | 5,338 | 85 | |
| Beach | 2,036 | 1,140 | 9 | 18,156 |
| Cove | 1,841 | 845 | 12 | 17,677 |
| Cave mouth | 1,526 | 691 | 11 | 17,233 |
| Underground pool | 1,882 | 828 | 15 | not on the walkthrough's way |
| Lamp room | 539 | 338 | 2 | 15,843 |
| Night | 1,030 | 502 | 5 | 16,636 |

- **Memory:** at most 18,156 bytes of the interpreter's heap of 57,728 were in use, 31%. That includes the 20 bytes of code that show the report.
- **Variables and flags:** the logics use 47 variables and 30 flags of the 224 of each from 32 up, for the game's bindings, the backend's bookkeeping and temporaries.
- **Vocabulary:** 57 words in 43 groups, one of which is the ignored words.

The walkthrough was played by the script on 2.936 in DOSBox-X and on ScummVM 2026.1.0, from the beach to the ending and on to the next morning, without saving or restoring. Every step gave the same messages on both. How long typed commands and changes of room take on physical hardware has not been measured yet.

### Physical hardware

The tutorial games, compiled from commit `ccbdf8e`, were run on interpreter 2.936 on:

- a NuXT with an NEC V20 at about 10 MHz and 640 KB of RAM;
- a Video Seven VEGA VGA (version 2, 8-bit ISA) card, with the board's own VGA disabled, and an IBM ThinkVision 6737-P6N monitor;
- MS-DOS 6.22;
- the games and the interpreter files on a 1.44 MB floppy image, served by a floppy drive emulator as drive A:, with each game started by `SIERRA` in its directory.

Chapters 1 to 4, and a test game with the beach and a room without a picture, all behaved as they did under DOSBox-X, with the interpreter choosing its EGA graphics as usual for VGA. `ego` walked at about the speed of *Space Quest II* at normal speed.

Chapter 4 and the test game were also run with two switches that make 2.936 use CGA graphics: `SIERRA -r`, which gave four-colour CGA graphics, and `SIERRA -c`, which gave black and white on this VGA card and monitor, probably the CGA composite mode. Both games worked in both modes. Sierra's source does not show how the switches are parsed, so their names here describe only what they did. Under DOSBox-X's emulated VGA, `-c` instead showed coloured vertical stripes.

Chapter 5, compiled from commit `ba6e770`, was run on the same NuXT, with the game and the interpreter files on a floppy image, and checked by the maintainer. The cove showed its four tide messages in turn on each entry, with the crab's message once, on the fourth visit. The beach showed its first message at the start and its returning message on every later visit. Restarting with F9, and cancelling a restart, worked, and a game saved with F5 and restored with F7 came back as saved. After three restarts in a row, F5 and F7 still each opened their dialog, as before the restarts.

Chapter 6, compiled from commit `1496de1`, was run on the same NuXT, with the game and the interpreter files on a floppy image, and checked by the maintainer. Its messages on five visits to each room were as on 2.936 and ScummVM, and saving with F5, restoring with F7 and restarting with F9 worked.

Chapters 5 and 6 with the crab and the gulls, compiled from commit `8eae7e5`, whose game sources are those of `570095a`, were run on the same NuXT, with both chapters on one floppy image, each in its own directory, and checked by the maintainer. Everything worked as on 2.936 and ScummVM, with the crab and the gulls on the screen as soon as each room appeared, before its first message. `ego` stayed responsive with the gulls animating, and loading every view a room may show did not run out of memory. An earlier build, from commit `dfc1b46`, also worked, but there the animals only appeared once the room's first message had been closed, because the tutorial printed it before showing them; #72 moved the `show`s before the first message.

Chapter 7, compiled from commit `d920232`, was run on the same NuXT, from a 1.44 MB floppy image holding the game and the interpreter files in one directory, and checked by the maintainer. It ran at the same speed as the earlier chapters, in the cave rooms too, whose logics also hold the caves' handlers. Leaving the caves showed "You blow out your candle" with the cave mouth still on the screen behind it, the second trip lit a new candle, and saving and restoring kept the candle's state.

Chapter 7 with dark caves, compiled from commit `d506f6d`, was run on the same NuXT, from a 1.44 MB floppy image, and checked by the maintainer. The pool went dark when the candle went out, walking back and forth afterwards showed both rooms dark with no flash of the lit pictures, saving and restoring did not flash either, and leaving the caves or restarting with F9 gave a new, lit candle. `MEM` reported 589,104 bytes of free conventional memory both before and after running the game.

Chapter 9, compiled from commit `fe6fab2`, was run on the same NuXT, from a 1.44 MB floppy image, and checked by the maintainer. The inventory screen, shown with Tab or `i`, took a moment to appear, and its text blinked. *Space Quest II* on the same machine did the same, so this is the interpreter on this hardware, not the game. Sierra's `Status()` (`STATUS.C`) switches to text mode and writes black on white, attribute `F0h`, whose top bit makes the text blink unless the video driver turns blinking off, and only the PCjr driver in the recovered source does. Under DOSBox-X, the screen is steady, bright white. The delay is probably the monitor adjusting to the switch from graphics to text mode and back. Since that commit, the chapter's game has changed only in where the new candle washes up: beside the rock pool, not where the last one was dropped. That has not been run on the NuXT.

[The lighthouse keeper](examples/lighthouse-keeper/README.md), whose views `qvc` builds from PNG frames, was run on the same NuXT from a 1.44 MB floppy image, with the game files identical to those commit `cf02913` compiles, and checked by the maintainer. The keeper and the gull had the colours and shapes they were drawn with, at their double-width scale, with the beach showing through their transparent pixels. The keeper walked in all four directions with the loops drawn for each, and stopped at the edges of the room, which has no exits.

[The gull's feather](examples/the-gulls-feather/README.md), which changes `ego`'s view with `ego.set_view`, was run on the same NuXT from a 1.44 MB floppy image, with the game files identical to those commit `cf02913` compiles, and checked by the maintainer. Taking the feather turned the keeper into the gull, and dropping it turned him back. Each time, the new view appeared once the message was dismissed, as the example describes and as on 2.936 under DOSBox-X and on ScummVM.

[Keyboard shortcuts](examples/keyboard-shortcuts/README.md), whose keys are handled with `on key`, was run on the same NuXT from a 1.44 MB floppy image, with the game files identical to those commit `cf02913` compiles, and checked by the maintainer. F6 changed `ego` from the keeper to the gull, the crab and the keeper again, round and round, and F8 printed the tide's messages, a different one each time, in turn.

[Postcards from the island](examples/postcards/README.md), which moves `ego` with `ego.move_to`, was run on the same NuXT from a 1.44 MB floppy image, with the game files identical to those commit `cf02913` compiles, and checked by the maintainer. F2 stepped from the beach to the cove, the cave mouth, the pool and the beach again with the keeper where he stood, F3 took him to the boat, taking the shell in the pool took it and moved him home, and walking into the cave mouth's left edge and pressing F2 put him at the pool's left edge.

The probe for [Shortcut keys on AGI 2](research/agi-shortcut-keys.md), in its three builds, was run on the same NuXT from a 1.44 MB floppy image, with its real keyboard, and checked by the maintainer. In each build, F1 to F10 were counted and F11 and F12 were not, as on 2.936 under DOSBox-X and on ScummVM.

No 286 or other machine has been tested yet.

`cargo test` compares the compiled Hello World with the golden files in `tests/golden/hello`. After an intended change to the output, regenerate them with `UPDATE_GOLDEN=1 cargo test`, and run the result on both interpreters again.
