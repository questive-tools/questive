# The stowaway: a standing pose outside the walk

A sailor slips ashore. He walks with a swing of his arms, stands with his hands on his hips, and hides in a barrel. This example shows `walk_from`, which keeps the pose `ego` stands in out of its walk.

It stands on its own, outside [the tutorial](../../tutorial/README.md), and assumes you can build and play a game as chapter 1 describes. The sailor and his barrel are drawn as PNG frames, as [the lighthouse keeper](../lighthouse-keeper/README.md) explains, and the beach is the keeper's. F6 is handled as in [keyboard shortcuts](../keyboard-shortcuts/README.md).

```sh
qvc stowaway.qv -o build
```

## The game

```text
// The stowaway: a sailor who stands in a pose that is not part of his walk,
// and hides in a barrel. It uses the lighthouse keeper's beach.

var $hiding = false;

object ego {
    location = shore;
    view = sailor_view;
    x = 80;
    y = 140;
}

picture shore_picture {
    file = "../lighthouse-keeper/art/beach.agp";
}

// Cel 0 of each loop is the sailor standing, hands on hips. He walks with
// the cels after it: four to the right and left, and two down and up.
view sailor_view {
    directory = "art/sailor/";
    walk_from = 1;
}

// One loop of one cel, which is all a barrel needs.
view barrel_view {
    directory = "art/barrel/";
}

room shore {
    picture = shore_picture;

    on enter {
        print("You have slipped ashore. If anyone comes, press F6 to hide in your barrel, and F6 again to come out.");
    }

    // The sailor can change as he walks: a barrel that creeps along the
    // beach is hardly noticed at all.
    on key(F6) {
        if $hiding {
            ego.set_view(sailor_view);
        } else {
            ego.set_view(barrel_view);
        }
        $hiding = !$hiding;
    }
}
```

## Standing and walking

When `ego` stops, it shows cel 0 of its loop, the standing pose. Normally cel 0 is also a step of the walk: walking goes through every cel of the loop and round to cel 0 again. That suits a character like the keeper, whose standing pose is also the moment his legs pass each other, and needs no extra frame.

The sailor's standing pose is not a step. If cel 0 were part of his walk, he would put his hands on his hips for a moment on every round. `walk_from = 1;` starts the walk at cel 1 instead:

| | Standing | Walking right |
|---|---|---|
| `walk_from = 0;`, or without it | cel 0 | 1, 2, 3, 4, 0, 1, 2, 3, 4, 0, ... |
| `walk_from = 1;` | cel 0 | 1, 2, 3, 4, 1, 2, 3, 4, ... |

- The frames are named as always. The sailor's `00-00.png` is him standing, and `00-01.png` to `00-04.png` are his steps to the right.
- The loops need not be the same length. The sailor has four steps to the side and two down and up. When he turns between loops of different lengths, he starts the new one at its first step.
- A loop of one cel shows that cel, standing or walking, so a view can have `walk_from = 1;` before its steps are drawn.
- `walk_from` belongs to the view, so it applies whenever `ego` has that view, and the barrel does not need it. It says how `ego` walks: an unmanaged object with the view still cycles through every cel of its loop.
- It works the same for a view with `file`.

## Mistakes

The walk starts at cel 0 or cel 1. With `walk_from = 2;`:

```text
error: `walk_from` must be `0` or `1`
  --> stowaway.qv:21:17
   |
21 |     walk_from = 2;
   |                 ^
  = note: it is the first cel `ego` walks with: with `0`, the default, every cel of a loop is part of the walk, and with `1`, cel 0 is only shown standing
```
