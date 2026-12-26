# The lamplighter: methods

You have a lantern, a torch and a candle on a windy shore. All three are lamps, and each lights in its own way. This example shows `method`, which gives a name to code that belongs to an object, so that several places can run it.

It stands on its own, outside [the tutorial](../../tutorial/README.md), and assumes you can build and play a game as chapter 1 describes, know verbs from [chapter 10](../../tutorial/10-the-keepers-logbook/README.md), and have seen traits in [the night watch](../the-night-watch/README.md). It uses [the lighthouse keeper](../lighthouse-keeper/README.md)'s frames and beach picture, through `..` in their paths, which are relative to the source file as always.

```sh
qvc lamplighter.qv -o build
```

Type `light lantern`, `light torch`, `light candle` and `snuff lantern`. Then `wait` for the wind, and press F6 to light everything at once.

## The game

```text
// The lamplighter: methods, which are code with a name that belongs to an
// object. It uses the lighthouse keeper's frames and beach picture.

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

// What every lamp does. The handlers only say when: the methods can be
// called by anything else too, and an object can replace one.
trait Lamp {
    var $lit = false;

    method light() {
        if $lit {
            print("It is burning already.");
        } else {
            $lit = true;
            print("It glows.");
        }
    }

    // Says nothing, so that whatever calls it can say what happened.
    method snuff() {
        $lit = false;
    }

    on light {
        self.light();
    }

    on snuff {
        if $lit {
            self.snuff();
            print("You put it out.");
        } else {
            print("It isn't burning.");
        }
    }
}

object lantern : Lamp {
    name = "a lantern";
    words = "lantern";
    location = ego;
}

// The torch does something first, and then what every lamp does.
object torch : Lamp {
    name = "a torch";
    words = "torch";
    location = ego;

    method light() {
        if !$lit {
            print("You strike a match.");
        }

        Lamp::light();
    }
}

// Nobody could light this one in the wind, so it does something else.
object candle : Lamp {
    name = "a candle";
    words = "candle";
    location = ego;

    method light() {
        print("The wind is too strong for a candle.");
    }
}

verb light {
    grammar = "light <held>";

    default {
        print("It doesn't burn.");
    }
}

verb snuff {
    grammar = "snuff <held>", "put out <held>";

    default {
        print("It isn't a lamp.");
    }
}

verb wait {
    grammar = "wait";

    default {
        print("Time passes.");
    }
}

room shore {
    picture = shore_picture;

    on enter {
        print("You have a lantern, a torch and a candle. Light them, snuff them, or wait.");
    }

    // A gust of wind. Each lamp goes out in its own way.
    on wait {
        if lantern.$lit || torch.$lit {
            lantern.snuff();
            torch.snuff();
            print("A gust of wind blows out every flame.");
        } else {
            default();
        }
    }

    // Everything at once, as if each had been typed.
    on key(F6) {
        lantern.light();
        torch.light();
        candle.light();
    }
}
```

## What to notice

- **`method light() { ... }`** in `Lamp` gives every lamp a method, which uses that lamp's own `$lit`. A method has no parameters, and returns nothing.
- **`self.light();`** in the trait's handler calls the method of whichever object the player named. For the torch, that is the torch's own.
- **`Lamp::light();`** calls the one that `Lamp` supplies, on the same object. So the torch adds to what a lamp does without repeating it. The candle does not call it, so it never burns.
- **`lantern.snuff();`** calls an object's method from anywhere: here, from a room, when the wind blows. The same method runs when the player types `snuff lantern`.
- **A handler cannot be called, and a method can.** That is why the handlers of `Lamp` do so little: what is worth using elsewhere, or replacing, is in a method.
- **`default();`** cannot be used in a method, which can run when no command was typed, as with F6. A handler can call it before or after a method.

A method cannot call itself, directly or through others. `qvc` copies its code to each place that calls it, so a long method called from many places makes a larger game.
