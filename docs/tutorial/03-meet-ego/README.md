# 3. Meet Ego

This chapter puts the player on the beach from [chapter 2](../02-a-room-of-your-own/README.md). `ego` gets a view, the picture of a character, and a starting position, and you walk it around the beach with the arrow keys. The beach picture gains a rock to walk behind, and invisible lines that keep `ego` on the sand.

Target: AGI 2.

## The game

[`island.qv`](island.qv):

```text
// Chapter 3 of the tutorial: ego arrives on the beach.

object ego {
    location = beach;
    view = ego_view;
    x = 80;
    y = 140;
}

picture beach_picture {
    file = "art/beach.agp";
}

view ego_view {
    file = "art/ego.agv";
}

room beach {
    picture = beach_picture;

    on enter {
        print("You are on a sandy beach on Gull Island. Above you, the old lighthouse stands on its headland.");
    }
}
```

## What's new

Compared with chapter 2, the game declares a view, gives `ego` that view and a starting position, and no longer quits on its own.

`view ego_view { ... }` declares a view, just as `picture` declares a picture: its only property, `file`, is the path of the view file, relative to the source file. Views share their names with rooms, objects and pictures, so the view is called `ego_view` rather than `ego`.

`view = ego_view;` shows `ego` with that view. `x = 80;` and `y = 140;` say where `ego` stands when the game starts. They are the first numbers in the tutorial: whole numbers written in decimal, without a sign or leading zeros. `x` and `y` go together, and an `ego` with a view must have both, so that it never appears somewhere you did not choose.

What the numbers mean belongs to the target. On AGI, the picture is 160 pixels wide and 168 high, `x` is the column of `ego`'s left edge, and `y` is the row of its feet. So `ego` starts on the sand between the boat and the rock. `qvc` checks that `ego` starts where the interpreter will really draw it: entirely on the screen, and below the horizon at row 36, above which the interpreter does not let `ego` stand.

The position applies only when the game starts. [Chapter 4](../04-a-world-to-explore/README.md) adds a second room and says where `ego` appears when it walks into one.

`quit();` is gone. Chapter 2 had to end the game itself, because there was no other way out; now every game can be left with Alt+Z (see [Play it](#play-it)), so the beach stays on screen for you to explore.

## The view

An AGI view holds a character's animation as loops, one for each direction it can face, each a sequence of pictures called cels. A walking character has four loops, in the order the interpreter expects: walking right, left, down (towards you) and up (away from you). The interpreter picks the loop from the direction `ego` walks, and shows its cels one after another as it goes.

[`art/ego.agv`](art/ego.agv) is the visitor in a blue jumper. Like the beach, it was written for this tutorial without an editor: [`art/ego.py`](art/ego.py) draws each cel as rows of letters, one per pixel, and encodes them as an AGI view. Regenerate it, and see every cel, with Python 3:

```sh
python3 art/ego.py --preview ego.png
```

Views are usually drawn with an editor such as [WinAGI](https://github.com/AGKorson/WinAGI-GDS) or [Qt AGI Studio](https://github.com/Deledrius/agistudio) and exported as a raw view resource, which WinAGI calls an `.agv` file and AGI Studio `VIEW.NNN`. As with pictures, `qvc` checks the file and packages it unchanged.

Cel 0 of each loop is `ego` standing, with its legs together. The interpreter animates the loop while `ego` walks, and when it stops, the game shows cel 0, so it stands rather than walking on the spot. The AGI view format gives cel 0 no special meaning: treating it as the standing pose is a convention of `qvc`, so a view for `ego` should draw it standing in cel 0 of each loop. Here that is also a step of the walk, as its legs pass each other. If the standing pose should not be part of the walk, the view can say so with `walk_from = 1;`, as [the stowaway](../../examples/the-stowaway/README.md) does.

Walking left is walking right seen in a mirror, so the left loop stores no cels of its own: it shares the right loop's cels, marked as mirrored. The interpreter turns a mirrored cel around in place, in the bytes it occupies, each time `ego` changes between the two loops. A turned-around cel can need more bytes than the original, so a mirrored cel must leave room for that. `ego.py` works out how much, and `qvc` checks it, rejecting a view that does not leave enough. AGI editors that support mirroring do this for you.

## Priority and control lines

As chapter 2 mentioned, an AGI picture has a second, invisible layer, the priority screen. This chapter's [`art/beach.py`](art/beach.py) draws it:

```sh
python3 art/beach.py --preview beach.png --priority priority.png
```

The priority screen decides what `ego` appears in front of. The interpreter gives `ego` a priority from how far down the screen its feet are: the lower it stands, the nearer it is, and the higher its priority. It draws `ego` over the picture only where the picture's priority is no higher. The rock has the priority of the row it stands on, so when `ego` walks behind it, with its feet further up the beach than the rock's foot, the rock hides it; in front of it, `ego` is drawn over the rock.

Priority values 0 to 3 are not priorities but control lines, which the player never sees. A line of priority 0 blocks movement: `ego` cannot step onto it. This picture draws one along the shoreline, so that `ego` cannot walk into the sea or up the headland, and a box around the foot of the rock and around the boat, so that `ego` walks around them rather than through them.

None of this needs any Questive code: the interpreter moves `ego`, animates it, keeps it behind the rock and stops it at the lines by itself.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/03-meet-ego
qvc island.qv -o island
```

The picture and the view are both in `VOL.0`, after the logics, and `VIEWDIR` has an entry for the view.

## Play it

Run the directory in ScummVM:

```sh
scummvm -p island agi-fanmade
```

or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

The beach appears with `ego` standing on the sand, and the message window over it. Press Enter to close it.

Press an arrow key, and `ego` walks that way, facing the way it goes, until you press the same key again, press another arrow key, or it reaches something it cannot cross: the shoreline, the boat, the foot of the rock or the edge of the screen. When it stops, it stands still, still facing the same way. Walk up the beach and then along behind the rock, and only `ego`'s head shows over it. Walk along in front of it, lower down the screen, and `ego` is drawn over the rock.

Press Alt+Z to leave. The interpreter asks first: Enter quits, and Esc takes you back to the beach.

## Mistakes

`qvc` checks the starting position against the view. Put `ego` up in the sky, with `y = 30;`:

```text
error: `y` is out of range for AGI
 --> island.qv:7:9
  |
7 |     y = 30;
  |         ^^ must be from 37 to 167
  = note: on AGI, `y` is the row of `ego`'s bottom edge, and the screen is 168 pixels high
  = note: `ego` is first drawn with cel 0 of loop 0 of its view, which is 7 by 16 pixels
  = note: the interpreter moves `ego` below the horizon, which is at row 36 when a room starts
```

The valid range also depends on the view, because `ego`'s whole first cel must fit on the screen: a wider cel needs a smaller `x`, and a cel more than 38 pixels high needs a `y` larger than 37.

The starting position is not checked against the control lines. If `ego` starts on a block line, the interpreter moves it to a nearby place where it can stand.

Leaving out `y` altogether, writing `y = -140;` or `y = 0140;`, or giving `ego` a view without `x` and `y`, are errors too.

## Exercises

1. Start `ego` on the other side of the rock. Which `x` values put it there without touching the rock's box?
2. Change the colour of `ego`'s jumper in `art/ego.py`, regenerate the view and rebuild the game.
3. In `art/beach.py`, remove the block line around the boat. What happens when `ego` walks into the boat?
4. Make `ego` wider by adding a column to its cels. How does the largest valid `x` change?
