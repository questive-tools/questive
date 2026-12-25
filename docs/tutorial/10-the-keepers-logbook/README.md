# 10. The Keeper's Logbook

There is more to Gull Island than its shells. Under the seat of the old rowing boat is a key, just inside the cave stands a locked sea chest, and in the chest is the logbook of the last lighthouse keeper. To get to it, you have to look around, examine things, and unlock the chest with the key.

This chapter is about commands of the game's own. It declares verbs with the sentences the player can type, says what each verb does by default, and lets objects, rooms and areas respond in their own way.

Target: AGI 2.

## The game

The game is in eight files: chapter 9's six, with `world/verbs.qv` and `world/chest.qv` added.

| File | What it holds |
|---|---|
| [`island.qv`](island.qv) | The main file: `ego`, `$stages`, and the `use` lines that import the others |
| [`art/resources.qv`](art/resources.qv) | The pictures and views, now with the key's, the chest's and the logbook's |
| [`world/island.qv`](world/island.qv) | The crab and the gulls, and the island with the beach and the cove, unchanged |
| [`world/things.qv`](world/things.qv) | The seashell and the candle, unchanged |
| [`world/caves.qv`](world/caves.qv) | The caves, unchanged |
| [`world/chart.qv`](world/chart.qv) | The chart, unchanged |
| [`world/verbs.qv`](world/verbs.qv) | The commands the player can type: the sentences for each, and what it does by default |
| [`world/chest.qv`](world/chest.qv) | The boat, the key, the chest and the logbook, and what you see when you look around |

[`island.qv`](island.qv):

```text
// Chapter 10 of the tutorial: the keeper's logbook. The game of chapter 9,
// with commands of its own, such as look, examine and unlock, and a locked
// chest to open.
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

// The commands the player can type, and the chest and its key, which respond
// to them.
use world::verbs;
use world::chest;

// The chart, which adds to the island and its rooms.
use world::chart;
```

[`world/verbs.qv`](world/verbs.qv):

```text
// The commands of this game, besides take, drop and inventory, which every
// game has. Each verb has the sentences the player can type for it, and what
// it does by default, when nothing in the game responds in its own way.

// Rooms and areas respond to this one, as it names no object.
verb look {
    grammar = "look", "look around";

    default {
        print("You see nothing unusual.");
    }
}

// <object> is any object that is here, or that you carry.
verb examine {
    grammar = "examine <object>", "look at <object>";

    default {
        print("You see nothing special about it.");
    }
}

// <held> is an object you must be carrying.
verb read {
    grammar = "read <held>";

    default {
        print("There is nothing written on it.");
    }
}

// Two objects: what to unlock, and what to unlock it with.
verb unlock {
    grammar = "unlock <object> with <held>", "open <object> with <held>";

    default {
        print("That doesn't work.");
    }
}

// More ways to say take and drop. They have a default already.
verb take {
    grammar = "pick up <object>";
}

verb drop {
    grammar = "put down <held>";
}
```

[`world/chest.qv`](world/chest.qv):

```text
// The keeper's chest in the mouth of the cave, the key that opens it, and the
// logbook inside. This file also says what you see when you look at things.

// Whether the chest has been unlocked. The handlers of objects can only use
// global bindings, so this is not in the island.
var $chest_open = false;

// Scenery: these have words, so you can name them, but no name, so you
// cannot take them. The beach's picture shows them already, so they need no
// view.
object lighthouse {
    words = "lighthouse", "tower";
    location = beach;

    on examine {
        print("Its red and white paint is peeling, and its lamp is dark. Nobody has kept it for years.");
    }
}

object boat {
    words = "boat", "rowboat";
    location = beach;

    // The key is nowhere until you find it.
    on examine {
        if key.is_nowhere() {
            key.move_to(beach);
            print("You look under the seat of the old rowing boat, and an iron key drops out onto the sand.");
        } else {
            print("It is an old rowing boat, and it has not been to sea for years.");
        }
    }
}

// It has no location, so it starts nowhere. Its x and y are where it is
// drawn when the boat's handler moves it to the beach.
object key {
    name = "an iron key";
    words = "key";
    view = key_view;
    x = 64;
    y = 154;

    on examine {
        print("It is heavy and rusty. A small anchor is stamped on it.");
    }
}

// The chest you can name. The two objects after it draw it.
object chest {
    words = "chest", "box";
    location = cave_mouth;

    on examine {
        if $chest_open {
            print("Its lid is up. A small anchor is carved inside it.");
        } else {
            print("It is an old sea chest, bound with iron. A small anchor is stamped on its brass lock.");
        }
    }

    // Only for the key. With anything else, the verb's default runs.
    on unlock(key) {
        if $chest_open {
            print("It is open already.");
        } else {
            $chest_open = true;
            shut_chest.remove();
            open_chest.move_to(cave_mouth);
            logbook.move_to(cave_mouth);
            print("The key grates in the lock, and the lid creaks open. A book slides out onto the floor of the cave.");
        }
    }
}

// The chest as it is drawn, shut and then open. They have no words, so the
// player cannot name them.
object shut_chest {
    location = cave_mouth;
    view = shut_chest_view;
    x = 46;
    y = 136;
}

object open_chest {
    view = open_chest_view;
    x = 46;
    y = 136;
}

object logbook {
    name = "an old logbook";
    words = "logbook", "book";
    view = logbook_view;
    x = 64;
    y = 142;

    // The verb's default, and then more.
    on examine {
        default();
        print("Its pages are full of neat writing, though. You could read it.");
    }

    on read {
        print("The last page says: No oil left for the lamp, and no sign of the supply boat. I have locked this book away for whoever keeps the light next.");
        print("For whoever keeps the light next. You look up towards the headland.");
    }
}

// The shell was declared in world/things.qv. This adds to it.
object shell {
    on examine {
        print("You hold it to your ear, and hear the sea. Or perhaps it is only the shell.");
    }
}

// What you see when you look around. A room's handler runs instead of its
// area's, and an area's instead of the verb's default.
area island {
    room beach {
        on look {
            print("The sand curves round to the headland, where the old lighthouse stands. A rowing boat lies on the beach, with an oar beside it.");
        }
    }

    // A room's handlers can use the bindings of the room and its areas.
    room cove {
        on look {
            if $pool_covered {
                print("Cliffs shelter the cove. The sea has covered the rock pool, and a cave opens in the rock to the east.");
            } else {
                print("Cliffs shelter the cove. There is a rock pool in the sand, and a cave opens in the rock to the east.");
            }
        }
    }

    area caves {
        // For every room in the caves without an on look of its own.
        on look {
            print("You are under the headland, with rock on every side. Somewhere, water is dripping.");
        }

        room cave_mouth {
            on look {
                if $chest_open {
                    print("An old sea chest stands open where the daylight reaches into the cave.");
                } else {
                    print("An old sea chest stands where the daylight reaches into the cave.");
                }
            }
        }

        // A room can respond to take and drop as well.
        room underground_pool {
            on drop {
                default();
                print("The sound echoes round the cavern.");
            }
        }
    }
}
```

The other files are chapter 9's, except that `art/resources.qv` has four more views at its end.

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

view key_view {
    file = "key.agv";
}

view shut_chest_view {
    file = "shut_chest.agv";
}

view open_chest_view {
    file = "open_chest.agv";
}

view logbook_view {
    file = "logbook.agv";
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

### Declaring a verb

`verb look { ... }` declares a verb. Its `grammar` is the sentences the player can type for it, and its `default` block is what it does when nothing in the game responds in its own way. Every verb needs both.

A sentence is made of words, and it has to match the whole line: `look` and `look around` both mean `look`, but `look about` means nothing in this game. As in chapter 9, case does not matter, and `the`, `a` and `an` are left out.

Two places in a sentence stand for objects, by any of their `words`:

- `<object>` is an object that is here, in the room or carried by you. `look at the boat` works on the beach, and in the cove it is answered "You don't see that here."
- `<held>` is an object that you carry. `read logbook` is answered "You aren't carrying that." until you pick the logbook up.

The game gives those answers before anything in it responds, so your handlers never have to check. A sentence can name two objects, as `unlock <object> with <held>` does. All the sentences of a verb must name the same kinds of object in the same order.

### Objects respond

`on examine` in an object runs when the player examines that object, instead of the verb's default. The key, the boat and the chest each have something to say. The candle has no `on examine`, so for it the default prints "You see nothing special about it."

`default();` runs the verb's default from a handler, as it did in chapter 9's `on take`. The logbook's `on examine` uses it, and then says more.

For a verb with two objects, the handler goes in the first one, and can name the second: `on unlock(key)` in `chest` runs only for `unlock chest with key`. Try `unlock chest with candle` and the default runs. A plain `on unlock` in the chest would respond to everything else.

### Scenery

`chest`, `boat` and `lighthouse` are managed objects with `words` and a `location`, but no `name`. You can examine them, but `take chest` is answered "You can't take that." The beach's picture already shows the boat and the lighthouse, so they need no `view`.

The chest changes how it looks, so two more objects draw it: `shut_chest` and `open_chest`. They have no `words`, so the player cannot name them. Unlocking the chest removes the first and moves the second to the cave. The key and the logbook also start nowhere, and `move_to` brings each into the game at the `x` and `y` of its declaration.

`$chest_open` is a global binding, not one of the island's, because an object's handlers can use only global bindings.

### Rooms and areas respond

`look` names no object, so no object can respond to it. Rooms and areas can: each has its own `on look`, which can use the bindings of the room and its areas, as the cove's does to see whether the tide has covered the rock pool.

Only the most specific handler runs. An object's comes first, then the room's, then its areas' from the inside out, and the verb's default last. So the mouth of the cave describes the chest, and the underground pool, which has no `on look`, gets the caves' one.

Rooms and areas can respond to verbs that name objects too, for the objects that have nothing of their own to say, and to `take` and `drop`. The underground pool has an `on drop`, so whatever you drop there echoes.

### More ways to take and drop

`take` and `drop` are declared already, and have their own defaults. `verb take` adds a sentence to the ones it has: `pick up key` now does exactly what `take key` does. A sentence for `take` names one `<object>`, and one for `drop` names one `<held>`. `inventory` cannot be changed.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/10-the-keepers-logbook
qvc island.qv -o island
```

[`art`](art) holds chapter 9's pictures and views, with their scripts, and four new views, drawn by [`art/key.py`](art/key.py), [`art/shut_chest.py`](art/shut_chest.py), [`art/open_chest.py`](art/open_chest.py) and [`art/logbook.py`](art/logbook.py).

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

On the beach, type `look`, and then `examine boat`: an iron key drops out onto the sand. `pick up key`, and walk east through the cove to the caves.

The chest stands where the daylight reaches, so you can see it even without the candle. `examine chest`, and then `unlock chest with key`, or `open chest with key`. The lid goes up, and a book slides out. `take book`, and `read book`.

The candle, the shell and the chart work as in chapter 9. The chest stays open when you leave and come back, and saving and restoring keep it as it was. Press Alt+Z to leave.

## Mistakes

"Look at" might seem a good way to read something, too. Add it to `read` in `world/verbs.qv`:

```text
verb read {
    grammar = "read <held>", "look at <held>";
```

`look at book` could then mean two things, and `qvc` does not choose between them:

```text
error: `look at <held>` can match the same line as `look at <object>`
  --> world/verbs.qv:25:30
   |
25 |     grammar = "read <held>", "look at <held>";
   |                              ^^^^^^^^^^^^^^^^
note: the first sentence is here
  --> world/verbs.qv:16:35
   |
16 |     grammar = "examine <object>", "look at <object>";
   |                                   ^^^^^^^^^^^^^^^^^^
  = note: a line the player types can mean only one thing
```

Two sentences that could match the same line are always an error, whichever verbs they belong to, and so is one that could match a line `take`, `drop` or `inventory` already has. Leaving out a verb's `default` or its `grammar`, `on examine` twice in one declaration of an object, and `on look` in an object are errors too.

## Exercises

1. Give the candle an `on examine`. Where can you put it without changing `world/things.qv`?
2. Declare a verb `open` with the sentence `open <object>`, and let the chest say whether it is locked. Why does it not clash with `open <object> with <held>`?
3. Add the rock pool in the cove as scenery, with an `on examine`.
4. Let the player try the wrong thing: add `on unlock(shell)` to the chest, with a message of its own.
5. Give the island an `on examine` that prints a message. Which objects does it answer for?
