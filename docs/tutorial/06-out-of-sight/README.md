# 6. Out of Sight

Gulls are coming back to nest on the headland above the beach: a few more every time you visit. From the beach you can see the whole flock over the headland, and hear it, louder at high tide. From the cove, the cliff hides half of them.

This chapter is about where bindings can be declared, and how long they last: some only for a few lines, inside a handler or a block, and one that hides another binding of the same name.

Target: AGI 2.

## The game

[`island.qv`](island.qv):

```text
// Chapter 6 of the tutorial: out of sight. Gulls come back to nest on the
// headland, but from the cove you can only see some of them.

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
// falling.
let $stages = 4;
var $tide = 0;
var $beach_visits = 0;
var $found_crab = false;

// The gulls nesting on the headland.
var $gulls = 3;

room beach {
    picture = beach_picture;
    east = cove;

    on enter {
        $beach_visits += 1;

        // A few more gulls come back to the headland each time, up to 20.
        // $returning is only needed here, so it lives in a block of its own.
        {
            let $returning = $beach_visits % 3 + 1;
            if $gulls < 18 {
                $gulls += $returning;
            }
        }

        // The more gulls there are, the more you see over the headland. They
        // are shown before any message, so that they are there as soon as
        // you arrive.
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

    // The cliff hides half of the headland from the cove. In the cove,
    // $gulls means the gulls you can see from here: this binding hides the
    // global $gulls, which its initializer uses and does not change.
    let $gulls = $gulls / 2;

    // Worked out afresh each time you come into the cove.
    var $pool_covered = $tide == 2;
    let $crab_appears = $tide == 3 && !$found_crab;

    on enter {
        // The crab and the gulls are shown first, so that they are there as
        // soon as you arrive, before any message.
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
```

## What's new

Compared with chapter 5, there is a new global binding, `$gulls`, and three new kinds of declaration: one in a block, one in a handler, and a room binding with the same name as a global one. Six gulls join chapter 5's crab, to show how many gulls there are, and the messages count them.

### Bindings in handlers and blocks

So far, bindings have been declared outside any room, as globals, or directly in a room. They can also be declared in a handler, like `$noise` in the beach's `on enter`, or in a block, like `$returning`. These are local bindings. A local binding can be used from its declaration to the end of the block it is in, the closing `}`, and not after. Every time its declaration runs, it gets its starting value again: `$noise` starts from `$gulls` on each visit to the beach.

A block is any `{ ... }` of statements: the body of `on enter`, of an `if`, `else if` or `else`, or a block of its own. A block can stand on its own, as a statement, just to keep a binding out of the way. In the beach, `$returning` is only needed to add the returning gulls, so it lives in a block of its own, and the rest of `on enter` cannot see it. Two blocks one after the other may each declare a binding with the same name: they are different bindings.

Use a local binding for a value that only matters for a moment, and a global or room binding for one the game must remember. A local binding is gone when its block ends, so it can never remember anything from one visit to the next.

### `let` from values worked out as the game runs

A `let` can start from any binding, as chapter 5 showed: `let $returning = $beach_visits % 3 + 1;` starts from a `var`, so its value is only known when the game runs. It is still a `let`, so nothing can assign it afterwards. The cove's `let $gulls = $gulls / 2;` is the same: it is worked out each time you come into the cove, from however many gulls there are then.

### One name, two bindings

In the cove, `let $gulls = $gulls / 2;` declares a room binding with the same name as the global `$gulls`. It hides, or shadows, the global one: after its declaration, `$gulls` in the cove means the cove's binding, the gulls you can see from there. Its initializer is worked out before the new binding exists, so the `$gulls` in `$gulls / 2` is still the global one. Integers are whole numbers, so dividing drops any remainder, as `/` did in chapter 5: with five gulls on the headland, you can see two from the cove. The global is not changed, and outside the cove, `$gulls` means the global again.

A message shows a binding by its name, looked up as anywhere else, so in the cove, `"... you can see $gulls of them from here."` shows the cove's `$gulls`, and the beach's `"You count $gulls."` the global. With five gulls on the headland, the beach counts 5, and the cove shows 2. Once the cove's binding is declared, the cove cannot name the global any more: a message there cannot show both numbers.

A binding can shadow a binding of an outer scope: a room binding can shadow a global, and a local binding can shadow a global, a room binding, or a local binding of an enclosing block. The new binding can have a different type, and be a `var` where the other is a `let`, or the other way round. A name cannot be declared twice in the same block, or twice directly in the same room.

Shadowing takes effect from the declaration on. A handler written before the declaration still sees the global, so here the cove's binding is declared before `on enter`.

### The gulls

Rather than drawing every gull counted by `$gulls`, the game shows a few animated birds to represent the size of the flock: with 14 gulls on the headland, you see six. The six gulls are objects, like chapter 5's crab, and share one view. Each room shows the gulls that its `$gulls` calls for: `gull_1` and `gull_2` always on the beach, two more from 6 gulls, and the last two from 12. The `if`s are not chained with `else`, so the gulls add up: with 12 or more, all six are shown. In the cove, the same objects are shown at other places, over the cliff, and the `if`s test the cove's `$gulls`, the gulls you can see from there, so there are never more than three.

The gulls show how many there are, `$gulls`, not how much noise they make, `$noise`: high tide makes them louder, but there are no more of them. Like chapter 5's crab, the gulls are shown at the start of `on enter`, before any message, so that they are there as soon as you arrive. That is why the beach now adds the returning gulls before greeting you. The gulls flap their wings until you leave the room. Each starts at a different point in the flapping, so the flock does not flap in unison, though some gulls may share a pose at times.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/06-out-of-sight
qvc island.qv -o island
```

[`art`](art) holds chapter 5's pictures and views, with their scripts, unchanged, and the gulls' view, `gull.agv`, which [`gull.py`](art/gull.py) generates. Run `python3 art/gull.py --preview gull.png` to see its poses.

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes. F5, F7 and F9 save, restore and restart, as in [chapter 5](../05-the-turning-tide/README.md#saving-restoring-and-restarting).

## What happens

Two gulls are already flying over the headland when the beach greets you as in chapter 5, and then a few gulls wheel over the headland: you count 5. Walk right into the cove: one gull is over the cliff, the tide is out, and a gull drifts over the top of the cliff.

Each time you come back to the beach, more gulls have returned, and the headland gets noisier: you count 8 on your second visit. On your second visit there are four gulls in the sky, and on your fifth, six. On your third visit the tide is high, the waves have driven the gulls up onto the headland, and it is white with 9 gulls. From the cove you see half as many, so the cove's messages and gulls lag behind the beach's: on your second visit you can see 4 of the 8 from the cove, and by your fifth, gulls stream over the cliff in a noisy cloud, 7 of the beach's 14, and three of them are in the sky. Twenty gulls is the most, from your eighth visit.

The tide and the crab are as in chapter 5. Press Alt+Z to leave.

## Mistakes

A local binding cannot be used after its block. Move `$gulls += $returning;` out of the block, to just after its closing `}`, leaving the `if` empty:

```text
        {
            let $returning = $beach_visits % 3 + 1;
            if $gulls < 18 {
            }
        }
        $gulls += $returning;
```

`qvc` reports:

```text
error: cannot find variable `$returning`
  --> island.qv:86:19
   |
86 |         $gulls += $returning;
   |                   ^^^^^^^^^^
note: `$returning` is declared in a block here
  --> island.qv:82:17
   |
82 |             let $returning = $beach_visits % 3 + 1;
   |                 ^^^^^^^^^^
  = note: a variable declared in a block can only be used inside it
```

Using a local binding before its declaration, declaring it twice in the same block, or assigning to a `let`, like `$returning = 1;`, are errors too.

## Exercises

1. Declare `var $noise = $gulls;` before the block that adds the returning gulls, instead of after it. What changes, and why?
2. Move `let $gulls = $gulls / 2;` in the cove to after its `on enter`. What do the cove's messages show now, and how many gulls can you see over the cliff? Why?
3. Add `var $tide = 0;` to the cove, before `$pool_covered`. What happens to the tide, and why does the beach not notice?
