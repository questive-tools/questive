# 8. Charting the Island

You have explored Gull Island from the beach to the underground pool. Now you draw a chart of it as you go: each place is added to your chart the first time you see it, and when you come out of the caves with all four places charted, your chart is complete.

This chapter splits chapter 7's game into several files, and adds the chart in a file of its own. It is about `use`, which imports a file, and about declaring an area or a room again to add to it, which is called reopening it.

Target: AGI 2.

## The game

The game is in five files:

| File | What it holds |
|---|---|
| [`island.qv`](island.qv) | The main file: `ego`, `$stages`, and the `use` lines that import the others |
| [`art/resources.qv`](art/resources.qv) | The pictures and views, beside their files |
| [`world/island.qv`](world/island.qv) | The crab and the gulls, and the island with the beach and the cove |
| [`world/caves.qv`](world/caves.qv) | The caves, added to the island |
| [`world/chart.qv`](world/chart.qv) | The chart, added to the island, the caves and their rooms |

[`island.qv`](island.qv):

```text
// Chapter 8 of the tutorial: charting the island. The game of chapter 7, in
// several files, and a chart of the island that you draw as you explore it.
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

// The island, with the beach and the cove, and then the caves.
use world::island;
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

[`world/caves.qv`](world/caves.qv):

```text
// The caves under the headland. They use the island's bindings, so this
// file imports the island first. A use path starts from the directory of
// the main file, island.qv, so it is world::island here too, not island.
// The main file has imported the island already, so this use adds nothing.
use world::island;

// The caves are in the island, so this declares the island again, which
// reopens it: it is the same island as in world/island.qv, with the same
// bindings.
area island {
    // The caves under the headland, reached from the cove. They are in the
    // island, so they can use its bindings.
    area caves {
        // A new candle for every trip into the caves. It burns down as you
        // explore them, and the next trip starts with a new one.
        var $candle = 3;

        // Runs each time you go into the caves from the cove, before the
        // room's own on enter.
        on enter {
            $cave_trips += 1;
            if $cave_trips == 1 {
                print("You light the candle you brought with you, and step into the dark.");
            } else {
                print("You light a new candle for trip $cave_trips into the caves, and step into the dark again.");
            }
        }

        // Runs each time you leave the caves, while you are still in the
        // cave.
        on exit {
            if $candle > 0 {
                print("You blow out your candle, and step out into the daylight.");
            } else {
                print("You stumble out into the daylight, blinking.");
            }
        }

        room cave_mouth {
            west = cove;
            east = underground_pool;

            // Chooses the picture before the cave mouth is shown: lit by the
            // candle, or only by the daylight from the cove. Coming in from
            // the cove, the caves' bindings have just started again, so the
            // candle is a new one.
            on draw {
                if $candle > 0 {
                    picture = cave_mouth_picture;
                } else {
                    picture = dark_cave_mouth_picture;
                }
            }

            on enter {
                if $candle > 0 {
                    print("Daylight from the cove falls on the walls of the cave. A passage leads on into the dark.");
                } else {
                    print("Without your candle, only the daylight from the cove shows you the way out.");
                }
            }
        }

        room underground_pool {
            picture = pool_picture;
            west = cave_mouth;

            // The pool is dark from the start if the candle was already out.
            on draw {
                if $candle == 0 {
                    picture = dark_pool_picture;
                }
            }

            on enter {
                // Whether the candle was still burning when you came in. It
                // keeps this value even after the candle burns down.
                let $was_lit = $candle > 0;

                // The candle burns down each time you come to the pool.
                if $was_lit {
                    $candle -= 1;
                }

                if $candle == 0 {
                    if $was_lit {
                        // The pool goes dark in front of you.
                        picture = dark_pool_picture;
                        print("Your candle gutters and goes out. In the dark, you hear water lapping.");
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
                    if $candle == 1 {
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

        room cave_mouth {
            on enter {
                if !$cave_mouth_charted {
                    $cave_mouth_charted = true;
                    $charted += 1;
                    print("By the light of your candle, you draw the mouth of the cave on your chart. Places charted: $charted of 4.");
                }
            }
        }

        room underground_pool {
            on enter {
                if !$pool_charted {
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

Apart from the chart, nothing has changed since chapter 7: the same declarations, in the same order, are now spread over five files. Without `use world::chart;`, the game compiles to exactly the same files as chapter 7's.

### Importing files with `use`

`use world::island;` imports the file `world/island.qv`. `::` separates directories, and the `.qv` is left out. Each name in a `use` path follows the rules for names, so the files and directories you import are named with ASCII letters, digits and underscores. `use` is written at the top level of a file, outside every area and room, and can come anywhere among its declarations.

A `use` path always starts from the directory of the main file, the one you give to `qvc`, wherever the `use` is written. That is why `world/caves.qv` imports the island with `use world::island;`, not `use island;`.

`qvc` compiles the main file and the files it imports, and the files they import, and so on. It does not look at any other file: a file in `world` that nothing imports is not part of the game.

### Order matters

Each file's declarations take their place where the file is first imported, as if the file had been written there. The game's declarations are therefore in this order: `ego`, the pictures and views, `$stages`, the island, the caves and the chart. That is chapter 7's order, with the chart at the end.

The rules about order are the same as in one file: a binding can only be used after its declaration. The island's cove uses `$stages`, so `island.qv` declares `let $stages = 4;` before `use world::island;`. The caves use the island's bindings, so they come after the island. The chart comes last, so that its handlers run after the ones it adds to, as the next sections explain. Rooms, objects, pictures and views can still be named before their declarations, wherever they are: the cove's exit names `cave_mouth`, in another file, and the gulls name `gull_view`, declared in `art/resources.qv`.

A file is imported once. Only the first `use` of a file places its declarations; any later `use` of it adds nothing. `world/caves.qv` starts with `use world::island;`, because it needs the island, but by then `island.qv` has already imported the island, so it adds nothing. It still says what `world/caves.qv` needs, and it would bring the island in first if `island.qv` imported the caves before the island. Files cannot import each other in a circle: if `world/island.qv` imported `world::caves`, `qvc` would report a circular import.

An error in an imported file names the file, as in `world/island.qv:155:35`, relative to the main file's directory.

### Pictures and views beside their files

A picture or view's `file` is found relative to the directory of the source file that declares it. `art/resources.qv` is in `art`, with the files, so it says `file = "beach.agp";`, where chapter 7 said `file = "art/beach.agp";`. Wherever `art/resources.qv` is imported from, its paths stay the same.

### Reopening areas and rooms

Areas, rooms and objects are open: declaring one again does not make a new one, but adds to the one there is. Each declaration is a part of the same area, room or object.

`world/caves.qv` declares `area island` again, to add the caves to the island: they are the same island, with the same bindings, so the caves can use `$tide` and `$cave_trips`. `world/chart.qv` reopens the island again, to add the chart's bindings, and reopens the beach, the cove, the caves and the two cave rooms, to add handlers to them.

Each part of an area or a room must be where its first declaration is: the beach and the cove are declared directly in the island, so the chart adds to them inside `area island`, and the cave rooms inside `area island { area caves { ... } }`. A room or area declared somewhere else is an error, which shows where it was first declared.

Reopening adds; it does not replace:

- **Bindings.** An area's or a room's bindings, from all of its parts, are one set. The chart's `$charted` is an island binding like `$tide`, and declaring a binding twice in an area is an error, even in different parts. A binding is visible after its declaration, in the order above, so the caves can use the island's bindings, but the island's beach could not use the chart's `$charted`.
- **Handlers.** Each part can have its own `on enter`, `on exit` or `on draw`, and they all run, in order. The beach's `on enter` in `world/island.qv` runs first and describes the beach, then the one in `world/chart.qv` charts it. Leaving the caves runs their `on exit` in `world/caves.qv`, which blows out the candle, then the chart's, which looks over the chart. Each handler has its own local bindings. One part still cannot have two handlers for the same event.
- **Properties.** A property, like a room's `picture` or an exit, can be set in only one part of a room. Setting it in another part is an error, even with the same value.

Pictures and views are not open: declaring one twice is still an error.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/08-charting-the-island
qvc island.qv -o island
```

`qvc` reads the other files through the `use` lines. [`art`](art) holds chapter 7's pictures and views, with their scripts, and `resources.qv`.

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

The game is chapter 7's, and plays as it did. On the beach, after its messages, you sketch the beach on your chart: one of four places. Walk into the cove, and you add it to your chart after the cove is described. Go on into the caves: once the candle is lit and the cave mouth described, you draw the cave mouth, and at the underground pool you mark the pool, the fourth place.

Each place is charted only the first time you see it. Walk back out of the caves: you blow out your candle, and then, still in the cave, you look over your chart, which is complete. That only happens once. The candle, the tide, the crab and the gulls are as in chapter 7. Press Alt+Z to leave.

## Mistakes

The island uses `$stages`, so it must be declared before the island is imported. Move `let $stages = 4;` in `island.qv` to after the two `use` lines that import the island and the caves:

```text
// The island, with the beach and the cove, and then the caves.
use world::island;
use world::caves;

let $stages = 4;
```

`qvc` reports the error in `world/island.qv`, where `$stages` is used, and shows where it is declared, in `island.qv`:

```text
error: cannot find variable `$stages`
   --> world/island.qv:155:35
    |
155 |             $tide = ($tide + 1) % $stages;
    |                                   ^^^^^^^
note: `$stages` is declared later, here
  --> island.qv:23:5
   |
23 | let $stages = 4;
   |     ^^^^^^^
  = note: a variable can only be used after its declaration
```

Declaring a room again in another area, setting a room's `picture` in two parts of it, and giving one part of a room two `on enter` handlers are errors too.

## Exercises

1. Swap `use world::island;` and `use world::caves;` in `island.qv`. Does the game still compile, and is the order of its declarations the same? Why?
2. Move `use world::chart;` to just after `use world::island;`. The game still compiles: why? Play it, and look at the order of the messages in the cave mouth, and when you leave the caves. What has changed, and why?
3. Add `picture = beach_picture;` to the beach in `world/chart.qv`. What does `qvc` say?
4. Give the chart an `on enter` for the island's caves that prints how many places are charted so far. When does it run, compared with the caves' own `on enter`?
