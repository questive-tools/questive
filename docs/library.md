# The standard library

`qvc` comes with a small library, written in Questive: verbs and traits that most adventure games would otherwise declare for themselves. This page describes what each module gives a game. [The design](DESIGN.md#the-standard-library) says why it is as it is, and what is still to come.

A game imports each module that it wants, and nothing is imported by itself:

```text
use std::traits::described;
use std::verbs::look;

object ego {
    location = beach;
}

object boat : Described {
    words = "boat";
    location = beach;
    description = "It is an old rowing boat, with a hole in it.";
}

room beach {
    on look {
        print("The tide is out. A boat lies on the sand.");
    }
}
```

The player can now type `look`, `look around`, `examine boat` and `look at the boat`.

Each module is a file that you can read, with `qvc --print-std std::verbs::look`, or in [`std`](../std). To change more than a game can replace, write the library to a directory with `qvc --export-std my-stdlib`, edit it, and compile with `--std-dir my-stdlib`.

The library can change with any version of `qvc` until the first stable release.

## Verbs

| Module | Sentences | Answer, if nothing else answers |
|---|---|---|
| `std::verbs::look` | `look`, `look around` | You see nothing unusual. |
| `std::verbs::examine` | `examine <object>`, `look at <object>` | You see nothing special about it. |
| `std::verbs::open` | `open <object>` | You can't open that. |
| `std::verbs::close` | `close <object>`, `shut <object>` | You can't close that. |
| `std::verbs::unlock` | `unlock <object> with <held>` | That doesn't work. |
| `std::verbs::lock` | `lock <object> with <held>` | That doesn't work. |
| `std::verbs::traverse` | `enter <object>`, `go through <object>` | You can't go in there. |

Each module declares one verb, which has the last part of the module's name. `<held>` is something the player carries, so a key has to be taken before it can be used.

**To answer differently,** use `on VERB` in an object, a room or an area, as `beach` does above. An answer can end with `default();` to print the library's too.

**To add a sentence,** reopen the verb:

```text
verb traverse {
    grammar = "climb <object>";
}
```

**To change the answer for the whole game,** declare the verb yourself instead of importing it, or use a library of your own. A verb has one `default`, so a game cannot give a library verb another.

## Traits

A trait's module imports the verbs that the trait responds to, and the other traits it has.

An object can replace any property, handler or method that a trait gives it. The library's handlers only call a method, so it is best to replace the method: that also changes what happens when something else calls it, and the new one can call the library's, as in `Described::describe();`.

A game cannot reopen a library trait. To give several objects the same changes, declare a trait with another name that has the library's:

```text
trait Humming : Described {
    method describe() {
        Described::describe();
        print("It is humming.");
    }
}
```

### `Described`

`std::traits::described`, which imports `std::verbs::examine`. Something with a description, which the player can examine.

| | | |
|---|---|---|
| Property | `description` | A string, which each object has to give. |
| Method | `describe()` | Prints the description. |
| Responds to | `examine` | Calls `describe()`. |

### `Openable`

`std::traits::openable`, which imports `std::verbs::open`, `std::verbs::close` and `std::traits::described`. Something that opens and closes. It has `Described` too, so it needs a `description`.

| | | |
|---|---|---|
| State | `$open` | Whether it is open. It starts as `false`. |
| Property | `open_text` | What the player is told when it is open: "It is open." |
| Property | `shut_text` | The same when it is shut: "It is shut." |
| Property | `opens_text` | What the player is told when they open it: "You open it." |
| Property | `closes_text` | The same when they close it: "You close it." |
| Method | `open()` | Opens it, and prints nothing. |
| Method | `close()` | Closes it, and prints nothing. |
| Method | `opened()` | Does nothing. It is called when it has been opened. |
| Method | `closed()` | Does nothing. It is called when it has been closed. |
| Method | `try_open()` | Opens it for the player, or says that it is open. |
| Method | `try_close()` | Closes it for the player, or says that it is shut. |
| Method | `describe()` | Prints the description, and whether it is open. |
| Responds to | `open` | Calls `try_open()`. |
| Responds to | `close` | Calls `try_close()`. |

- **To say something else,** give the object its own text, as in `opens_text = "The lid creaks open.";`.
- **To make something else happen,** fill in `opened()` or `closed()`. Each is called once for each change, whoever makes it, and just after it.
- **To open it as part of the story,** call `open()`, as in `hatch.open();`. It does nothing if it is open already. Since it prints nothing, say what happens yourself.
- **To make it start open,** write `$open = true;` in the object.

Assigning `$open` as the game runs, as in `hatch.$open = true;`, changes it without calling `opened()`.

### `Lockable`

`std::traits::lockable`, which imports `std::verbs::unlock`, `std::verbs::lock` and `std::traits::openable`. Something that opens, closes, and has a lock. It has everything that `Openable` has, and:

| | | |
|---|---|---|
| State | `$locked` | Whether it is locked. It starts as `true`. |
| Property | `key` | The object that locks and unlocks it, which each object has to give. |
| Property | `locked_text` | What the player is told when it is locked: "It is locked." |
| Property | `unlocked_text` | The same when it is not: "It is not locked." |
| Property | `unlocks_text` | What the player is told when they unlock it: "You unlock it." |
| Property | `locks_text` | The same when they lock it: "You lock it." |
| Property | `must_shut_text` | What they are told when they try to lock it while it is open: "You have to close it first." |
| Method | `unlock()` | Unlocks it, and prints nothing. It stays shut. |
| Method | `lock()` | Locks it, and prints nothing. It does nothing while it is open. |
| Method | `open()` | Unlocks it if it is locked, opens it, and prints nothing. |
| Method | `unlocked()` | Does nothing. It is called when it has been unlocked. |
| Method | `locked()` | Does nothing. It is called when it has been locked. |
| Method | `try_open()` | Opens it for the player, or says that it is locked or open. |
| Method | `try_unlock()` | Unlocks it for the player, or says that it is not locked. |
| Method | `try_lock()` | Locks it for the player, or says why not. |
| Responds to | `unlock`, with `key` | Calls `try_unlock()`. |
| Responds to | `lock`, with `key` | Calls `try_lock()`. |

This is a chest with a book in it. An object cannot be inside another, so the book is nowhere until the chest is opened:

```text
use std::traits::lockable;

object ego {
    location = cave;
}

object iron_key {
    words = "key";
    name = "an iron key";
    location = ego;
}

object logbook {
    words = "book", "logbook";
    name = "a logbook";
}

object chest : Lockable {
    words = "chest";
    location = cave;
    description = "It is an old sea chest, bound with iron.";
    key = iron_key;
    opens_text = "The lid creaks open.";

    method opened() {
        if logbook.is_nowhere() {
            logbook.move_to(cave);
            print("A book slides out onto the floor of the cave.");
        }
    }
}

room cave {}
```

- **The player has to carry the key.** With another key, the answer is that of the verb: "That doesn't work."
- **It is never both open and locked.** So one that starts open needs both `$open = true;` and `$locked = false;`, and so does one that the game opens by assigning them.
- **When `open()` unlocks it,** `unlocked()` is called first, and then `opened()`. If `unlocked()` locks it again, it stays shut.
- **To open it as soon as the player unlocks it,** replace `try_unlock()`. `unlocked()` cannot call `self.open()`, as `open()` calls `unlock()`.

```text
method try_unlock() {
    Lockable::try_unlock();

    if !$open {
        self.try_open();
    }
}
```
