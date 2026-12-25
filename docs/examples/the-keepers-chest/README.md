# The keeper's chest: verbs of your own

An old chest lies on the shore, and the player can look at it, and unlock it with the right key. This example shows `verb`, which adds commands to a game beyond the built-in `take`, `drop` and `inventory`, and how objects and rooms respond to them.

It stands on its own, outside [the tutorial](../../tutorial/README.md), and assumes you can build and play a game as chapter 1 describes, and know objects and their `words` from chapter 9. It uses [the lighthouse keeper](../lighthouse-keeper/README.md)'s frames and beach picture, through `..` in their paths, which are relative to the source file as always.

```sh
qvc chest.qv -o build
```

Type `look`, `look at chest`, `light lantern`, and, once you have taken the key, `unlock chest with key`. Then try the same on other things, such as `light key` and `unlock chest with lantern`.

## The game

```text
// The keeper's chest: verbs of the author's own, what they do by default,
// and how objects and rooms respond to them. It uses the lighthouse keeper's
// frames and beach picture.

object ego {
    location = shore;
    view = keeper_view;
    x = 80;
    y = 140;
}

picture shore_picture {
    file = "../lighthouse-keeper/art/beach.agp";
}

// Four loops: right, left, down and up.
view keeper_view {
    directory = "../lighthouse-keeper/art/keeper/";
}

var $lit = false;
var $open = false;

// Scenery: with words and a location, but no name, the chest can be named
// but not carried.
object chest {
    words = "chest", "box";
    location = shore;

    on examine {
        if $open {
            print("It is full of old charts.");
        } else {
            print("It has a brass lock.");
        }
    }

    // Only for the key. Anything else gets the verb's default.
    on unlock(key) {
        if $open {
            print("It is open already.");
        } else {
            $open = true;
            print("The lock clicks, and the lid creaks open.");
        }
    }
}

object key {
    name = "a brass key";
    words = "key";
    location = shore;
}

// Its word light is the verb's too: "light light" lights it.
object lantern {
    name = "a lantern";
    words = "lantern", "light";
    location = ego;

    // The default, and then more.
    on examine {
        default();

        if $lit {
            print("It burns with a steady flame.");
        }
    }

    on light {
        if $lit {
            print("It is burning already.");
        } else {
            $lit = true;
            print("You strike a match, and the lantern glows.");
        }
    }
}

// A verb without an object.
verb look {
    grammar = "look", "look around";

    default {
        print("You see nothing special.");
    }
}

// "look around" still means the verb above, as no object is called around.
verb examine {
    grammar = "examine <object>", "look at <object>", "look <object>";

    default {
        print("You see nothing special about it.");
    }
}

// What is lit must be carried.
verb light {
    grammar = "light <held>";

    default {
        print("It doesn't burn.");
    }
}

// Two objects: the first must be here, and the second must be carried.
verb unlock {
    grammar = "unlock <object> with <held>", "open <object> with <held>";

    default {
        print("That doesn't work.");
    }
}

// More ways to say take and drop, which are built in.
verb take {
    grammar = "pick up <object>";
}

verb drop {
    grammar = "put down <held>";
}

room shore {
    picture = shore_picture;

    on enter {
        print("Try look, look at chest, light lantern, or unlock chest with key.");
    }

    // What there is to see is the room's to say.
    on look {
        if key.is_in(shore) {
            print("An old chest lies on the sand, with a brass key beside it.");
        } else {
            print("An old chest lies on the sand.");
        }
    }

    // For anything that has no on drop of its own.
    on drop {
        default();
        print("It sinks a little into the sand.");
    }
}
```

## Sentences

A verb's `grammar` is a list of the sentences that mean it. A sentence is a whole line, so `look at chest carefully` is not understood. `<object>` stands for any managed object with `words`, and `<held>` for one the player must carry. Every sentence of a verb names the same objects in the same order, so `look` and `look at <object>` are two verbs, not one.

The player can still add `the`, `a` or `an` anywhere, and type in capitals: `Look at the chest!` is `look at chest`.

Before a verb runs, the game checks that each `<object>` is in the room or carried, and that each `<held>` is carried, and otherwise answers `You don't see that here.` or `You aren't carrying that.`

`take` and `drop` can have more sentences too. `verb take` adds `pick up <object>` to the ones that are built in, so `pick up key` does exactly what `take key` does, with the same checks, handlers and responses. A sentence of `take` has one `<object>`, and one of `drop` has one `<held>`. They have a `default` of their own, so they cannot be given another.

## The default block

`default` is what the verb does when the object says nothing of its own: `examine key` is answered `You see nothing special about it.` Its statements are those an object's `on take` can have.

The chest has `words` but no `name`, so it is scenery: it can be looked at, but `take chest` is answered `You can't take that.`

## How objects respond

An object responds to a verb with a handler of its own, as it does to `take` and `drop`. `on light` in `lantern` runs for `light lantern` instead of the verb's `default`, and remembers in the global `$lit` that the lantern burns. The checks still come first, so it runs only while the lantern is carried.

A handler is written in the first object of the sentence, and can name the second: `on unlock(key)` in `chest` runs only for `unlock chest with key`. With the lantern, the chest has nothing to say, and the `default` answers `That doesn't work.` An `on unlock` without an object would respond to everything else the player tries.

`default();` runs the verb's `default` block from a handler. The lantern's `on examine` uses it to say what every object says, and then that it burns.

## How rooms respond

A room can have the same handlers, for whatever the player names. A verb without an object, such as `look`, can only be handled there, since no object is named: `on look` in `shore` says what can be seen on the shore, and another room would say something else.

A room can respond to `take` and `drop` too. `on drop` in `shore` drops the object with `default();`, and adds a line of its own. The usual checks come first, so `drop chest` is still answered `You aren't carrying that.`

An object's own handler comes before the room's, and the room's before one in the area it is in. The verb's `default` is what happens when none of them responds.

## One meaning for each line

A line can mean only one thing, and `qvc` checks that no two sentences could match the same one. `look around` and `look <object>` are fine together while no object is called `around`. If the chest had that word, `qvc` would point at the second sentence:

```console
error: the verb `take` is already declared
   --> chest.qv:117:6
    |
117 | verb take {
    |      ^^^^
  = note: adding sentences to it is not supported yet

error: the verb `drop` is already declared
   --> chest.qv:121:6
    |
121 | verb drop {
    |      ^^^^
  = note: adding sentences to it is not supported yet

error: `look <object>` can match the same line as `look around`
  --> chest.qv:91:55
   |
91 |     grammar = "examine <object>", "look at <object>", "look <object>";
   |                                                       ^^^^^^^^^^^^^^^
note: the first sentence is here
  --> chest.qv:82:23
   |
82 |     grammar = "look", "look around";
   |                       ^^^^^^^^^^^^^
note: `around` is a word of `chest`
  --> chest.qv:27:22
   |
27 |     words = "chest", "around";
   |                      ^^^^^^^^
  = note: a line the player types can mean only one thing
```
