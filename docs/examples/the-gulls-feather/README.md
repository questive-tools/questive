# The gull's feather: changing ego's view

The lighthouse keeper finds a gull's feather on the shore, and while he carries it, he is a gull. This example shows `ego.set_view`, which gives `ego` another view as the game runs, both at once in an object's handler and as a room is drawn.

It stands on its own, outside [the tutorial](../../tutorial/README.md), and assumes you can build and play a game as chapter 1 describes, and know objects and their handlers from chapter 9. It uses [the lighthouse keeper](../lighthouse-keeper/README.md)'s frames and beach picture, and chapter 4's cove, through `..` in their paths, which are relative to the source file as always.

```sh
qvc feather.qv -o build
```

Type `take feather` on the shore and the keeper becomes a gull. Walk east into the cove and he is the keeper again; walk back west, still carrying the feather, and he is a gull once more. `drop feather` ends it, wherever he is. Dropped in the cove, the feather stays there, and taking it again there is only taking a feather: its magic works only where it was found.

## The game

```text
// The gull's feather: the lighthouse keeper finds a feather on the shore,
// and while he carries it he is a gull. It uses the lighthouse keeper's
// frames and chapter 4's pictures.

object ego {
    location = shore;
    view = keeper_view;
    x = 80;
    y = 140;
}

picture shore_picture {
    file = "../lighthouse-keeper/art/beach.agp";
}

picture cove_picture {
    file = "../../tutorial/04-a-world-to-explore/art/cove.agp";
}

// Four loops: right, left, down and up.
view keeper_view {
    directory = "../lighthouse-keeper/art/keeper/";
}

// One loop, which the gull shows whichever way it goes.
view gull_view {
    directory = "../lighthouse-keeper/art/gull/";
}

object feather {
    name = "a gull's feather";
    words = "feather";
    location = shore;

    // On the shore, the feather is given to ego here, rather than with
    // default(), which would also print "Taken.". The new view is drawn
    // once the message is dismissed. Its magic does not reach the cove,
    // where it is taken as usual.
    on take {
        if feather.is_in(shore) {
            feather.move_to(ego);
            print("As you pick up the feather, your arms become wings.");
            ego.set_view(gull_view);
        } else {
            default();
        }
    }

    // Dropped as usual, with "Dropped.", in whichever room ego is in.
    on drop {
        default();
        ego.set_view(keeper_view);
    }
}

room shore {
    picture = shore_picture;
    east = cove;

    // on draw runs before the keeper is drawn, so he arrives as he will
    // be: a gull if he carries the feather.
    on draw {
        if ego.has(feather) {
            ego.set_view(gull_view);
        }
    }

    on enter {
        if feather.is_in(shore) {
            print("A feather lies on the sand. Type take feather, or drop feather.");
        } else if ego.has(feather) {
            print("You glide over the shore on the evening wind.");
        } else {
            print("The sand is bare. You left the feather in the cove.");
        }
    }
}

room cove {
    picture = cove_picture;
    west = shore;

    // The feather's magic does not reach the cove.
    on draw {
        ego.set_view(keeper_view);
    }

    on enter {
        if ego.has(feather) {
            print("In the shadow of the headland, the feather is only a feather.");
        }
    }
}
```

## Changing the view at once

`on take` tests where the feather is, with `feather.is_in(shore)`. Taken on the shore, it is given to `ego` with `feather.move_to(ego);` instead of `default();`, which would also print `Taken.`, and `ego.set_view(gull_view);` gives `ego` the gull's view at once: it walks as the gull from then on, and keeps the view as it goes from room to room until another `set_view` changes it. The view is saved with the game, and restarting gives `ego` its own view, `keeper_view`, again.

The interpreter draws the new view when it next updates the screen, which is after the message is dismissed. So the message comes first: the keeper picks up the feather, and once the player has read about it, he is a gull. A message printed after `set_view` would show `ego` still drawn with its old view.

`ego` keeps its position, and the loop it shows if the new view has that loop, and otherwise shows loop 0. The gull has only loop 0, so whichever way the keeper faced, the gull shows its one loop, and when the feather is dropped the keeper is given loop 0 back and faces right, whichever way the gull was going. Which way `ego` faced is the one thing a view with fewer loops loses.

## Choosing the view a room is entered with

In `on draw`, `set_view` does not change `ego` in the room being left. It only chooses the view `ego` enters with, and is drawn with, so the keeper never appears in the cove as a gull, even for a moment. The cove always gives him his own view. The shore gives him the gull's only while he carries the feather, which `ego.has(feather)` tests. Its `on enter` says where the feather is: on the sand, in his grasp, or left in the cove.

The shore is also where the game starts, and its `on draw` runs before the keeper is first placed. So `qvc` checks the keeper's starting position, `x` and `y`, against the gull's view as well as his own, as he may be drawn with either. The keeper is 7 AGI pixels wide and the gull 8, so `x = 153` would suit the keeper, but not the gull:

```console
error: `x` is out of range for AGI
 --> feather.qv:8:9
  |
8 |     x = 153;
  |         ^^^ must be from 0 to 152
  = note: on AGI, `x` is the column of `ego`'s left edge, and the screen is 160 pixels wide
  = note: `ego` is first drawn with cel 0 of loop 0 of view `gull_view`, which is 8 by 4 pixels
note: the starting room's `on draw` can give `ego` view `gull_view` here
  --> feather.qv:64:13
   |
64 |             ego.set_view(gull_view);
   |             ^^^^^^^^^^^^^^^^^^^^^^^
```

Every `set_view` in the starting room's `on draw` counts, whatever its condition, as `qvc` does not work out whether `ego` can carry the feather when the game starts.

## Limits

Each view `ego` may have counts towards what a room may load (see [Changing ego's view](../../agi-backend.md#changing-egos-view) in the AGI backend), and its walking loops are checked like those of `ego`'s own view. The gull's single loop never turns to face the way it flies: with one loop, the interpreter never changes it.
