# Inventory and typed commands on AGI 2

An investigation for M8 (#107), which adds object locations, an inventory and built-in typed commands (see [Objects, locations and inventory](../DESIGN.md#objects-locations-and-inventory) and [Built-in commands](../DESIGN.md#built-in-commands)). As earlier investigations did, it reads Sierra's recovered source for an older interpreter (<https://github.com/lanceewing/agi>, commit `3762f8a6aa99453c834ece98c2d905d26f15d26f`). That source predates 2.936, and its input routines (`USERIN.C`) are missing.

So the points that matter were also checked with a hand-assembled probe game on 2.936 in DOSBox-X and on ScummVM 2026.1.0 (see [The probe](#the-probe)). The probe has not been run on physical hardware yet; the M8 tutorial chapter will be.

## The OBJECT file

The interpreter loads the whole file and decrypts it from its first byte with the key `Avis Durgan` (`INIT.C`). The layout:

- **Header (3 bytes).** The length of the item table as a little-endian word, which is three times the number of items. Then the number of animated objects.
- **Item table.** One 3-byte entry per item: a little-endian name offset, counted from the start of the item table rather than the file, and the item's room.
- **Names.** NUL-terminated strings, after the table.

Item numbers are bytes, so there are at most 256 items. A command naming an item past the end of the table is error 23 (`OBJACT.C`). The table's end comes from item 0's name offset (`INIT.C`), and the inventory screen walks the table with a pointer and an `int` counter (`InvSelect` in `STATUS.C`), so nothing in the source limits a full table of 256.

**A full table.** A build of the probe with 256 items (`items256`) checked item 255, the last, on both interpreters:

- `get.room.v`, `has` and `obj.in.room` read its room correctly, starting in room 1;
- `get`, `drop` and `put` changed its room;
- the inventory screen listed it when carried;
- saving with it carried, dropping it and restoring brought it back carried;
- restarting returned it to room 1.

So the AGI target's limit of 255 managed objects, items 1 to 255, stands.

**Rooms.** `OBJECT.H` names room 0 `LIMBO` and room 255 `CARRYING`.

- `get` and `get.v` set an item's room to 255.
- `drop` sets it to 0.
- `put` and `put.v` set it to the value of a variable, not to a number in the command.
- `has` tests for 255.
- `obj.in.room(n, v)` tests the room against the value of variable `v`.
- `get.room.v` reads the room into a variable.

Nothing treats room 0 specially apart from `drop`. These commands do not check bounds in the tests (`DOTEST.ASM`).

**Restarting and saving.**

- Restarting reloads and decrypts the file again, so every item returns to its starting room (`RESTART.C`).
- Saving writes the whole item table, names included, and restoring reads it back (`RESTGAME.C`).

**Animated objects.** The header byte `N` gives `N + 1` animated-object slots. The last slot is for `add.to.pic`, so logic uses objects 0 to `N - 1` (`INIT.C`). The number of animated objects and the number of items are independent.

## The inventory screen

`status()` (`STATUS.C`) switches to the 40-column text screen, clears it, and shows:

- `You are carrying:` at the top;
- the names of the items in room 255, in item-number order, two to a row;
- `Press a key to return to the game`, while it waits for any key.

With nothing carried, it shows the built-in word `nothing`, not a game message. Back in the game, it restores the graphics screen from the picture buffer and redraws the status and input lines (`SCRACT.C`). The picture is not redrawn, and no `show.pic` is needed. Text written outside the picture buffer, such as by `display`, is lost.

**Limits that matter to a compiler.**

- **Name length.** The left name starts at column 1 and the right one ends at column 38, so names longer than 18 characters can run into each other.
- **Number of items.** Rows 2 to 23 hold 44 names. A 45th reaches the row the footer is printed on. The screen keeps at most 50 items, in a fixed table on the stack (`INV inv[50]`), with no scrolling. So that every set of carried objects fits, the AGI target allows at most 44 portable objects (objects with a `name`), whatever the number of managed objects. The 45th is a source-located error. A larger number would need run-time limits or an inventory screen of Questive's own, which is future work.
- **`%` in a name.** The name is passed to `printf` as its format, so a `%` in it is interpreted. The same reasoning applies as in [Percent signs on AGI 2](../DESIGN.md#percent-signs-on-agi-2).
- **Flag 13.** With flag 13 set, the screen becomes a chooser that writes the chosen item to `v25`. M8 leaves the flag clear.

## Typed input

**Input is off until the game turns it on.**

- Without `accept.input`, the probe showed no input line, and typing did nothing on either interpreter.
- With `accept.input`, typed text appears on the input line and Enter submits it.
- The state is kept in the saved data, so a restored game keeps it.

**Each cycle**, the interpreter clears the controllers, flag 2 (input received) and flag 4 (said matched) before reading input (`MAIN.C`). Parsing (`PARSE.C`) works as follows:

- **Splitting.** It lower-cases the line, deletes `'`, `` ` ``, `-` and `"`, and splits it into words at spaces and `,.?!();:[]{}`.
- **Unknown words.** Each word is looked up in `WORDS.TOK`. At the first unknown word, parsing stops, and `v9` is set to that word's position, counting from 1 and skipping ignored words. Flag 2 is set.
- **Known words.** Group 0 words are ignored. Every other known word is kept, at most 10 of them, and flag 2 is set if any were.
- **Empty lines.** An empty line, or one of ignored words only, leaves flag 2 clear. The probe confirmed that it gets no response.
- **`a` and `i`.** The single letters `a` and `i` are ignored unless `WORDS.TOK` lists them. Listing `i` in another group, as the probe did, makes it an ordinary word: `i` showed the inventory on both interpreters.
- **Stale `v9`?** On 2.936, a sentence of known words after one with an unknown word read `v9` as 0. Generated code should still read `v9` only when flag 2 is set.

**Line length.** An input line is at most 40 characters (`GAME.H`), which also limits how long a word can usefully be.

**`said()`** (`DOTEST.ASM`) compares the kept words with its arguments, position by position, and needs the same number of each. Two groups are special in its arguments:

- group 1 matches any single word;
- group 9999 matches the rest of the line.

`said()` does nothing if flag 2 is clear or flag 4 is set, and a match sets flag 4. So one sentence matches at most one `said()` in a cycle, and the commands that remain unmatched are those with flag 2 set and flag 4 clear.

The interpreter has no "I don't understand" of its own: the game prints its responses.

**Changing rooms.** When logic 0 returns because of `new.room`, the interpreter runs it again in the same cycle, after clearing flag 2, `v9` and the variables that record collisions (`MAIN.C`). Flag 4 is not cleared. A command typed in the cycle in which the room changes is therefore discarded: the new room's logic 0 sees no input, and the command is not matched again in the new room or in any later cycle. The probe confirmed this on both interpreters: when `look` changed rooms before commands were matched, the new room's entry saw flag 2 clear, and nothing else responded. Input is read once, at the start of a cycle, so a command typed in a cycle in which the room does not change is matched after the room's logic has run in full, including its entry on the first cycle in the room.

### WORDS.TOK

- **Letter index.** The file starts with 26 big-endian offsets, one for each letter from `a` to `z`; 0 means no words for that letter.
- **Entries.** Each entry has:
  - a byte counting the characters shared with the previous word;
  - the remaining characters, each XORed with `0x7F`, with bit 7 set on the last;
  - a big-endian group number.
- **Order and case.** Words are sorted, lower case, and start with a letter; later characters may be digits.
- **The end of the table.** The table ends with a 0 byte, as a scan stops at a shared-character count lower than the characters already matched.
- **`a` and `i`.** If no listed word starts with `a` or `i`, the source suggests the parser may not advance past those letters. Generated tables always list `a` (ignored) and `i` (the inventory command), so this does not arise.
- **Characters.** Input is lower-cased with the C library's ASCII conversion, and a word must start with `a` to `z`. Questive words are therefore ASCII letters and digits, starting with a letter, and case is ignored for ASCII letters only.
- **Length.** An input line holds 40 characters on 2.936, so a noun is only usable if `take ` or `drop ` and the noun fit. ScummVM 2026.1.0 stops taking characters at 38: with `take ` and a noun of 35 characters typed, it kept only the first 33 of the noun, and answered as for an unknown word, while 2.936 kept all 40 and took the object. The AGI target therefore limits words to 33 characters, and a noun of 33 characters was taken and dropped on both (see [Built-in commands](../agi-backend.md#built-in-commands)).
- **Groups.** Group numbers are 16 bits, but 0 (ignored), 1 (any word) and 9999 (rest of line) have meanings in `said()`. The backend numbers its groups from 2 and never uses 9999, so groups do not run out before other limits.
- **Size.** The letter index holds 16-bit offsets, so the file must stay under 64 KiB. `qvc` reports a source-located error at the word that would not fit, though a game would need thousands of words to reach it.

## Keys

`set.key(9, 0, c)` maps Tab to a controller, which logic 0 tests to call `status()`.

- **No built-in Tab.** Neither interpreter does anything with Tab when it is not mapped.
- **Typing is kept.** A mapped Tab is not typed into the input line: on both interpreters, typing `ta`, pressing Tab, closing the inventory and typing `ke shell` submitted `take shell`.
- **Duplicate mappings.** The key map is saved, and restarting does not clear it, so mapping keys again after a restart adds duplicates. The map holds 40 or 50 entries (`EVENT.H` and `GAME.AH` disagree), and further `set.key` commands are ignored once it is full. Keys mapped on the first start keep working once the map is full, but the map should not fill up.
- **Mapping once.** A build of the probe that maps its keys only when the restart flag, `f6`, is clear (`restart once`) showed that both interpreters keep the map across a restart.
  - On 2.936, Tab and F9 still worked after a restart, and after saving, restarting and restoring.
  - On ScummVM, they still worked after a restart, including after loading the save from the launcher with `--save-slot`, which runs the new game block before loading.

  Since #109, the backend maps its keys this way (see [Saving, restoring and restarting](../agi-backend.md#saving-restoring-and-restarting)).

## Positions

- `position` and `position.v` set an object's position without checking it. `get.posn` reads it (`POSITION.C`).
- Drawing an object calls `FindPosn`, which moves it to a nearby place where it can stand (see [Ego](../agi-backend.md#ego)). So the position of a dropped object should be read back with `get.posn` after it is drawn.
- Saving writes the whole animated-object table, and restoring draws the objects that were drawn again (`RESTGAME.C`, `RESTORE.C`).
- `new.room` keeps an object's position but not its drawn state (`NEWROOM.C`).

## Proposed representation

These are the backend choices for M8, subject to implementation:

- **Items.**
  - Every managed object gets an item, numbered from 1 in declaration order. Item 0 stays the placeholder `?` in room 0, as now.
  - An item's room is the room's logic number, 255 when carried and 0 when nowhere. These are the interpreter's own conventions, so the inventory screen, saving, restoring and restarting need no code of Questive's.
  - An object that cannot be carried has an item too, with an empty name. Being compile-time checked as never in room 255, it never appears in the inventory. Its starting room comes from the `OBJECT` file like any other item's.
  - Logical objects stay independent of item numbers in the frontend, as [Compiler architecture](../DESIGN.md#compiler-architecture) requires.
- **Rooms.** Room 255 would be indistinguishable from carried, so a game with managed objects can have at most 254 rooms. Other games keep the limit of 255.
- **Limits.** At most 255 managed objects (items 1 to 255), of which at most 44 portable, and at most 15 animated objects other than `ego`, decorative and managed together.
- **Positions.**
  - Each managed object with a view keeps its position in two variables of the backend's own, which are saved and restored like any variable. The new-game block in logic 0 sets them to the declared position.
  - The animated-object table also keeps positions across `new.room` and saves, and would save the variables. But it relies on interpreter internals that have not been tested, and the 15 animated objects bound the cost of the variables to 30.
- **Drawing.** Managed objects with views take animated-object numbers along with decorative ones, within the same limit of 15. On entry, after `ego` is drawn, each one in the room is set up as decorative objects are, positioned from its variables and drawn. `obj.in.room(n, v0)` tests its item against the current room. A move into or out of the current room draws or erases it at once.
- **Dropping.** `get.posn(o0, …)` gives `ego`'s position; the object is positioned there and drawn, and `get.posn` then records where `FindPosn` put it.
- **Input.**
  - A game with at least one object that has `words` or a `name` turns input on with `accept.input`, maps Tab, and handles commands in logic 0 after the current room's logic. Other games compile exactly as before.
  - The command words, the ignored words (`the`, `a`, `an`) and each object's words go in `WORDS.TOK`. Each object's words form one group, so `said()` tests are per object.
  - Unmatched input is answered from flag 2, flag 4 and `v9`.
  - Whether object handlers live in logic 0 or in a logic of their own is left to the implementation, which must report source-located errors for every limit: items, name length and characters, words, rooms and logic size.
- **Costs to measure on `phaistos`.** Logic 0's size, how quickly typed input responds, and how long the inventory screen takes to appear and close.

## The probe

A hand-assembled game written for this investigation. [`agi-inventory-input/probe.py`](agi-inventory-input/probe.py) writes it, and [its README](agi-inventory-input/README.md) describes the builds. It was run on Sierra's AGI 2.936 in DOSBox-X and on ScummVM 2026.1.0, but not yet on physical hardware.

- **Logic 0.** It turns input on, maps Tab to `status()`, and matches `said()` tests for `take`/`get`, `drop`, `inventory`/`i` and `look`, with the nouns `shell`/`seashell` and `candle`.
- **Items.** The `OBJECT` file holds a shell in room 1 and a candle in room 255.
- **Variants.** One build does not turn input on and does not map Tab. Another changes rooms when `look` is typed, before commands are matched. Another fills the `OBJECT` table with 256 items.

Results, the same on 2.936 in DOSBox-X and on ScummVM 2026.1.0 unless stated:

| Input | Result |
|---|---|
| `look` | Matched. |
| Enter on an empty line | No response: flag 2 clear. |
| `xyzzy` | Flag 2 set, flag 4 clear, `v9` = 1. |
| `look at` (`at` unknown) | `v9` = 2. |
| `take the shell` | Matched `take shell`, so `the` was ignored. |
| `the`, `a` | No response. |
| `shell take`, after `xyzzy` | Flag 2 set, flag 4 clear, `v9` = 0 (checked on 2.936). |
| Tab, with the shell and candle carried | The inventory screen lists both, two to a row. |
| Tab while typing | The inventory appears. The text already typed is kept, and no Tab is inserted. |
| `i`, `inventory` | Matched; the inventory screen appears. |
| `drop candle`, `drop shell`, then `inventory` | The screen shows `nothing`. |
| Any of these without `accept.input` or the Tab mapping | Nothing happens, and no input line appears. |
| `look`, in the build where it changes rooms | The new room's entry sees flag 2 clear; no other response. |
| `where`, `take last`, `put last`, `drop last`, Tab, save, restore and restart, in the build with 256 items | Item 255 behaves as any other item (see [A full table](#the-object-file)). |
