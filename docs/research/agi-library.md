# A library of verbs and traits on AGI 2

An investigation for M11 (#236), which gives Questive [a standard library](../DESIGN.md#the-standard-library). The library is written in Questive, so most of its cost is known from [verbs](agi-verbs.md) and [traits](agi-traits.md). What was not known is whether the language, as M10 left it, is enough to write one, what a game pays for the parts it imports and does not use, and what it pays for not writing its own.

[`agi-library/lib`](agi-library/lib) is a prototype: seven verbs and five traits, each in an ordinary source file that a game imports, as in `use lib::traits::lockable;`. It shows what the library could be, and is not the library, which is in [`std`](../../std) and has the same code as the prototype for these verbs and traits.

## Is the language enough?

Yes, for these. [`agi-library/port.py`](agi-library/port.py) moves tutorial chapter 11's game onto the prototype, with no change to the compiler:

| | Chapter 11 | With the prototype |
|---|---|---|
| Lines in the files that change | 341 | 243 |
| `VOL.0` | 14,189 bytes | 14,721 bytes |
| `WORDS.TOK` | 334 bytes | 358 bytes |

The game with the prototype does more: the chest and the door can also be closed and locked again. [Tutorial chapter 12](../tutorial/12-off-the-shelf/README.md) is the same change made with the finished library, and with more texts of its own: 275 lines, 15,168 bytes and 358 bytes. It was played on interpreter 2.936 in DOSBox-X and on ScummVM, with the same results:

- The chest was locked, unlocked, opened, closed, locked and opened again. It could not be locked while it was open. The book taken from it stayed with the player when it was opened again.
- The door did not let the player in until it was unlocked, with its own key, and opened. It was shut again in a game saved before that and restored.

Writing it showed four things:

- **A hook is easier to fill in than a method is to replace.** Chapter 11's chest replaces `open()`, and has to test `$open` itself so that a second call does nothing. Here `open()` makes that test, and then calls `self.opened()`, which is empty. The chest fills in only that. An empty method costs nothing.
- **A command and a change need a method each.** What the player's `open` does can be stopped by a lock, and what a story does cannot. So `on open` calls `try_open()`, which prints the messages and which `Lockable` replaces, and `open()` opens it and prints nothing. Without return values, one method cannot ask another whether to go on.
- **Traits that respond to the same verb have to build on each other.** If `Described` and `Openable` each had an `on examine`, an object with both would be an error. So `Openable` has `Described`, and replaces its method `describe()`. `LockedDoor` has `Openable` twice, through `Door` and `Lockable`, and that counts once.
- **A trait with a handler for a verb that is not declared is an error.** So each trait's file imports the verbs it responds to.

Three things about names and imports, tried with small games:

- A game can add a sentence to a verb that another file declares, but giving it a second `default` is an error.
- A game that declares a trait `Openable` of its own reopens the imported one, with no error.
- `Door` moves `ego` to a position, so importing it is an error where `ego` has no `view`, even if nothing is a door. The design [changes that](../DESIGN.md#checking-for-a-view): it is the only kind of error found that the rest of the game decides.

### Calling the methods from a game

[`agi-library/hooks.py`](agi-library/hooks.py) plays a game whose own commands call `open()`, `close()`, `lock()` and `unlock()`, and which prints which hooks ran, and in what order. On 2.936 in DOSBox-X and on ScummVM:

- `open()` on a locked chest called `unlocked()` and then `opened()`, once each, and printed nothing. Called again, it called neither. On a chest that was shut and not locked it called only `opened()`.
- `close()`, `lock()` and `unlock()` called their hooks once, and not again when nothing changed. `lock()` did nothing while the chest was open.
- A jar whose `unlocked()` locks it again stayed shut and locked.
- A case that replaces `try_unlock()` opened when it was unlocked with its key.

## What it costs

[`agi-library/cost.py`](agi-library/cost.py) compiles small games. It was written for the prototype, and now measures the finished library (#244). Every number is the same.

### Instead of writing it in the game

A game with one locked chest, which can be examined, opened, closed, locked and unlocked:

| | Logic 0 | Of it code | `WORDS.TOK` | Flags for its state |
|---|---|---|---|---|
| With the library | 1,651 bytes | 1,191 bytes | 180 bytes | 2 |
| The same code, written out in the game | 1,651 bytes | 1,191 bytes | 180 bytes | 2 |
| Written by hand, for this chest alone, with the same answers | 1,605 bytes | 1,145 bytes | 180 bytes | 2 |

**The first two games are the same, byte for byte,** in every file, so a library command also takes exactly as long as one written out. The one written by hand leaves out tests that the library's methods make in case something else calls them. It saves 46 bytes, and a few tests of flags for each command.

How long a command takes is therefore not a question about the library, but about how many verbs and objects a game has. That was measured for [verbs](agi-verbs.md): about 30 ms to find one of 10 verbs and 44 objects, at about the speed of an XT. It is paid only when the player enters a line.

### What is imported and not used

A game of one room, a key and one box without traits, with one module imported and nothing in it used:

| Imported | Logic 0 | `WORDS.TOK` |
|---|---|---|
| Nothing | 489 bytes | 115 bytes |
| `verbs::look` | 652 bytes | 130 bytes |
| `verbs::examine` | 748 bytes | 136 bytes |
| `verbs::open` | 673 bytes | 122 bytes |
| `verbs::close` | 693 bytes | 130 bytes |
| `verbs::lock` | 746 bytes | 129 bytes |
| `verbs::unlock` | 746 bytes | 131 bytes |
| `verbs::traverse` | 737 bytes | 135 bytes |
| All seven verbs | 1,336 bytes | 206 bytes |
| `traits::described` | 748 bytes | 136 bytes |
| `traits::openable` | 930 bytes | 158 bytes |
| `traits::door` | 1,034 bytes | 177 bytes |
| `traits::lockable` | 1,172 bytes | 179 bytes |
| `traits::locked_door` | 1,276 bytes | 198 bytes |

It is all for the verbs: their sentences, their responses, and, once for any number of them, the code that finds what a line means. **A trait that no object has costs nothing:** importing `traits::described` costs the same as the verb it imports. A game that imports no more verbs than it needs saves up to 700 bytes.

### For each object

With every module imported, each more box adds this much code to logic 0, compared with 99 bytes for one that only has words:

| Trait | Code for each more |
|---|---|
| `Described` | 114 bytes |
| `Openable` | 222 bytes |
| `Door` | 267 bytes |
| `Lockable` | 369 bytes |
| `LockedDoor` | 414 bytes |

A logic can have 64 KiB, so a game can have many. Methods are copied to each place that calls them, and `Lockable` calls several from its handlers. `$open` and `$locked` take one of the interpreter's 256 flags each, for each object.

Nothing here has been run on physical hardware.

## Conclusion

Write the library in Questive, with a module for each verb and each trait. No new language feature is needed for these. The compiler needs a way to find the modules, a check for a game's trait that would join one of the library's by accident, and to leave what needs `ego`'s `view` until an object has the trait.

A declared verb should stay, even if nothing answers it: `open rock` is then answered "You can't open that.", and without the verb it would be "I don't understand that word." The way to leave a verb out is not to import it.
