# Questive tutorial

Each chapter is a small, complete game that you can compile and play, introducing a few language features at a time. The tutorial teaches by example; [the design document](../DESIGN.md) describes the language in more detail.

Chapter 1 is a standalone Hello World. From chapter 2 on, the chapters build one adventure, set on Gull Island and its lighthouse: each chapter extends the previous chapter's game, and keeps a complete copy of it, with its pictures and views, that compiles on its own.

| Chapter | Features | Targets |
|---|---|---|
| [1. Hello, World!](01-hello-world/README.md) | `ego` and its starting `location`, rooms, `on enter`, `print`, `quit`, comments | AGI 2 |
| [2. A Room of Your Own](02-a-room-of-your-own/README.md) | `picture` declarations, a room's `picture`, resource files and paths | AGI 2 |
| [3. Meet Ego](03-meet-ego/README.md) | `view` declarations, `ego`'s `view` and starting `x` and `y`, integers, walking, priority and control lines, Alt+Z | AGI 2 |
| [4. A World to Explore](04-a-world-to-explore/README.md) | Room exits: `north`, `south`, `east` and `west`, moving between rooms | AGI 2 |
| [5. The Turning Tide](05-the-turning-tide/README.md) | `var` and `let` bindings, integers and booleans, arithmetic, assignment, showing values in messages, `if` and `else`, comparisons and conditions, saving, restoring and restarting | AGI 2 |
| [6. Out of Sight](06-out-of-sight/README.md) | Bindings in handlers and blocks, standalone blocks, `let` from run-time values, shadowing | AGI 2 |
| [7. Into the Caves](07-into-the-caves/README.md) | Areas, nested areas, area bindings and how long they last, area `on enter` and `on exit`, choosing a room's picture with `on draw` and `picture = NAME;` | AGI 2 |
| [8. Charting the Island](08-charting-the-island/README.md) | Splitting a game into files with `use`, import order, resource paths relative to their file, reopening areas and rooms, adding handlers to them | AGI 2 |
| [9. A Light to Carry](09-a-light-to-carry/README.md) | Managed and unmanaged objects, `location`, `name` and `words`, placed objects, typing `take`, `drop` and `inventory`, Tab, `on take` and `default()`, `ego.has`, `is_nowhere`, `move_to` and `remove` | AGI 2 |
| [10. The Keeper's Logbook](10-the-keepers-logbook/README.md) | The game's own commands with `verb`, `grammar` and `default`, `<object>` and `<held>`, verbs with two objects, objects, rooms and areas that respond, scenery, adding sentences to `take` and `drop` | AGI 2 |
| [11. Under Lock and Key](11-under-lock-and-key/README.md) | Traits, objects with state of their own, reading it with `chest.$open`, properties for each object to fill in, `self`, methods, replacing a trait's method and calling it with `Locked::open()` | AGI 2 |
| [12. Off the Shelf](12-off-the-shelf/README.md) | The standard library: importing it with `use std::...;`, listing and reading its modules, its traits for things that open, locks and doors, filling in hooks, and answering in the game's own way | AGI 2 |
| [13. A Word with the Locals](13-a-word-with-the-locals/README.md) | A character as two objects, one to name and one to draw, kept together; an object that walks, with `walk_to` and `on walk_end`; `talk` and `give`, answers that depend on what has happened, trading, and giving one trait to several things | AGI 2 |
| [14. A Light in the Dark](14-a-light-in-the-dark/README.md) | Finishing a game: a puzzle of several steps in any sensible order, checking before using things up, things left behind, a verb for a shorter sentence, a closing room, and playing on after the ending | AGI 2 |

Standalone examples, outside the chapters, show other workflows. [The lighthouse keeper](../examples/lighthouse-keeper/README.md) builds its characters' views from PNG frames drawn in a paint program. [The gull's feather](../examples/the-gulls-feather/README.md) changes `ego`'s view as the game runs, with `ego.set_view`. [Keyboard shortcuts](../examples/keyboard-shortcuts/README.md) gives the player function keys that run the game's own code, with `on key`. [Postcards from the island](../examples/postcards/README.md) steps through rooms with a key, and moves the player home when an object is taken, with `ego.move_to`. [The stowaway](../examples/the-stowaway/README.md) stands in a pose that is not part of his walk, with `walk_from`. [The squall](../examples/the-squall/README.md) blows a sailor over and lets him get up before the player can walk him again, with `ego.walk`, `ego.play` and `with ego.suspend_control`, while a gull patrols the sky, with `walk_to`. [The crab](../examples/the-crab/README.md) knocks him over when they touch, with `on touch`. [The keeper's chest](../examples/the-keepers-chest/README.md) understands commands of the author's own, with `verb`. [The two lamps](../examples/the-two-lamps/README.md) are lit and blown out separately, with variables declared in objects. [The night watch](../examples/the-night-watch/README.md) says once what its lamps have in common, with `trait`. [The lighthouse stores](../examples/the-lighthouse-stores/README.md) have two locks that work alike and differ in their keys, with `property` in a trait. [The lamplighter](../examples/the-lamplighter/README.md) lights three lamps, each in its own way, with `method`.

## Before you start

You need the `qvc` compiler. With [Rust](https://www.rust-lang.org/tools/install) installed, install it from the root of this repository:

```sh
cargo install --locked --path .
```

This builds `qvc` and installs it in Cargo's `bin` directory: `~/.cargo/bin` on Linux and macOS, or `%USERPROFILE%\.cargo\bin` on Windows. Installing Rust with rustup normally puts that directory on your `PATH`. Check that the compiler runs:

```sh
qvc --version
```

Each chapter's commands are run from that chapter's directory. For chapter 1, starting from the root of the repository:

```sh
cd docs/tutorial/01-hello-world
```

To play a compiled game you need an AGI interpreter: either [ScummVM](https://www.scummvm.org/), or Sierra's original DOS interpreter, for example under [DOSBox-X](https://dosbox-x.com/). Questive does not include Sierra's interpreter. Its files come from an AGI game you own, and must not be redistributed.

Every chapter is compiled by `cargo test`, so the examples keep working as the compiler changes.

## Prebuilt games

CI compiles every chapter on each run and uploads the result as the `tutorial-games` artifact, which you can download from the run's summary page on GitHub. It has a directory per chapter, such as `01-hello-world/`, holding that chapter's AGI files, ready to play in ScummVM or to copy next to an interpreter, as the chapter describes. It contains only the generated game data, never interpreter files.
