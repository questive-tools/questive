# AGI 2 backend

`qvc` compiles a checked game to AGI 2 game files. This document describes the generated files, how the game is lowered to AGI logic, the limits that produce errors, and how the output was verified. For why the backend generates AGI directly, see the [AGI backend decision](DESIGN.md#agi-backend-decision) and the [research](research/agi-backend.md).

The backend has two stages, kept separate from the engine-independent game representation (`src/game.rs`):

- **Lowering** (`src/agi/lower.rs`) turns the game into AGI logic resources. It assigns logic numbers, applies AGI's limits and encodes message text, reporting source-located errors.
- **Serialization** (`src/agi/v2.rs`, with bytecode and logic encoding in `src/agi/logic.rs`) writes those resources as AGI 2 files.

## Generated files

| File | Contents |
|---|---|
| `LOGDIR` | One 3-byte entry per logic: volume (4 bits) and offset (20 bits), big-endian |
| `PICDIR`, `VIEWDIR`, `SNDDIR` | Empty: there are no pictures, views or sounds yet |
| `VOL.0` | Every logic, each with a 5-byte header (`12 34`, volume, little-endian length) |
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

A room logic runs its `on enter` handler while the interpreter's new-room flag, `f5`, is set, which it is during the first cycle in a room:

```text
if (isset(f5)) {
    print(m1);          // print("...")
    quit(1);            // quit(): quit without asking
}
return();
```

Flag 200 is cleared when the game restarts, so a restart is a new game, as the [design](DESIGN.md#future-game-wide-initialization) requires. Each distinct message is stored once per logic.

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

Whether a message fits in a message window is not checked.

## Verification

Hello World (`tests/golden/hello`) was run on:

- **Interpreter 2.936** from the GOG release of *Space Quest II*, under DOSBox-X 2026.01.02 with only the interpreter files copied next to the generated data. The message window shows "Hello, World!", and pressing Enter returns to DOS.
- **ScummVM 2026.1.0** on the generated data alone, as a fan-made AGI game. The message window shows "Hello, World!", and pressing Enter quits.

`cargo test` compares the compiled Hello World with the golden files in `tests/golden/hello`. After an intended change to the output, regenerate them with `UPDATE_GOLDEN=1 cargo test`, and run the result on both interpreters again.
