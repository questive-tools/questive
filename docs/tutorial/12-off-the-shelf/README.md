# 12. Off the Shelf

The chest and the lighthouse's door can be unlocked, but they can't be closed, let alone locked again. `open chest` isn't understood at all. Every adventure has things that open and close, and doors, and locks, and by now you could write all of that yourself.

You don't have to. `qvc` comes with a library of verbs and traits, written in Questive like your own. This chapter takes the trait `Locked` out of the game, with most of its verbs, and uses the library's instead. The chest and the door can then do more, with less to write.

Target: AGI 2.

## The game

The game is in nine files: chapter 11's ten, without `world/locks.qv`.

| File | What it holds |
|---|---|
| [`island.qv`](island.qv) | The main file: `ego`, `$stages`, and the `use` lines that import the others, now with three modules of the library |
| [`art/resources.qv`](art/resources.qv) | The pictures and views, unchanged |
| [`world/island.qv`](world/island.qv) | The crab and the gulls, and the island with the beach and the cove, unchanged |
| [`world/things.qv`](world/things.qv) | The seashell and the candle, unchanged |
| [`world/caves.qv`](world/caves.qv) | The caves, unchanged |
| [`world/chart.qv`](world/chart.qv) | The chart, unchanged |
| [`world/verbs.qv`](world/verbs.qv) | The commands that the library does not have |
| [`world/chest.qv`](world/chest.qv) | The boat, the key, the chest and the logbook, and what you see when you look around. The chest now has the library's `Lockable` |
| [`world/lighthouse.qv`](world/lighthouse.qv) | The lighthouse's door, now a `LockedDoor`, the latchkey and the lamp room |

[`island.qv`](island.qv):

```text
// Chapter 12 of the tutorial: off the shelf. The game of chapter 11, with the
// verbs and the traits that most adventures need taken from the library that
// comes with qvc.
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

// What this game takes from the library. A path that starts with std is a
// module of the library, not a file of the game. Each trait brings the verbs
// that it responds to, such as open and lock, so only look is imported by
// itself.
use std::verbs::look;
use std::traits::lockable;
use std::traits::locked_door;

// The game's own commands, and the chest and the lighthouse, which have the
// library's traits.
use world::verbs;
use world::chest;
use world::lighthouse;

// The chart, which adds to the island and its rooms.
use world::chart;
```

[`world/verbs.qv`](world/verbs.qv):

```text
// The commands that this game adds to those of the library, and to take, drop
// and inventory, which every game has.

// <held> is an object you must be carrying.
verb read {
    grammar = "read <held>";

    default {
        print("There is nothing written on it.");
    }
}

// More ways to go through something. The library declares this verb, in
// std::verbs::traverse, with "enter" and "go through". Declaring it again adds
// sentences to it. It has a default already, so this has none.
verb traverse {
    grammar = "climb <object>", "go up <object>", "go down <object>";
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
        if iron_key.is_nowhere() {
            iron_key.move_to(beach);
            print("You look under the seat of the old rowing boat, and an iron key drops out onto the sand.");
        } else {
            print("It is an old rowing boat, and it has not been to sea for years.");
        }
    }
}

// It has no location, so it starts nowhere. Its x and y are where it is
// drawn when the boat's handler moves it to the beach.
object iron_key {
    name = "an iron key";
    words = "key";
    view = key_view;
    x = 64;
    y = 154;

    on examine {
        print("It is heavy and rusty. A small anchor is stamped on it.");
    }
}

// The chest you can name. The two objects after it draw it. It has the
// library's trait Lockable, so it can be examined, opened, closed, locked and
// unlocked, and it starts shut and locked.
object chest : Lockable {
    words = "chest", "box";
    location = cave_mouth;
    key = iron_key;
    description = "It is an old sea chest, bound with iron. A small anchor is stamped on its brass lock.";

    // The trait has a text of its own for each of these. These replace some
    // of them.
    shut_text = "Its lid is down.";
    open_text = "Its lid is up. A small anchor is carved inside it.";
    opens_text = "The lid creaks open.";
    unlocks_text = "The key grates in the lock, and turns.";

    // The trait calls this each time the chest has been opened, whoever opens
    // it. The book and the latchkey fall out only the first time.
    method opened() {
        shut_chest.remove();
        open_chest.move_to(cave_mouth);
        if logbook.is_nowhere() {
            logbook.move_to(cave_mouth);
            latchkey.move_to(cave_mouth);
            print("A book slides out onto the floor of the cave, and a brass latchkey after it.");
        }
    }

    // And this each time it has been closed.
    method closed() {
        open_chest.remove();
        shut_chest.move_to(cave_mouth);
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
        print("The last page says: No oil left for the lamp, and no sign of the supply boat. I have locked this book away, with the latchkey to the door, for whoever keeps the light next.");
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
            print("The sand curves round to the headland, where a path climbs to the door of the old lighthouse. A rowing boat lies on the beach, with an oar beside it.");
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
                // The chest's $open, which it has from Openable.
                if chest.$open {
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

[`world/lighthouse.qv`](world/lighthouse.qv):

```text
// The lighthouse: its door, the latchkey that opens it, and the lamp room at
// the top of the stairs.

// The beach's picture shows the door, so it needs no view. LockedDoor is a
// door with a lock, so it does all that the chest does, and it leads somewhere
// when it is open.
object door : LockedDoor {
    words = "door";
    location = beach;
    key = latchkey;
    description = "It is a stout oak door, at the top of the path. A small anchor is stamped on its brass lock.";
    shut_text = "The door is shut.";
    open_text = "The door stands open.";
    locked_text = "The door is locked.";
    leads_to = lamp_room;
    arrive_x = 46;
    arrive_y = 146;
}

// The lighthouse was declared in world/chest.qv. Going into it means going in
// by its door, and so does opening it. These do what the player's own command
// for the door would do.
object lighthouse {
    on traverse {
        door.try_traverse();
    }

    on open {
        door.try_open();
    }
}

// It is in the chest, so it is nowhere until the chest is opened.
object latchkey {
    name = "a brass latchkey";
    words = "latchkey";
    view = latchkey_view;
    x = 84;
    y = 148;

    on examine {
        print("It is small and bright. The keeper must have polished it every day.");
    }
}

// Scenery in the lamp room. Described is all that most scenery needs.
object lamp : Described {
    words = "lamp", "light";
    location = lamp_room;
    description = "There is no oil left in it, but the great glass is whole, and somebody has trimmed the wick. It is ready for the next keeper.";

    // Without this, the library's verb would say that you can't open it.
    on open {
        print("You swing the great glass open on its hinge, and find not a speck of dust inside. You close it again with care.");
    }
}

object stairs : Described {
    words = "stairs", "steps";
    location = lamp_room;
    description = "They wind down inside the wall, all the way to the door.";

    // The way back. A door from the library leads one way only.
    on traverse {
        ego.move_to(beach, 138, 126);
    }
}

// The lamp room is on the island, so it can use the island's bindings.
area island {
    room lamp_room {
        picture = lamp_room_picture;

        on enter {
            print("You climb the winding stairs, round and round, and come out beside the great lamp.");
        }

        on look {
            print("You can see the whole of Gull Island from up here, and the sea all round it. You count $gulls gulls below you.");
        }
    }
}
```

The other files are the same as chapter 11's.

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

picture lamp_room_picture {
    file = "lamp_room.agp";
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

view latchkey_view {
    file = "latchkey.agv";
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

### Importing from the library

`use std::traits::lockable;` imports a module of the library, in the same way as `use world::chest;` imports a file of the game. `std` stands for the library. There is nothing to install or copy, as it is built into `qvc`.

Nothing is imported unless you ask for it. A module brings what it needs: `std::traits::lockable` imports `std::traits::openable`, and the verbs `unlock` and `lock`. So `island.qv` only imports `std::verbs::look` by itself, as nothing else brings it.

What you import becomes part of the game, as if you had written it. The game has the verb `open`, and the trait `Lockable`, and no name of yours can be the same as one of theirs.

### Seeing what is in it

`qvc --list-std` lists the modules, and `qvc --print-std` prints one:

```sh
qvc --print-std std::traits::openable
```

It is a trait like the one you wrote in chapter 11. This is a part of it:

```text
    // Opens it, whoever asks, and says nothing. Does nothing if it is open.
    method open() {
        if !$open {
            $open = true;
            self.opened();
        }
    }
```

[The library's reference](../../library.md) describes every module: its sentences, properties, methods, and what each does when you leave it alone.

### Filling in a trait

`Lockable` needs a `key` and a `description` from the chest, and has a text for everything else it says. The chest gives some of its own, such as `opens_text = "The lid creaks open.";`. It says nothing about closing, so the player is told "You close it."

Open and locked are two different things here. Unlocking the chest doesn't open it, and it has to be closed before it can be locked.

The key's object used to be called `key`. It would still work, but `key = key;` is hard to read, so it is now `iron_key`. What the player types is in its `words`, and has not changed.

### Doing something more

In chapter 11, the chest replaced the trait's `open()`, and had to remember to call the trait's and to do nothing the second time. The library's `open()` does that itself, and then calls `self.opened()`, which is empty in the trait:

```text
    // What else happens, for an object to fill in.
    method opened() {}
```

The chest fills it in. A method like this is called a hook: somewhere to hang what you want to happen. There is one for each change, `opened()`, `closed()`, `unlocked()` and `locked()`, and each is called once for each change.

The chest can now be opened many times, so its hook asks `logbook.is_nowhere()` before it lets the book out. Without that, opening it again would bring the book back from wherever you had taken it.

### What the player does, and what happens

The library has two methods for each action:

- `try_open()` is the player trying to open it. It answers them, and a lock can stop it. `climb lighthouse` calls `door.try_traverse();`, so it gives the same answer as `enter door`.
- `open()` opens it, locked or not, and says nothing. That is for your story: a wave that bursts the chest open would call `chest.open();`, and say so with a `print`.

### A door

`LockedDoor` is a `Lockable` that leads somewhere: to the room `leads_to`, where the player stands at `arrive_x`, `arrive_y`. It replaces chapter 11's `go_in()`. It leads one way, so the stairs have an `on traverse` of their own for the way back.

### Answering in your own way

The library's verb `open` says "You can't open that." about anything that doesn't answer it. There are several ways to say something else, and none of them changes the library:

- **One object:** give it a handler, as the lamp has with `on open`.
- **A room or an area:** give it the handler instead, as chapter 10 did with `on look`.
- **Other words for a verb:** declare the verb again, with only a `grammar`. `verb traverse` adds "climb" to the library's "enter" and "go through".
- **All of it:** don't import the module, and declare a verb or a trait of your own.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/12-off-the-shelf
qvc island.qv -o island
```

[`art`](art) holds chapter 11's pictures and views, with their scripts.

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

On the beach, `examine door`: it is a stout oak door, and it is shut. `open door`, and it is locked. `climb lighthouse` tells you that the door is shut. `examine boat` for the iron key, and `take key`.

Walk east through the cove to the caves, and `open chest`. It is locked. `unlock chest with key`, and the key turns, but the lid stays down until you `open chest`. The logbook and the latchkey fall out. `take book` and `take latchkey`.

`lock chest with key` tells you to close it first. `close chest`, and it is drawn shut again. Lock it, unlock it and open it once more: this time nothing falls out, and the book is still with you.

Back on the beach, `unlock door with latchkey`, `open door`, and `enter door`. In the lamp room, `open lamp`, and then `climb stairs` to go back down. `close door`, and the lighthouse is shut to you again.

Saving and restoring keep what is open and what is locked. Press Alt+Z to leave.

## Mistakes

Give `verb traverse` a `default` of your own, in `world/verbs.qv`:

```text
verb traverse {
    grammar = "climb <object>", "go up <object>", "go down <object>";

    default {
        print("You can't climb that.");
    }
}
```

The library's verb has one already, and a verb can only have one, whoever declares it:

```text
error: verb `traverse` has more than one `default` block
  --> world/verbs.qv:19:5
   |
19 |     default {
   |     ^^^^^^^
note: first block is here
 --> std/verbs/traverse.qv:6:5
  |
6 |     default {
  |     ^^^^^^^
  = note: a verb has one `default`, in whichever of its fragments
```

The note shows a file in the library. Its lines are those that `qvc --print-std std::verbs::traverse` prints.

Declaring a trait with the name of one that you import, such as `trait Lockable`, is an error too. To change what a library trait does, declare a trait with another name that has it: `trait Rusty : Lockable { ... }`.

## Exercises

1. Give the lamp room a cupboard with the trait `Openable`. What do you have to write, and what can the player do with it?
2. Make the hinges of the door creak when it is opened, and when it is closed.
3. Print something in your own words for `open boat`, and then for opening anything at all in the caves.
4. The chest and the door both turn with a grating key. Declare `trait Rusty : Lockable` with an `unlocks_text` and a `locks_text`, and give it to both. The door keeps `LockedDoor` as well.
5. Print `std::traits::lockable`, and find what stops you from locking the chest while it is open. What would happen if you gave the chest `$open = true;` and nothing else?
