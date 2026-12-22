# The lighthouse keeper: views drawn as PNG frames

This example is a single room whose characters are drawn as PNG images, one file per frame, rather than in an AGI view editor. `qvc` reads the frames, checks them and builds the AGI views itself. It shows the workflow for an artist who draws in an ordinary paint program, such as Aseprite, GIMP or Krita.

It stands on its own, outside [the tutorial](../../tutorial/README.md), and assumes you can build and play a game as chapter 1 describes. The beach picture is chapter 4's.

```sh
qvc keeper.qv -o build
```

The keeper walks the beach with the arrow keys, lantern in hand, and a gull beats its wings over the sea.

## The game

```text
// The lighthouse keeper: a room whose characters are drawn as PNG frames.

object ego {
    location = shore;
    view = keeper_view;
    x = 80;
    y = 140;
}

picture shore_picture {
    file = "art/beach.agp";
}

// Four loops of four cels, drawn in a paint program: right, left, down
// and up.
view keeper_view {
    directory = "art/keeper/";
}

// One loop of four cels, which the gull cycles through.
view gull_view {
    directory = "art/gull/";
}

unmanaged object gull {
    view = gull_view;
}

room shore {
    picture = shore_picture;

    on enter {
        gull.show(36, 60);
        print("The lighthouse keeper walks the shore at dusk, lantern in hand. A gull wheels overhead.");
    }
}
```

A view declared with `directory` instead of `file` is built from the PNG files in that directory. The path is relative to the source file, like `file`'s.

## Naming the frames

Each frame is one cel of the view, in a file named `LL-CC.png`: a two-digit loop number, a dash and a two-digit cel number, both counted from 0. The keeper's directory holds:

```sh
art/keeper/00-00.png  00-01.png  00-02.png  00-03.png    # loop 0: walking right
art/keeper/01-00.png  01-01.png  01-02.png  01-03.png    # loop 1: walking left
art/keeper/02-00.png  02-01.png  02-02.png  02-03.png    # loop 2: walking down
art/keeper/03-00.png  03-01.png  03-02.png  03-03.png    # loop 3: walking up
```

- Loops and cels are numbered from 0 with no gaps. A missing frame, such as `00-02.png` when `00-03.png` exists, is an error naming it.
- A walking character turns to face the way it walks if its view has two or more loops. With four, like the keeper's, they face right, left, down and up, in that order. With more than four, the first four do, and walking never shows the others. With two or three, loops 0 and 1 face right and left, and the character keeps the loop it has when it walks straight up or down. With one loop, the loop never changes as it walks. Cel 0 of each loop is the pose `ego` stands in when it stops, and it is also the first step of its walk, which cycles through every cel. If the standing pose should not be part of the walk, give the view `walk_from = 1;`, as [the stowaway](../the-stowaway/README.md) does.
- Other files in the directory are ignored if their names do not end in `.png`, so notes, `.aseprite` or `.xcf` project files and folders of old drafts can live beside the frames. A `.png` file not named like a frame, such as `00-01-old.png`, is an error, so that a misnamed frame is never left out silently.
- The `.png` ending may be in any case, so `00-00.PNG` is a frame too, but the numbers must not repeat: `00-00.png` and `00-00.PNG` side by side, which a case-sensitive file system allows, is an error. Keep to one spelling, such as lower case, so that the directory means the same on Windows, macOS and Linux.
- A view can be built up a little at a time: one loop of one cel is a complete view.

## Drawing the frames

AGI's pictures are 160 pixels wide and 168 high, and its pixels are twice as wide as they are high. Draw each AGI pixel as **two identical pixels side by side**, so the image looks right in a paint program at its real shape: the keeper is 7 AGI pixels wide, so each of his frames is 14 pixels wide and 16 high. A frame may be up to 320 × 168 pixels.

- **Width.** A frame's width is even, and pixels 0 and 1, 2 and 3, and so on, are the same. An opaque pair must match exactly; a pair of fully transparent pixels always counts as the same, whatever colours the paint program kept under the transparency. A pair that differs is an error giving its position, so an image drawn at the wrong scale is reported rather than squashed.
- **Transparency.** Every pixel is fully transparent or fully opaque. Turn off anti-aliasing and soft brushes: a partly transparent pixel is an error.
- **Colours.** Every opaque pixel is one of the 16 EGA colours, listed in [the AGI backend](../../agi-backend.md#views-from-png-frames), and one frame may use at most 15 of them, as AGI needs one colour that the cel does not use to mark its transparent pixels. Loading the palette into the paint program and drawing only with it is the easiest way to keep to it.
- **Same widths when walking.** Give all the cels of a walking loop the same width. The interpreter tests the width of the cel being shown against obstacles, so a loop whose cels differ in width can stop `ego` near them, and `qvc` warns about it.
- **Saving.** Save as an ordinary PNG with 8 bits per channel, in any colour type: indexed, greyscale or RGB, with or without alpha. Animated PNGs and 16-bit images are errors. Colour profiles and gamma settings are ignored: the colour stored in the file is the colour used.

### Loops are drawn, not mirrored

The keeper carries his lantern in his right hand. Walking right, that hand is the nearer one, and the lantern swings in front of him; walking left, it is the further one, and the lantern hangs at his back. Mirroring the right-facing cels would have put it in his left hand. `qvc` never mirrors a loop for you: each loop is stored as drawn, so details like this stay as the artist drew them. A view whose left loop is simply its right loop flipped still has to have both loops drawn.

## Checking the frames

`qvc --check keeper.qv` reads and checks every frame without writing a game. Every problem is reported at the `directory` string and names the file, and a problem with particular pixels gives the position of the first and how many others there are, counted from x = 0, y = 0 at the top left of the image. Every bad frame is reported at once.

Paint programs sometimes save colours that are slightly off. Here, every black pixel in the second cel of the right-facing loop, the keeper's eye and his boots, was saved as `#010100` instead of black, `#000000`. The eye is the first, at x = 8, y = 2, and the eye and boots are 10 image pixels in all:

```console
error: `art/keeper/00-01.png` uses colours that are not in the EGA palette
  --> keeper.qv:17:17
   |
17 |     directory = "art/keeper/";
   |                 ^^^^^^^^^^^^^
  = note: #010100 in 10 pixels, the first at x = 8, y = 2
  = note: with `palette = strict`, every opaque pixel must be exactly one of the 16 EGA colours, such as #000000 (black) or #AA5500 (brown)
```

The frame can be fixed in the paint program. Or, while the art is still changing, the view can ask for such colours to be mapped to the nearest EGA colour, with `palette = normalize`:

```text
view keeper_view {
    directory = "art/keeper/";
    palette = normalize;
}
```

The game is then built, with a warning for each frame that needed it, saying what each colour became:

```console
warning: `art/keeper/00-01.png` has colours that are not in the EGA palette, which were mapped to the nearest
  --> keeper.qv:17:17
   |
17 |     directory = "art/keeper/";
   |                 ^^^^^^^^^^^^^
  = note: #010100 in 10 pixels, the first at x = 8, y = 2, became #000000 (black)
  = note: with `palette = normalize`, the nearest is the EGA colour at the smallest squared distance in RGB, the lower-numbered if two are as near
```

`palette = normalize` only changes colours. A frame with partly transparent pixels, pairs that differ or an odd width is still an error. The default, `palette = strict`, is the one to finish with, so that every colour in the game is one the artist chose.

## The artwork

The frames are original drawings made for Questive, MIT licensed like the rest of the repository. An artist would draw them in a paint program; here they are drawn as rows of letters in [`art/frames.py`](art/frames.py), which writes the PNG files, so that the drawing can be reviewed as text. It never deletes a file: if a frame it would write has been changed, or a view's directory holds `.png` files it does not draw, it stops without writing anything, so an artist's own changes to the example are never lost. `--overwrite` replaces changed frames, and `--out DIR` writes a fresh copy elsewhere. `art/beach.agp` is a copy of chapter 4's beach.
