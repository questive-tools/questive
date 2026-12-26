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
