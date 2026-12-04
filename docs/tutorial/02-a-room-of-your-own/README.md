# 2. A Room of Your Own

This chapter starts the adventure that the rest of the tutorial builds on: a visit to Gull Island and its old lighthouse. Each later chapter extends this game. The first step is a room with a picture: the beach where the player arrives.

Target: AGI 2.

## The game

[`island.qv`](island.qv):

```text
// Chapter 2 of the tutorial: the first room of the island adventure.

object ego {
    location = beach;
}

picture beach_picture {
    file = "art/beach.agp";
}

room beach {
    picture = beach_picture;

    on enter {
        print("You are on a sandy beach on Gull Island. Above you, the old lighthouse stands on its headland.");
        quit();
    }
}
```

## What's new

Compared with [chapter 1](../01-hello-world/README.md), the game declares a picture and gives the room a `picture` property.

`picture beach_picture { ... }` declares a picture called `beach_picture`. Its only property, `file`, is the path of the picture file. The path is relative to the directory of the source file, not to the directory you run `qvc` from, and uses `/` between directories on every operating system, Windows included. Here the file is `art/beach.agp`, next to `island.qv`.

Pictures share their names with rooms and objects, so a picture cannot have the same name as a room. That is why the picture is called `beach_picture` rather than `beach`.

`picture = beach_picture;` gives the room its background. The picture is drawn when the player enters the room, before `on enter` runs, so the message appears over it. Properties and handlers can be written in any order inside a room. A room without a `picture`, like chapter 1's, has a black background.

The game still ends with `quit();`. [Chapter 3](../03-meet-ego/README.md) keeps the game running, and shows how the player leaves it.

## The picture

An AGI picture is not an image but a list of drawing commands: choose a colour, draw lines, flood-fill an area. Pictures are usually made with an AGI picture editor, such as [WinAGI](https://github.com/AGKorson/WinAGI-GDS) or [Qt AGI Studio](https://github.com/Deledrius/agistudio), and exported as a raw picture resource. WinAGI calls these exports `.agp` files and AGI Studio calls them `PICTURE.NNN`. `qvc` takes the exported file as it is, checks it, and packages it unchanged. The file's name and extension do not matter; the `picture` declaration says what it is.

[`art/beach.agp`](art/beach.agp) was written for this tutorial without an editor. [`art/beach.py`](art/beach.py) generates it from a short list of drawing commands, so you can read exactly how it is drawn, change it, and regenerate it with Python 3:

```sh
python3 art/beach.py
```

The script can also write an approximate preview, `python3 art/beach.py --preview beach.png`, though the interpreters are the real test. Both the picture and the script are part of Questive and MIT licensed.

An AGI picture also has a second, invisible layer, the priority screen, which controls where characters can walk and what they appear in front of. This picture leaves it empty; the next chapter needs it.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/02-a-room-of-your-own
qvc island.qv -o island
```

This writes the game into the `island` directory. The picture is in `VOL.0`, and `PICDIR` now has an entry for it.

## Play it

As in chapter 1, run the directory in ScummVM:

```sh
scummvm -p island agi-fanmade
```

or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

The beach appears: sea and sky on the left, the lighthouse on its green headland on the right, and a rowing boat on the sand. The message appears in a window over the picture. Press Enter, and the game ends.

## Mistakes

`qvc` checks that a `picture` property names a picture. If it names the room instead:

```text
error: `picture` must name a picture
  --> island.qv:12:15
   |
12 |     picture = beach;
   |               ^^^^^ `beach` is a room
note: declared here
  --> island.qv:11:6
   |
11 | room beach {
   |      ^^^^^

warning: picture `beach_picture` is never used
 --> island.qv:7:9
  |
7 | picture beach_picture {
  |         ^^^^^^^^^^^^^
  = note: it is still checked, but not included in the game
```

The warning follows from the error: no room uses `beach_picture` any more. A warning alone does not stop the game from being built.

If the file cannot be found, the error points at the path. If the file is not a valid AGI picture, the error gives the byte offset of the problem within the file. `qvc` never repairs a picture: fix it in the editor and export it again. Some editors write related formats, such as files that keep a 5-byte `VOL` header, JSON pictures, or AGI 3 pictures with packed colours, and `qvc` says so when it recognises one.

## Exercises

1. Change the message, keeping `quit();`.
2. Rename `beach_picture` to `beach`. What does `qvc` report?
3. Change `art/beach.py` to give the boat a different colour, regenerate the picture and rebuild the game.
4. Move `island.qv` into another directory. What do you have to change so that it still finds its picture?
