# 7. Into the Caves

At the foot of the cliff in the cove, under the steps, there is the mouth of a cave. A passage leads from it to an underground pool, deep in the headland. Bring a candle: it burns down a little each time you come to the pool, and you will need a new one for each trip. The game does not keep time, so the candle does not burn while you stand still or walk around a room: it only burns at the pool, which keeps it simple.

This chapter is about areas: groups of rooms with bindings and handlers of their own, which last while you are in any of their rooms. It also shows how a room chooses its picture, so that the caves are dark once your candle has gone out.

Target: AGI 2.

## The game

[`island.qv`](island.qv):

```text
// Chapter 7 of the tutorial: into the caves. A cave at the foot of the cliff
// in the cove leads to an underground pool, and a candle lights the way.
// Without it, the caves are dark.

object ego {
    location = beach;
    view = ego_view;
    x = 80;
    y = 140;
}

picture beach_picture {
    file = "art/beach.agp";
}

picture cove_picture {
    file = "art/cove.agp";
}

picture cave_mouth_picture {
    file = "art/cave_mouth.agp";
}

picture dark_cave_mouth_picture {
    file = "art/dark_cave_mouth.agp";
}

picture pool_picture {
    file = "art/underground_pool.agp";
}

picture dark_pool_picture {
    file = "art/dark_underground_pool.agp";
}

view ego_view {
    file = "art/ego.agv";
}

view crab_view {
    file = "art/crab.agv";
}

view gull_view {
    file = "art/gull.agv";
}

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

// The tide goes round four stages: 0 is low, 1 rising, 2 high and 3
// falling. This is true everywhere, so it is a global binding.
let $stages = 4;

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

## What's new

Compared with chapter 6, the beach and the cove are now inside `area island`, with most of the bindings, and the island has a nested `area caves`, with two new rooms, `cave_mouth` and `underground_pool`. The cove has an exit east, into the caves. Each cave room has a dark picture as well as a lit one, and an `on draw` handler that chooses between them.

### Areas

An area groups rooms, and the bindings and handlers they share. It is written like a room, with `area`, a name and braces, and can hold `var` and `let` bindings, rooms, other areas, and an `on enter` and an `on exit` handler. Objects, pictures and views are still declared outside every area, at the top of the file.

An area's bindings can be used in the area's handlers, and in the rooms and areas declared in it, after the binding's declaration. `$tide`, `$gulls` and the other island bindings can be used in the beach, the cove and the caves. `$candle` belongs to the caves, so the cave rooms can use it, but the beach and the cove cannot. A binding of an area can be shadowed inside it, as a global binding can: the cove's `let $gulls = $gulls / 2;` now hides the island's `$gulls` rather than a global one, and works as before.

Bindings outside every area are still global, like `$stages`, and can be used everywhere.

Rooms have one set of names for the whole game, wherever they are declared, so the cove's exit names `cave_mouth` without saying that it is in the caves. Areas need names of their own too, and an area's name cannot be used twice.

### How long area bindings last

An area's bindings get their starting values when you come into the area, from a room outside it, and keep their values while you move between its rooms. When you leave the area, they are gone, and the next time you come in, they start again.

`$candle` starts at 3 each time you walk into the caves from the cove. Moving between the cave mouth and the pool keeps it, so it burns down as you go back and forth. When you leave for the cove, it is gone, and the next trip starts with a new candle. `$cave_trips` is an island binding, so it is kept while you are in the caves, and when you leave them: it counts every trip, and from the second trip on, the caves' `on enter` shows the count.

Every room is on the island, so you never leave it, and the island's bindings last the whole game, like global ones. They would start again if you could leave the island and come back.

Saving a game keeps every live binding: the globals, the bindings of the areas you are in, and those of the room you are in. Restoring it puts you back where you were, with the same candle. Bindings of areas you have left, and the locals of handlers and blocks, are gone, and restoring does not bring them back: if you save in the cove, burn a candle down in the caves and then restore, you are back in the cove, and your next trip starts with a new candle.

### Entering and leaving an area

An area's `on enter` runs when you come into it, and its `on exit` when you leave it. Walking from the cove into the cave mouth, the caves' `on enter` runs, then the cave mouth's. Walking between the cave mouth and the pool runs neither of the caves' handlers, as you stay in the caves. Walking from the cave mouth into the cove runs the caves' `on exit`, then the cove's `on enter`.

The steps happen in this order, and each sees what the ones before it did:

1. When you leave an area, its `on exit` runs while you are still in the room you are leaving, with the area's bindings: the caves' `on exit` can see what is left of `$candle`. If you leave an area inside another, the inner area's `on exit` runs first.
2. Each area you come into gets its bindings, outer areas first. Coming in from the cove, the caves get a new `$candle`.
3. The new room's `on draw`, if it has one, chooses its picture.
4. The new room's picture and `ego` are shown.
5. Each area you come into runs its `on enter`, outer areas first. The caves' `on enter` adds 1 to `$cave_trips`.
6. Last, the room gets its bindings and runs its own `on enter`.

At the start of the game, and after a restart, every area of the starting room is entered, the island here. Restoring a saved game runs no handlers, as for rooms.

Messages wait for you to press Enter, so a message printed by an area's `on enter` is closed before the room's `on enter` runs. Anything the room shows, like the gulls, only appears after that. The caves' rooms show no objects, so their message comes first without hiding anything. The island has no `on enter`, so that the beach's gulls are there as soon as the game starts.

### Choosing a room's picture

A room's `picture` is the picture it is shown with. In a handler, `picture = NAME;` changes it, to any picture declared at the top of the file. Each visit to a room starts again with the picture it declares, if any.

A room's `on draw` handler runs each time you come into the room, before it is shown, and chooses the picture you will see first: only the picture it has chosen when it ends is shown. The cave mouth declares no picture, and chooses one with `if` and `else`: lit while the candle burns, dark once it is out. The pool declares its lit picture, and its `on draw` only changes it when the candle is already out. Either way, a dark room is dark from the moment you see it.

`on draw` runs after the areas you come into get their bindings, so the cave mouth sees a new `$candle` when you walk in from the cove, not the one you left with. It runs before the room's own bindings are set, so it cannot use them, unless they are `let` bindings whose values are known when the game is compiled. And as the room is not shown yet, it cannot `print`, `quit()` or `show` anything: that is for `on enter`.

Anywhere else, `picture = NAME;` changes the picture there and then. When the candle gutters out at the pool, `on enter` makes the pool dark before it prints the message, so you see it go dark. `ego`, and anything else shown, stays where it is. Changing to the picture already shown does nothing. A dark picture is drawn with the same lines as the lit one, so that `ego` can walk in the same places in both.

Saving a game keeps the picture you see, and restoring it shows that picture again, without running `on draw` or any other handler.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/07-into-the-caves
qvc island.qv -o island
```

[`art`](art) holds chapter 6's pictures and views, with their scripts, and the pictures of the two new rooms, lit and dark: `cave_mouth.agp` and `dark_cave_mouth.agp`, which [`cave_mouth.py`](art/cave_mouth.py) generates, and `underground_pool.agp` and `dark_underground_pool.agp`, which [`underground_pool.py`](art/underground_pool.py) generates. [`cove.py`](art/cove.py) now draws the mouth of the cave, under the steps. Run `python3 art/cave_mouth.py --preview cave_mouth.png --dark dark_cave_mouth.png` to see the pictures.

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes. F5, F7 and F9 save, restore and restart, as in [chapter 5](../05-the-turning-tide/README.md#saving-restoring-and-restarting).

## What happens

The game starts on the beach, as in chapter 6. Walk right into the cove, then up past the rock pool, and right along the foot of the cliff, into the cave. You light your candle, and when you close that message, the cave mouth is described. Walk right into the passage to reach the underground pool.

Walk back and forth between the cave mouth and the pool. Each time you come to the pool, your candle burns down: on the second visit it is burning low, and on the third, it goes out, and the pool goes dark before your eyes. After that, the pool is pitch dark, and the cave mouth is lit only by the daylight from the cove: both are dark as soon as you see them. Walking between the two rooms runs neither of the caves' handlers. Walk left out of the cave: you stumble into the daylight, and then the cove greets you. Go back into the cave, and you light a new candle for trip 2 into the caves, which lasts as long as the first, so the cave mouth is lit again. Leave before it goes out, and you blow it out instead.

The underground pool is joined to the sea, and the pool uses the island's `$tide` to know it. On the first trip, the tide is coming in, as the cove turned it on your first visit, and the pool is still. Coming out of the caves enters the cove, which turns the tide to high. Go straight back into the caves: with your new candle, the pool is brimming. The candle started again, but the tide did not, because it belongs to the island.

Coming back out of the caves takes you into the cove again, and the tide turns each time you come into the cove, so trips into the caves bring the crab's visit sooner. The gulls are as in chapter 6. Press Alt+Z to leave.

## Mistakes

An area's bindings cannot be used outside it. Try to give yourself a new candle in the cove, by adding `$candle = 3;` at the end of its `on enter`:

```text
        $tide = ($tide + 1) % $stages;
        $candle = 3;
```

`qvc` reports:

```text
error: cannot find variable `$candle`
   --> island.qv:204:9
    |
204 |         $candle = 3;
    |         ^^^^^^^
note: a variable `$candle` is declared in area `caves`
   --> island.qv:213:13
    |
213 |         var $candle = 3;
    |             ^^^^^^^
  = note: an area variable can only be used in its area, and in the rooms and areas declared in it
```

Declaring a binding twice in the same area, giving an area two `on enter` handlers, or declaring two areas with the same name, are errors too.

## Exercises

1. Add another `var $candle = 3;` to the underground pool, between its `on draw` and its `on enter`. How does the candle burn now, and what does the caves' `on exit` say when you leave? Why?
2. Move `var $cave_trips = 0;` from the island into the caves, before `$candle`. What does the caves' `on enter` say on each trip, and why?
3. Give the island an `on enter` that prints a welcome. When does it appear, and when do the beach's gulls appear?
4. Move the pool's `if $candle == 0 { picture = dark_pool_picture; }` from its `on draw` to the start of its `on enter`, and remove the empty `on draw`. What do you see when you come back to the pool after the candle has gone out? Why does `on draw` avoid it?
