# 9. A Light to Carry

Until now, you lit a candle every time you went into the caves, without ever finding one. In this chapter, the candle is a thing in the game: it lies beside the rock pool in the cove, and the caves are only lit if you carry it into them. It burns down as you explore, and when it has burned away, the sea brings another. There is a seashell on the beach too, to pick up and put down again.

This chapter is about objects you can take and drop: declaring them and where they start, the commands the player types to take, drop and list them, handlers that change what taking does, and scripts that test and move objects.

Target: AGI 2.

## The game

The game is in six files: chapter 8's five, with `world/things.qv` added.

| File | What it holds |
|---|---|
| [`island.qv`](island.qv) | The main file: `ego`, `$stages`, and the `use` lines that import the others |
| [`art/resources.qv`](art/resources.qv) | The pictures and views, beside their files, now with the shell's and the candle's |
| [`world/island.qv`](world/island.qv) | The crab and the gulls, and the island with the beach and the cove |
| [`world/things.qv`](world/things.qv) | The seashell and the candle, and the new candle that washes up in the cove |
| [`world/caves.qv`](world/caves.qv) | The caves, lit only if you carry the candle into them |
| [`world/chart.qv`](world/chart.qv) | The chart, added to the island, the caves and their rooms |

[`island.qv`](island.qv):

```text
// Chapter 9 of the tutorial: a light to carry. The game of chapter 8, with
// things to take and drop: a seashell on the beach, and the candle that
// lights the caves, which you now have to find and carry.
// This is the main file, which you give to qvc. It imports the others with
// use, and each file's declarations take their place at its first use.

object ego {
    location = beach;
    view = ego_view;
    x = 80;
    y = 140;
}

// The pictures and views, in art/resources.qv.
use art::resources;

// The tide goes round four stages: 0 is low, 1 rising, 2 high and 3
// falling. This is true everywhere, so it is a global binding. It is
// declared before the island, which uses it.
let $stages = 4;

// The island, with the beach and the cove, the things you can carry, and
// then the caves, which need the candle.
use world::island;
use world::things;
use world::caves;

// The chart, which adds to the island and its rooms.
use world::chart;
```

[`art/resources.qv`](art/resources.qv):

```text
// The pictures and views of Gull Island. Each file is in this directory,
// beside this file: a resource's file is found relative to the source file
// that declares it.

picture beach_picture {
    file = "beach.agp";
}

picture cove_picture {
    file = "cove.agp";
}

picture cave_mouth_picture {
    file = "cave_mouth.agp";
}

picture dark_cave_mouth_picture {
    file = "dark_cave_mouth.agp";
}

picture pool_picture {
    file = "underground_pool.agp";
}

picture dark_pool_picture {
    file = "dark_underground_pool.agp";
}

view ego_view {
    file = "ego.agv";
}

view crab_view {
    file = "crab.agv";
}

view gull_view {
    file = "gull.agv";
}

view shell_view {
    file = "shell.agv";
}

view candle_view {
    file = "candle.agv";
}
```

[`world/island.qv`](world/island.qv):

```text
// Gull Island: its creatures, and the beach and the cove. The tide uses
// $stages, which is declared in island.qv before this file is imported.

// The crab in the rock pool. It is only shown when it is found.
unmanaged object crab {
    view = crab_view;
}

// Gulls in the sky. They share a view, and start their flapping at
// different points, so the flock does not flap in unison.
unmanaged object gull_1 {
    view = gull_view;
}

unmanaged object gull_2 {
    view = gull_view;
}

unmanaged object gull_3 {
    view = gull_view;
}

unmanaged object gull_4 {
    view = gull_view;
}

unmanaged object gull_5 {
    view = gull_view;
}

unmanaged object gull_6 {
    view = gull_view;
}

// Gull Island. Its bindings are kept while you are anywhere on the island.
area island {
    var $tide = 0;
    var $beach_visits = 0;
    var $found_crab = false;

    // The gulls nesting on the headland.
    var $gulls = 3;

    // How many times you have been into the caves.
    var $cave_trips = 0;

    room beach {
        picture = beach_picture;
        east = cove;

        on enter {
            $beach_visits += 1;

            // A few more gulls come back to the headland each time, up to
            // 20. $returning is only needed here, so it lives in a block of
            // its own.
            {
                let $returning = $beach_visits % 3 + 1;
                if $gulls < 18 {
                    $gulls += $returning;
                }
            }

            // The more gulls there are, the more you see over the headland.
            // They are shown before any message, so that they are there as
            // soon as you arrive.
            gull_1.show(110, 28);
            gull_2.show(148, 20);
            if $gulls >= 6 {
                gull_3.show(96, 16);
                gull_4.show(116, 10);
            }
            if $gulls >= 12 {
                gull_5.show(100, 38);
                gull_6.show(147, 34);
            }

            if $beach_visits == 1 {
                print("You are on a sandy beach on Gull Island. Above you, the old lighthouse stands on its headland.");
            } else {
                print("You are back on the beach, for visit number $beach_visits. Above you, the lighthouse keeps watch from its headland.");
            }

            // At high tide the waves drive the gulls up onto the headland, and
            // they make twice the noise.
            var $noise = $gulls;
            if $tide == 2 {
                $noise *= 2;
            }
            if $noise < 6 {
                print("A few gulls wheel over the headland: you count $gulls.");
            } else if $noise < 12 {
                print("Gulls crowd the ledges of the headland, calling to each other. You count $gulls.");
            } else {
                print("The headland is white with $gulls gulls, and their cries drown out the sea.");
            }
        }
    }

    room cove {
        picture = cove_picture;
        west = beach;
        east = cave_mouth;

        // The cliff hides half of the headland from the cove. In the cove,
        // $gulls means the gulls you can see from here: this binding hides
        // the island's $gulls, which its initializer uses and does not
        // change.
        let $gulls = $gulls / 2;

        // Worked out afresh each time you come into the cove.
        var $pool_covered = $tide == 2;
        let $crab_appears = $tide == 3 && !$found_crab;

        on enter {
            // The crab and the gulls are shown first, so that they are there
            // as soon as you arrive, before any message.
            if $crab_appears {
                $found_crab = true;
                crab.show(104, 128);
            }

            // The same gulls as on the beach, over the cliff. Here, $gulls is
            // the cove's: the ones you can see from the cove.
            gull_1.show(30, 26);
            if $gulls >= 3 {
                gull_2.show(60, 16);
            }
            if $gulls >= 6 {
                gull_3.show(80, 30);
            }

            if $tide == 0 {
                print("The tide is out. The cove is wide and quiet, and the rock pool is full and still.");
            } else if $tide == 1 {
                print("The tide is coming in. Waves run up the sand towards the rock pool.");
            } else if $pool_covered {
                print("The tide is high. The sea has covered the rock pool, and laps at the foot of the steps.");
            } else {
                print("The tide is going out. The rock pool shows again, brimming with fresh water.");
            }

            if $crab_appears {
                print("Something moves at the edge of the rock pool: a small crab, waving its claws.");
            }

            if $gulls < 3 {
                print("A gull drifts over the top of the cliff.");
            } else if $gulls < 6 {
                print("Gulls glide over the top of the cliff, from the headland beyond: you can see $gulls of them from here.");
            } else {
                print("Gulls stream over the top of the cliff in a noisy cloud: you can see $gulls of them from here.");
            }

            $tide = ($tide + 1) % $stages;
        }
    }
}
```

[`world/things.qv`](world/things.qv):

```text
// The things you can carry on Gull Island: a seashell on the beach, and a
// stub of candle in the cove, which lights your way in the caves.

// A seashell, lying on the beach. Its name is what the inventory shows, its
// words are what you can type for it, and its view, x and y draw it on the
// sand.
object shell {
    name = "a seashell";
    words = "shell", "seashell";
    location = beach;
    view = shell_view;
    x = 40;
    y = 150;

    // Taking the shell does what take always does, and then says more.
    on take {
        default();
        print("You turn the shell over in your hand, and wonder what lived inside it.");
    }
}

// A stub of candle beside the rock pool in the cove. The caves are dark
// unless you carry it into them.
object candle {
    name = "a stub of candle";
    words = "candle", "stub";
    location = cove;
    view = candle_view;
    x = 128;
    y = 152;
}

// The candle burns down in the caves, and when it is gone, the sea brings
// another.
area island {
    // How many more visits to the underground pool the candle will last.
    var $candle_left = 3;

    room cove {
        // Runs after the cove's on enter in world/island.qv. The new candle
        // is put beside the rock pool again: move_to(cove) alone would keep
        // the position the last one had, wherever you dropped it.
        on enter {
            if candle.is_nowhere() {
                $candle_left = 3;
                candle.move_to(cove, 128, 152);
                print("A fresh stub of candle has washed up beside the rock pool.");
            }
        }
    }
}
```

[`world/caves.qv`](world/caves.qv):

```text
// The caves under the headland. They use the island's bindings, so this
// file imports the island first, and the things, for the candle and how
// long it will last. A use path starts from the directory of the main file,
// island.qv, so it is world::island here too, not island. The main file has
// imported both already, so these uses add nothing.
use world::island;
use world::things;

// The caves are in the island, so this declares the island again, which
// reopens it: it is the same island as in world/island.qv, with the same
// bindings.
area island {
    // The caves under the headland, reached from the cove. They are in the
    // island, so they can use its bindings. Each cave is lit if you carry
    // the candle when you come into it: ego.has(candle) tests whether you
    // do. Dropping the candle, or taking it, in a cave changes nothing until
    // you next come into one; only the candle going out darkens the pool at
    // once.
    area caves {
        // Runs each time you go into the caves from the cove, before the
        // room's own on enter.
        on enter {
            $cave_trips += 1;
            if !ego.has(candle) {
                print("You step into the dark, with nothing to light your way.");
            } else if $cave_trips == 1 {
                print("You light your stub of candle, and step into the dark.");
            } else {
                print("You light your candle for trip $cave_trips into the caves, and step into the dark again.");
            }
        }

        // Runs each time you leave the caves, while you are still in the
        // cave.
        on exit {
            if ego.has(candle) {
                print("You blow out your candle, and step out into the daylight.");
            } else {
                print("You stumble out into the daylight, blinking.");
            }
        }

        room cave_mouth {
            west = cove;
            east = underground_pool;

            // Chooses the picture before the cave mouth is shown: lit by the
            // candle, or only by the daylight from the cove.
            on draw {
                if ego.has(candle) {
                    picture = cave_mouth_picture;
                } else {
                    picture = dark_cave_mouth_picture;
                }
            }

            on enter {
                if ego.has(candle) {
                    print("Daylight from the cove falls on the walls of the cave. A passage leads on into the dark.");
                } else {
                    print("Without a light, only the daylight from the cove shows you the way out.");
                }
            }
        }

        room underground_pool {
            picture = pool_picture;
            west = cave_mouth;

            // The pool is dark from the start if you have no candle.
            on draw {
                if !ego.has(candle) {
                    picture = dark_pool_picture;
                }
            }

            on enter {
                // Whether the candle was lighting your way when you came in.
                let $was_lit = ego.has(candle);

                // The candle burns down each time you come to the pool, and
                // when it has burned away, it is gone: remove() takes it out
                // of the game, and out of your inventory.
                if $was_lit {
                    $candle_left -= 1;
                    if $candle_left == 0 {
                        candle.remove();
                    }
                }

                if !ego.has(candle) {
                    if $was_lit {
                        // The pool goes dark in front of you.
                        picture = dark_pool_picture;
                        print("Your candle gutters and goes out, and nothing is left of it but a puddle of wax. In the dark, you hear water lapping.");
                    } else {
                        print("It is pitch dark. Somewhere in front of you, water laps against the rock.");
                    }
                } else {
                    // The pool is joined to the sea, and rises with the tide.
                    if $tide == 2 {
                        print("The sea has found a way in: the pool is brimming, and rises and falls with the waves.");
                    } else {
                        print("A still, black pool fills the cavern. Drops of water fall into it from the roof.");
                    }
                    if $candle_left == 1 {
                        print("Your candle is burning low.");
                    }
                }
            }
        }
    }
}
```

[`world/chart.qv`](world/chart.qv):

```text
// The chart of Gull Island that you draw as you explore it. This file adds
// to the island, its caves and their rooms, which are declared in the other
// files in world: declaring an area or a room again reopens it. A handler
// here runs after the one declared before it for the same room or area, so
// you chart a place after it has been described.

area island {
    // The places you have charted, and how many.
    var $charted = 0;
    var $beach_charted = false;
    var $cove_charted = false;
    var $cave_mouth_charted = false;
    var $pool_charted = false;
    var $chart_done = false;

    room beach {
        on enter {
            if !$beach_charted {
                $beach_charted = true;
                $charted += 1;
                print("You sketch the beach and the headland on your chart. Places charted: $charted of 4.");
            }
        }
    }

    room cove {
        on enter {
            if !$cove_charted {
                $cove_charted = true;
                $charted += 1;
                print("You add the cove and its rock pool to your chart. Places charted: $charted of 4.");
            }
        }
    }

    // The caves are reopened inside the island, where they were first
    // declared.
    area caves {
        // Runs when you leave the caves, after the on exit in
        // world/caves.qv.
        on exit {
            if $charted == 4 && !$chart_done {
                $chart_done = true;
                print("Back in the daylight, you look over your chart. Gull Island is charted, from the beach to the underground pool.");
            }
        }

        // You can only chart the caves by the light of your candle.
        room cave_mouth {
            on enter {
                if !$cave_mouth_charted && ego.has(candle) {
                    $cave_mouth_charted = true;
                    $charted += 1;
                    print("By the light of your candle, you draw the mouth of the cave on your chart. Places charted: $charted of 4.");
                }
            }
        }

        room underground_pool {
            on enter {
                if !$pool_charted && ego.has(candle) {
                    $pool_charted = true;
                    $charted += 1;
                    print("You mark the underground pool on your chart, deep under the headland. Places charted: $charted of 4.");
                }
            }
        }
    }
}
```

## What's new

Chapter 8's crab and gulls are declared `unmanaged object`: they are decoration, shown by `show`. The seashell and the candle are *managed* objects, the kind the game keeps track of: each one is always somewhere, and scripts can test where and move it. Managed is the default, so `object shell { ... }` declares a managed object. The shell and the candle are also *portable*: they have a `name`, so the player can take them, drop them and carry them. A managed object without a `name` still has a place, is drawn there if it has a view, and can be moved by scripts, but the player cannot take it.

### Where objects are

A managed object is always in one place: in a room, carried by `ego`, or nowhere, out of the game. Its `location` says where it starts: a room, or `ego` for an object you start with. Without a `location`, it starts nowhere.

An object with a `view`, an `x` and a `y` is drawn in its room whenever you are there, like `ego`: the shell lies on the sand beside the boat, and the candle beside the rock pool. `x` and `y` are its left edge and its bottom row, as for `show`. It keeps its position while you are away, and when you save and restore the game.

An object without a `view` is in its room all the same, but is not drawn. You can still take it, if it has words.

### Taking and dropping

The player types commands on the input line at the bottom of the screen, and presses Enter:

- `take shell`, or `get shell`, picks up the shell, if it is in the room. Taking an object with a view takes it off the screen.
- `drop shell` puts it down in the room you are in, at `ego`'s feet.
- `inventory`, or `i`, lists what you carry. So does the Tab key.

`the`, `a` and `an` are left out wherever they are, so `take the shell` works too, and case does not matter. An object's `words` are the nouns you can type for it, and its `name` is what the inventory shows. The shell answers to `shell` and `seashell`, and the inventory shows `a seashell`. Only an object with a `name` can be taken: it is *portable*. The crab has no `name` and no `words`, and it cannot have them, as it is unmanaged.

Each command answers with a message, from "Taken." and "Dropped." to "You don't see that here." for an object in another room, and "You already have that." No two objects can share a word, and a word can't be one of the commands.

### Changing what taking does

The shell's `on take` runs when you take it, in place of what `take` does by itself. `default();` does that ordinary part, moving the shell to `ego` and printing "Taken.", and the handler then says more. Without `default();`, the shell would stay where it is: a handler replaces taking, and does only what it says. An object can have an `on drop` too.

Like the areas and rooms of chapter 8, an object can be declared again in another file, and each of its declarations can have its own `on take` and `on drop`. Taking the object then runs all its `on take` handlers, in the order they were declared, each with its own local bindings. `default();` takes the object only once in each command: the first `default();` that runs does the ordinary part, and any later one, in the same handler or another, does nothing.

The handler only runs when taking makes sense: if the shell is in another room, or you already have it, the game says so, and the handler does not run.

### Testing and moving objects

Scripts can ask where an object is, and move it:

- `ego.has(candle)` is true while you carry the candle. The caves use it to choose between their lit pictures and their dark ones, and the chart only charts the caves by its light.
- `candle.remove();` moves the candle nowhere: in the underground pool, when it burns away, it leaves your inventory.
- `candle.is_nowhere()` is true once it has. The cove's `on enter`, in `world/things.qv`, tests it each time you come in.
- `candle.move_to(cove, 128, 152);` puts the candle back in the cove, beside the rock pool, where it is drawn at once. The `x` and `y` give its new position. `candle.move_to(cove);`, without them, would put it where it last was: wherever you dropped the last candle.

`OBJECT.is_in(ROOM)` tests whether an object is in a room, and `OBJECT.move_to(ego);` gives it to you. Methods that change where an object is are statements; those that test it are conditions, which can be used anywhere a boolean can.

The caves test `ego.has(candle)` as you come into each of them, in their `on draw` and `on enter`, so whether a cave is lit is settled when you come in. If you drop the candle in a lit cave, it stays lit until you walk on, and if you take a candle in a dark cave, it stays dark. Only the candle going out at the pool darkens it at once, because the pool's `on enter` sets its dark picture then. A cave could only light up or go dark as you take or drop the candle if the candle's `on take` and `on drop` changed the picture, and on AGI a handler for taking or dropping cannot change the picture: it would leave the interpreter too little room to save the game.

How long the candle lasts is `$candle_left`, an island binding, so it is kept from one trip into the caves to the next. In chapter 8, every trip had a new candle.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/09-a-light-to-carry
qvc island.qv -o island
```

[`art`](art) holds chapter 8's pictures and views, with their scripts, and the shell's and the candle's views, drawn by [`art/shell.py`](art/shell.py) and [`art/candle.py`](art/candle.py).

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

The beach is as in chapter 8, with a seashell on the sand by the boat. Type `take shell`: "Taken.", and you wonder what lived inside it. Type `i`, or press Tab, to see it in your inventory, and `drop shell` to put it down at your feet.

Walk into the caves without the candle, and they are dark: you can find your way to the pool, but you see nothing, and chart nothing. Go back to the cove, and `take candle`. Now the caves are lit, and you can chart them. The candle burns down each time you come to the pool: on the second visit it is burning low, and on the third it goes out and is gone, leaving you in the dark. Find your way back to the cove, and another stub of candle has washed up by the rock pool.

Saving, restoring and restarting keep everything as in earlier chapters: where each object is, whether you carry it, and where you dropped it. Press Alt+Z to leave.

## Mistakes

The crab would be fun to pick up. Give it a word in `world/island.qv`:

```text
unmanaged object crab {
    view = crab_view;
    words = "crab";
}
```

`qvc` reports that an unmanaged object cannot have words, and shows where it was declared unmanaged:

```text
error: unmanaged object `crab` cannot have `words`
 --> world/island.qv:7:5
  |
7 |     words = "crab";
  |     ^^^^^
note: declared unmanaged here
 --> world/island.qv:5:1
  |
5 | unmanaged object crab {
  | ^^^^^^^^^
  = note: only managed objects have a location, a name, words and a position; an unmanaged object is decoration that `show` displays
```

To take the crab, it would have to be a managed object, with a `name`, `words`, and a `location` and position for it to be drawn in a room. Giving an unmanaged object a `location`, a `name`, an `on take` or `on drop`, or using a method such as `move_to` on it, are errors too. So are a second `on take` in one declaration of an object, and `default();` outside `on take` and `on drop`.

## Exercises

1. Give the shell an `on drop` that prints a message after `default();`. What happens if you leave out `default();`?
2. Put the shell in the cove instead, at a position on the sand. What does `take shell` say on the beach now?
3. Make the candle last longer, and have the pool say how many visits it has left.
4. Turn the crab into a managed object that starts nowhere, give it a `name`, `words`, a `view`, an `x` and a `y`, and move it to the cove with `crab.move_to(cove);` instead of showing it. Can you take it now?
