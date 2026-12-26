# 11. Under Lock and Key

The keeper's logbook was not alone in the chest. A brass latchkey falls out after it, and there is one door on Gull Island that it might fit: the lighthouse's. Behind the door, the stairs climb to the lamp room.

Now two things on the island have a lock, and they work in the same way. This chapter writes down once what everything with a lock does, as a trait, and gives the trait to the chest and to the door. Each has its own key, its own words for how it looks, and its own state, and the chest does something more when it opens.

Target: AGI 2.

## The game

The game is in ten files: chapter 10's eight, with `world/locks.qv` and `world/lighthouse.qv` added.

| File | What it holds |
|---|---|
| [`island.qv`](island.qv) | The main file: `ego`, `$stages`, and the `use` lines that import the others |
| [`art/resources.qv`](art/resources.qv) | The pictures and views, now with the lamp room's and the latchkey's |
| [`world/island.qv`](world/island.qv) | The crab and the gulls, and the island with the beach and the cove, unchanged |
| [`world/things.qv`](world/things.qv) | The seashell and the candle, unchanged |
| [`world/caves.qv`](world/caves.qv) | The caves, unchanged |
| [`world/chart.qv`](world/chart.qv) | The chart, unchanged |
| [`world/verbs.qv`](world/verbs.qv) | The commands the player can type, now with `climb` |
| [`world/locks.qv`](world/locks.qv) | The trait `Locked`: what everything with a lock does |
| [`world/chest.qv`](world/chest.qv) | The boat, the key, the chest and the logbook, and what you see when you look around. The chest now has the trait |
| [`world/lighthouse.qv`](world/lighthouse.qv) | The lighthouse's door, the latchkey and the lamp room |

[`island.qv`](island.qv):

```text
// Chapter 11 of the tutorial: under lock and key. The game of chapter 10,
// with the lighthouse to open as well as the chest. What the two have in
// common is a trait, in world/locks.qv.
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

// The commands the player can type, what everything with a lock does, and
// the chest and the lighthouse, which have locks.
use world::verbs;
use world::locks;
use world::chest;
use world::lighthouse;

// The chart, which adds to the island and its rooms.
use world::chart;
```

[`world/locks.qv`](world/locks.qv):

```text
// What everything with a lock does. A trait is not an object, and is nowhere
// in the game by itself: an object has it by naming it, as the chest does
// with object chest : Locked, and then has everything that is in here.
trait Locked {
    // What differs from one object to the next. Each object must give the
    // first two, and can leave the last as it is.
    property opened_by : object;
    property shut_text : string;
    property open_text : string = "It stands open.";

    // Every object with the trait has an $open of its own.
    var $open = false;

    on examine {
        if $open {
            print(self.open_text);
        } else {
            print(self.shut_text);
        }
    }

    // self is the object that has the trait, so this is only for that
    // object's own key. With anything else, the verb's default runs.
    on unlock(self.opened_by) {
        if $open {
            print("It is open already.");
        } else {
            self.open();
        }
    }

    // What happens when it opens, and nothing if it is open already, so that
    // anything can call it. An object can replace this with an open() of its
    // own.
    method open() {
        if !$open {
            $open = true;
            print("The key grates in the lock, and turns.");
        }
    }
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

// The chest you can name. The two objects after it draw it. It has the trait
// Locked, from world/locks.qv, so it has that trait's $open, on examine and
// on unlock, and gives values to its properties.
object chest : Locked {
    words = "chest", "box";
    location = cave_mouth;
    opened_by = key;
    shut_text = "It is an old sea chest, bound with iron. A small anchor is stamped on its brass lock.";
    open_text = "Its lid is up. A small anchor is carved inside it.";

    // Replaces the trait's open(). It does what every lock does first, with
    // Locked::open(), and then what only the chest does. Without the if, a
    // second call would bring the book and the latchkey back to the cave from
    // wherever you had taken them.
    method open() {
        if !$open {
            Locked::open();
            shut_chest.remove();
            open_chest.move_to(cave_mouth);
            logbook.move_to(cave_mouth);
            latchkey.move_to(cave_mouth);
            print("The lid creaks open. A book slides out onto the floor of the cave, and a brass latchkey after it.");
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
                // The chest's own $open.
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

// The beach's picture shows the door, so it needs no view. It opens as the
// trait says, so all it has of its own is what lies behind it.
object door : Locked {
    words = "door";
    location = beach;
    opened_by = latchkey;
    shut_text = "It is a stout oak door, at the top of the path. A small anchor is stamped on its brass lock.";

    method go_in() {
        if $open {
            ego.move_to(lamp_room, 46, 146);
        } else {
            print("You climb the path to the lighthouse, but its door is locked. You come back down to the beach.");
        }
    }

    on climb {
        self.go_in();
    }
}

// The lighthouse was declared in world/chest.qv. Climbing it means going in
// by its door.
object lighthouse {
    on climb {
        door.go_in();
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

// Scenery in the lamp room.
object lamp {
    words = "lamp", "light";
    location = lamp_room;

    on examine {
        print("There is no oil left in it, but the great glass is whole, and somebody has trimmed the wick. It is ready for the next keeper.");
    }
}

object stairs {
    words = "stairs", "steps";
    location = lamp_room;

    on examine {
        print("They wind down inside the wall, all the way to the door.");
    }

    on climb {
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

The other files are chapter 10's, except that `world/verbs.qv` has the verb `climb`, and `art/resources.qv` has another picture and another view.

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

// All of these are the same command, so that you need not guess the word.
verb climb {
    grammar =
        "climb <object>",
        "enter <object>",
        "go up <object>",
        "go down <object>";

    default {
        print("You can't go there.");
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

### Traits

`trait Locked { ... }` declares a trait: a set of bindings, handlers and methods that objects can share. It is not an object. The player cannot see it or name it, and it does nothing by itself.

`object chest : Locked` gives the trait to the chest, and `object door : Locked` gives it to the door. Each then has everything in the trait, as if it were written in the object. That is why `examine door` and `unlock door with latchkey` work, though `door` has no `on examine` and no `on unlock`.

An object can still have handlers of its own, such as the door's `on climb`. One for the same event as the trait's, such as an `on examine` in the chest, would replace the trait's.

### State of its own

`var $open = false;` in the trait gives each object that has it an `$open` of its own, so opening the chest does not open the door. In the object's handlers and methods it is just `$open`. From anywhere else it is written with the object's name: the mouth of the cave tests `chest.$open` to describe the chest.

Chapter 10 kept this in a global binding, `$chest_open`. A second lock would have needed a second one, and the same handlers again to use it. Like a global binding, an object's lasts for the whole game, and is saved and restored with it.

### Properties to fill in

The chest and the door do not have the same key. `property opened_by : object;` says that every object with the trait must say which object opens it. The chest has `opened_by = key;`, and the door has `opened_by = latchkey;`. A property has a type: `opened_by` is an `object`, and the two texts are each a `string`.

`open_text` has a value in the trait, so an object may leave it out. The door does, and says "It stands open." The chest gives its own.

In the trait, `self` is the object that has it, and `self.opened_by` is what that object gave. So `on unlock(self.opened_by)` is `on unlock(key)` for the chest, and `on unlock(latchkey)` for the door. A property never changes as the game runs. What changes is state, in a `var`.

### Methods

`method open() { ... }` is code with a name. `self.open();` runs it for the object itself, and `door.go_in();` runs the door's `go_in()` from the lighthouse, so that `climb lighthouse` and `climb door` do the same.

A handler says when something happens, and a method says what. The trait's `on unlock` answers the player, and leaves what happens when the lock opens to `open()`, which an object can replace:

- The door has no `open()`, so it gets the trait's.
- The chest has its own, which runs instead. It calls `Locked::open();` first, which does what the trait's does, and the rest is only for the chest: it changes how the chest looks, and lets the book and the latchkey out.

The trait calls `self.open()` without knowing which of the two will run.

Other code can assign `chest.$open` as well as read it, but `chest.$open = true;` would leave the chest looking shut, with the book still inside. `chest.open();` does everything that opening it means, so it is the better way to open it from elsewhere. That is also why each `open()` tests `$open` itself, and does not count on `on unlock` having done so: a second call does nothing, and leaves the book and the latchkey where they are.

`go_in()` moves `ego` to the lamp room with `ego.move_to`, and whatever called it stops there, as a handler does.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/11-under-lock-and-key
qvc island.qv -o island
```

[`art`](art) holds chapter 10's pictures and views, with their scripts, a new picture, drawn by [`art/lamp_room.py`](art/lamp_room.py), and a new view, drawn by [`art/latchkey.py`](art/latchkey.py).

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

On the beach, `examine door`, and then `climb lighthouse`: it is locked. `examine boat` for the iron key, `take key`, and try `unlock door with key`. That doesn't work, as the door has another key.

Walk east through the cove to the caves, and `unlock chest with key`. The key turns, the lid creaks open, and the logbook and the latchkey fall out. `take book`, `read book`, and `take latchkey`.

Back on the beach, `unlock door with latchkey`. The lock prints the same message as the chest's did, as both come from the trait. `examine door` says that it stands open. `climb lighthouse` takes you to the lamp room, where you can `look` and `examine lamp`, walk behind the lamp, and `climb stairs` to go back down.

The chest and the door stay open when you come back, and saving and restoring keep each as it was. Press Alt+Z to leave.

## Mistakes

Leave out the door's key, in `world/lighthouse.qv`:

```text
object door : Locked {
    words = "door";
    location = beach;
    shut_text = "It is a stout oak door, at the top of the path. A small anchor is stamped on its brass lock.";
```

The trait has no value to use instead, so `qvc` asks for one:

```text
error: object `door` has no value for `opened_by`
 --> world/lighthouse.qv:6:8
  |
6 | object door : Locked {
  |        ^^^^
note: trait `Locked` declares it here, as an object
 --> world/locks.qv:7:14
  |
7 |     property opened_by : object;
  |              ^^^^^^^^^
  = note: give it one, as in `opened_by = VALUE;`
```

A value of the wrong type is an error too, such as `opened_by = "key";`, and so is giving a value to a property that the object's traits do not have, or calling a method that it does not have.

## Exercises

1. Give the door an `open_text` of its own.
2. Let `lock chest with key` lock the chest again. Declare the verb, then give the trait an `on lock(self.opened_by)` and a method `shut()`. What must the chest's `shut()` do as well? By the time the chest is opened again, you may be carrying the book and the latchkey. What must its `open()` test before it moves them?
3. Put a locked cupboard in the lamp room, with one of the two keys. How little do you have to write?
4. Add a property to the trait for what is printed when the lock turns, with a value that keeps the chest and the door as they are.
5. Give the door an `on examine`. Which of the trait's texts does it still use?
