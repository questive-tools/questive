# 1. Hello, World!

The smallest complete Questive game shows a message and ends. It introduces the player object, rooms, an event handler and the first two built-in functions.

Target: AGI 2.

## The game

[`hello.qv`](hello.qv):

```text
// Hello, World! in Questive.

object ego {
    location = hello;
}

room hello {
    on enter {
        print("Hello, World!");
        quit();
    }
}
```

## How it works

`//` starts a comment, which runs to the end of the line.

`object ego { ... }` declares `ego`, the player. Every game has one. Its `location` property names the room the player starts in, here `hello`. Property assignments end with a semicolon.

`room hello { ... }` declares a room called `hello`. Names are written in `snake_case`. The order of declarations does not matter, so `ego` can refer to a room declared after it.

`on enter { ... }` is an event handler. It runs each time the player enters the room, including when the game starts.

`print("Hello, World!");` shows the text in a message window and waits for the player to dismiss it. Text goes between double quotes. It is literal text, not formatting instructions: nothing in it is replaced or interpreted. It is still limited by the characters the target can display, described under [Mistakes](#mistakes), and the interpreter decides how it is wrapped and how the message window is laid out.

`quit();` ends the game immediately, without asking. Without it, the game would keep running on an empty screen after the message, with no way to leave it from inside the game. Keep `quit();` while experimenting, especially on real hardware.

Statements end with a semicolon, and braces group them into blocks.

## Build it

From the root of the repository, change to this chapter's directory, then compile the game:

```sh
cd docs/tutorial/01-hello-world
qvc hello.qv -o hello
```

If `qvc` is not found, install it first, as [Before you start](../README.md#before-you-start) describes.

This writes the game's AGI files into the `hello` directory, creating it if needed: `LOGDIR`, `PICDIR`, `VIEWDIR`, `SNDDIR`, `VOL.0`, `WORDS.TOK` and `OBJECT`. `qvc` will not replace existing game files in the directory unless you add `--force`. Other files in the directory are kept.

To check the game for errors without writing any files:

```sh
qvc --check hello.qv
```

## Play it

**ScummVM:** run it on the directory as a fan-made AGI game:

```sh
scummvm -p hello agi-fanmade
```

**Original interpreter:** copy the interpreter files of an AGI 2 game you own into the `hello` directory. For Sierra's interpreter version 2.936, as shipped with *Space Quest II*, those are `SIERRA.COM`, `AGI`, `AGIDATA.OVL`, the `*_GRAF.OVL` and `*_OBJS.OVL` files, and `HGC_FONT`. Copy only the interpreter, not the game's own `LOGDIR`, `VOL.*` or other data files. Then run `SIERRA.COM` in DOS, DOSBox-X or on real hardware.

## What happens

The screen is black, with "Hello, World!" in a message window. Press Enter to dismiss it, and the game ends: ScummVM closes, and the original interpreter returns to DOS.

## Mistakes

`qvc` reports errors with the line and column, and points at the problem. If `location` names a room that does not exist:

```text
error: cannot find room `helo`
 --> hello.qv:4:16
  |
4 |     location = helo;
  |                ^^^^
  = note: the game starts in the room named by `ego`'s `location` property
```

Some text cannot be displayed yet. AGI 2 messages may contain only printable ASCII characters, and not `%`, which Sierra's interpreter cannot display reliably. `qvc` reports either as an error.

## Exercises

1. Show a second message before quitting.
2. Rename the room to `start`. What else has to change?
3. Try `print("100%");` and read the error.
4. Declare `room hello` twice, or leave out `ego`, and read the errors.
