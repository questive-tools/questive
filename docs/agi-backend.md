# AGI 2 backend

`qvc` compiles a checked game to AGI 2 game files. This document describes the generated files, how the game is lowered to AGI logic, the limits that produce errors, and how the output was verified. For why the backend generates AGI directly, see the [AGI backend decision](DESIGN.md#agi-backend-decision) and the [research](research/agi-backend.md).

The backend has two stages, kept separate from the engine-independent game representation (`src/game.rs`):

- **Picture validation** (`src/agi/picture.rs`) checks imported picture files against the [import contract](research/agi-resource-import.md#proposed-import-contract).
- **Lowering** (`src/agi/lower.rs`) turns the game into AGI logic resources. It assigns logic and picture numbers, applies AGI's limits and encodes message text, reporting source-located errors.
- **Serialization** (`src/agi/v2.rs`, with bytecode and logic encoding in `src/agi/logic.rs`) writes those resources as AGI 2 files.

## Generated files

| File | Contents |
|---|---|
| `LOGDIR` | One 3-byte entry per logic: volume (4 bits) and offset (20 bits), big-endian |
| `PICDIR` | One 3-byte entry per picture, in the same format |
| `VIEWDIR`, `SNDDIR` | Empty: there are no views or sounds yet |
| `VOL.0` | Every logic, then every picture, each with a 5-byte header (`12 34`, volume, little-endian length) |
| `WORDS.TOK` | No vocabulary: 26 empty letter offsets and a terminator |
| `OBJECT` | One placeholder inventory item, `?`, and room for 16 animated objects, encrypted |

Before writing, `qvc` checks the output directory for entries with these names, ignoring case as DOS does. If any exist, it writes nothing and reports them, so a mistaken `-o` cannot destroy an existing game. With `--force` it removes those entries and creates new files, so a symbolic link is replaced rather than followed. Directories are never replaced, and other files, such as the interpreter's, are kept. Writing is not transactional: an error partway through can leave a mix of old and new files.

Logic messages are encrypted with the AGI key (`Avis Durgan`). The output contains game data only. To play it, add the files of an AGI 2 interpreter, or open the directory in ScummVM. Sierra's interpreter files and game data are not part of Questive and must not be committed or redistributed.

## Lowering

Each room becomes a logic, numbered from 1 in declaration order. Logic 0 is the main logic, which the interpreter runs every cycle. It starts the game in `ego`'s starting room and then runs the current room's logic:

```text
if (!isset(f200)) {     // the first cycle of a new game
    set(f200);
    new.room(START);    // ends this cycle
}
call.v(v0);             // v0 is the current room
return();
```

A room logic runs its `on enter` handler while the interpreter's new-room flag, `f5`, is set, which it is during the first cycle in a room. A room with a `picture` first draws it and shows it, so it is on screen before the handler runs:

```text
if (isset(f5)) {
    assignn(v200, 0);   // the picture's number; picture commands take a variable
    load.pic(v200);
    draw.pic(v200);     // clears the picture buffer, then draws
    discard.pic(v200);
    show.pic();
    print(m1);          // print("...")
    quit(1);            // quit(): quit without asking
}
return();
```

A room without a `picture` has no picture commands, as in M1. What the screen shows on moving from a room with a picture to one without is left to the room transition design.

Flag 200 is cleared when the game restarts, so a restart is a new game, as the [design](DESIGN.md#future-game-wide-initialization) requires. Each distinct message is stored once per logic.

## Pictures

A picture file is a raw, uncompressed AGI picture, as described in [Picture and view resources](DESIGN.md#picture-and-view-resources). Pictures that a room uses are numbered from 0 in declaration order and packaged unchanged. A picture that no room uses is still read and validated, but left out, with a warning.

Every picture is validated strictly, because how Sierra's interpreter handles malformed pictures is undocumented (see the [import contract](research/agi-resource-import.md#proposed-import-contract)):

- The file is a sequence of drawing commands `F0` to `FA`, each followed by argument bytes below `F0`, and ends with `FF`. Any other command byte, or anything after the `FF`, is an error.
- Colours are 0 to 15. A pen setting (`F9`) may only use the size, shape and splatter bits (`37`). A command's arguments must form complete points, or complete pattern-and-point groups for a splatter pen. A command with no arguments does nothing and is accepted.
- Every x coordinate is at most 159 and every y coordinate at most 167, including each end point of a relative line (`F7`).
- The file is at most 65,535 bytes, the largest resource a `VOL` header describes. This is checked first, and `qvc` reads at most one byte more than that, so choosing a huge file by mistake costs neither time nor memory.

An error points at the `file` string and gives the byte offset of the problem. If the file is invalid but recognisably in a related format, a second note says so and how to get a raw export: a file that still has a 5-byte `VOL` header with a matching length (as AGDS writes), a JSON file (as Agikit 0.8 writes), or an AGI 3 picture with packed colour numbers. These are identified only after validation fails, so a valid picture is never rejected for resembling one.

## Message text

M1 messages must be printable ASCII (U+0020 to U+007E), as the [design](DESIGN.md#source-encoding-and-text-repertoire) requires, and must not contain `%`. Other characters are source-located errors.

The interpreter's `print` treats `\` as an escape for the next character, so a backslash is stored as two backslashes. A backslash cannot be written in a string literal yet, but the semantic representation allows one.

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

## Limits

These produce compilation errors:

- More than 255 rooms (logics 1 to 255).
- More than 255 distinct messages in one room.
- A room whose logic exceeds 64 KiB.
- Game data larger than one volume file (1 MiB). Splitting data across volumes is not supported yet.
- An invalid picture, or one larger than 65,535 bytes (see [Pictures](#pictures)).

Whether a message fits in a message window is not checked.

## Verification

Hello World (`tests/golden/hello`) was run on:

- **Interpreter 2.936** from the GOG release of *Space Quest II*, under DOSBox-X 2026.01.02 with only the interpreter files copied next to the generated data. The message window shows "Hello, World!", and pressing Enter returns to DOS.
- **ScummVM 2026.1.0** on the generated data alone, as a fan-made AGI game. The message window shows "Hello, World!", and pressing Enter quits.

Chapter 2's game (`docs/tutorial/02-a-room-of-your-own`), the first with a picture, was run on the same interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. Both draw the whole beach picture, with the same colours and shapes, and show the message window over it; pressing Enter returns to DOS or closes ScummVM. `cargo test` checks that the picture is packaged unchanged. Physical DOS hardware has not been tested yet.

`cargo test` compares the compiled Hello World with the golden files in `tests/golden/hello`. After an intended change to the output, regenerate them with `UPDATE_GOLDEN=1 cargo test`, and run the result on both interpreters again.
