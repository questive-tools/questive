# Verbs and sentences on AGI 2

An investigation for M9 (#209), which lets authors declare verbs (see [Verbs](../DESIGN.md#verbs)). It builds on [Inventory and typed commands on AGI 2](agi-inventory-input.md), which describes `said()`, `WORDS.TOK` and the flags of typed input.

Everything here was run with a hand-assembled probe, [`agi-verbs/probe.py`](agi-verbs/probe.py), on interpreter 2.936 in DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. The top of the file says how to run it. Nothing has been run on physical hardware.

## Finding the object before the verb

Today `qvc` writes one `said()` for each built-in command and object: `take shell`, `drop shell`, `take candle` and so on. With verbs of the author's own, that grows as verbs times objects.

The alternative finds the object first, whatever the verb, and then the verb, whatever the object:

1. For each object, `said(1, NOUN, 9999)` tests whether the second word is its noun. Group 1 matches any word, and 9999 the rest of the line, which may be nothing. If it matches, the object's number is kept in a variable, and **flag 4 is cleared**, since `said()` does nothing once it is set.
2. For each sentence, a `said()` with group 1 in place of each object, such as `said(UNLOCK, 1, WITH, 1)`, finds the verb. It is tried only if an object was found at each of those places. The test of the kept variables comes before the `said()` in the same `if`, so the interpreter does not run the `said()` when it fails.

**It works on both interpreters.** After flag 4 is cleared, `said()` matches the same line again, any number of times. The probe looks for objects as the 2nd, 3rd and 4th words, and both interpreters gave the same results for each line:

| Typed | Sentence found | Objects found, by position |
|---|---|---|
| `look` | `look` | none |
| `look at the shell` | `look at` any | 3rd: shell |
| `unlock` | `unlock` | none |
| `unlock chest` | `unlock` any | 2nd: chest |
| `unlock the chest with the key` | `unlock` any `with` any | 2nd: chest, 4th: key |
| `unlock key with shell` | `unlock` any `with` any | 2nd: key, 4th: shell |
| `pick up the light` | `pick up` any | 3rd: lamp |
| `light light` | `light` any | 2nd: lamp |
| `light shell` | `light` any | 2nd: shell |
| `look shell` | `look` any | 2nd: shell |
| `look around` | `look around` | none |
| `turn around` | `turn around` | none |
| `turn shell` | `turn` any | 2nd: shell |
| `open chest with care` | `open` any `with care` | 2nd: chest |
| `open chest with key` | `open` any `with` any | 2nd: chest, 4th: key |
| `shut chest with care` | `shut` any `with care` | 2nd: chest |
| `shut chest with key` | `shut` any `with` any | 2nd: chest, 4th: key |
| `unlock chest with` | none | 2nd: chest |
| `look at xyzzy` | none | none; `v9` is 3 |
| `shell key` | none | 2nd: key |
| `look look look key` | none | 4th: key |

- **One word can be a verb and a noun.** `light` is in one group, used both as the verb and as the lamp's noun. Its place in the sentence tells them apart.
- **A sentence with an object does not hide one with a word there.** Group 1 matches `around` too, so without the test in step 2, `said(LOOK, 1)` would match `look around` and set flag 4, and `said(LOOK, AROUND)` would never be tried. With the test, the order does not matter: the probe tries `look` any before `look around`, and `turn around` before `turn` any, and the same for a second object with `open` and `shut`.
- **Unknown words count as words.** Without that test, `look at xyzzy` matched `said(LOOK, AT, 1)` on both interpreters. With it, no sentence matches, and `v9` gives the position of the unknown word. `v9` should still be checked first, since it decides the response.
- **Where an object is** can be read from its number. `get.room.v` reads the room of the item a variable names, 255 when it is carried, so one test does for every object. The probe read 255 for the key, 1 for the shell and 0 for the chest.

## Cost

For 10 verbs of one object each, and 44 objects, with a line that only the last test matches, so that every test is made. Flag 4 is cleared before each line, as the interpreter does for a typed one. The time is on 2.936 in DOSBox-X at `cycles=300`, about the speed of an XT, from the interpreter's clock in whole seconds:

| | Code for the tests | Time |
|---|---|---|
| Each verb with each object | 7,040 bytes | 17 seconds for 100 lines: about 170 to 180 ms a line |
| The object, then the verb | 908 bytes | 7 seconds for 250 lines: about 28 to 32 ms a line |

A cycle takes 100 ms at normal speed. So trying every pair would take almost two cycles at each command, and finding the object first about a third of one. Each further position at which a sentence can have an object adds a test for each object. The cost is paid only when the player enters a line.

An emulator's cycle count is not a measurement of a real XT.

## Representation

What the implementation follows (see [Verbs](../agi-backend.md#verbs) in the AGI backend). Handlers in objects, rooms and areas are still to come:

- **Games without verbs** of their own, or handlers for commands in rooms and areas, keep today's code, and compile to the same files.
- **Matching** happens in logic 0 before the room's logic is called, and keeps the verb and the objects in variables. It only says which sentence was typed. Where the objects are is tested just before the command runs, after the room's shortcuts and its other handlers, which can move them. Handlers in rooms and areas need the room's bindings, so they run in the room's logic, after its entry code and its shortcuts. Handlers in objects and a verb's default run in logic 0 after it, as `on take` does now.
- **Changing rooms.** `new.room` clears flag 2, and logic 0 runs again from the start. It must clear the kept verb whenever flag 2 is clear, so that a command is not run in the next room.
- **Groups.** Each word used both in a sentence and as a noun, or by several sentences, needs a group of its own. An object whose words are in several groups needs a test for each.
