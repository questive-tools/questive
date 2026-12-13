# 5. The Turning Tide

Until now, the island has been the same every time you came back. In this chapter it starts to remember. The game keeps track of the tide, which turns each time you come down to the cove, and of how often you have been on the beach, and each room describes what it finds. When the tide has turned far enough, a crab appears at the rock pool, the first thing on the island besides `ego` that moves.

Target: AGI 2.

## The game

[`island.qv`](island.qv):

```text
// Chapter 5 of the tutorial: the island remembers. The tide turns each
// time you come back to the cove.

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

// The crab in the rock pool. It is only shown when it is found.
unmanaged object crab {
    view = crab_view;
}

// The tide goes round four stages: 0 is low, 1 rising, 2 high and 3
// falling.
let $stages = 4;
var $tide = 0;
var $beach_visits = 0;
var $found_crab = false;

room beach {
    picture = beach_picture;
    east = cove;

    on enter {
        $beach_visits += 1;
        if $beach_visits == 1 {
            print("You are on a sandy beach on Gull Island. Above you, the old lighthouse stands on its headland.");
        } else {
            print("You are back on the beach, for visit number $beach_visits. Above you, the lighthouse keeps watch from its headland.");
        }
    }
}

room cove {
    picture = cove_picture;
    west = beach;

    // Worked out afresh each time you come into the cove.
    var $pool_covered = $tide == 2;
    let $crab_appears = $tide == 3 && !$found_crab;

    on enter {
        // The crab is shown first, so that it is there as soon as you
        // arrive, before any message.
        if $crab_appears {
            $found_crab = true;
            crab.show(104, 128);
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

        $tide = ($tide + 1) % $stages;
    }
}
```

## What's new

Compared with chapter 4, the game declares bindings, which hold values, and its `on enter` handlers change them, test them and show them in messages. It also declares a second object, the crab.

### Bindings

A binding is a name for a value. Its name starts with `$`, and it is declared with `var` or `let` and a starting value, its initializer:

- `var $tide = 0;` declares a variable: the game can assign it new values. The tide starts at 0, low tide.
- `let $stages = 4;` declares a binding that can never be assigned. Use `let` for a value that does not change, so that the name says what the number means.

Every binding has a type, which comes from its initializer: `$tide` and `$beach_visits` are integers, and `$found_crab` is a boolean, which is `true` or `false`. A binding of one type cannot be given a value of the other.

On AGI, integers are whole numbers from 0 to 255. There are no negative numbers. Some values are known when the game is compiled: numbers like `300`, `let` bindings whose initializers are known, and arithmetic on known values, like `$stages + 300`. These must be in that range, or `qvc` reports an error. A `var` binding is never known in advance, because the game may change it, so arithmetic on it is worked out while the game runs, and wraps around instead: one more than 255 is 0, and one less than 0 is 255. So `let $a = 255; var $b = $a + 1;` is an error, but `var $a = 255; var $b = $a + 1;` is fine, and `$b` starts at 0. [The design](../../DESIGN.md) has the exact rules.

### Where bindings live

`$stages`, `$tide`, `$beach_visits` and `$found_crab` are declared outside any room, so they are global: every room can use them, and they keep their values for the whole game, from room to room. They get their starting values when the game starts.

`$pool_covered` is declared inside the cove, so it is a room binding: only the cove can use it, and it is set up afresh, from its initializer, every time `ego` comes into the cove, just before `on enter` runs. Its initializer, `$tide == 2`, is a comparison, so it is a boolean: `true` when the tide is high. `$crab_appears` is a room binding too, `true` on the visit that finds the crab.

A binding can only be used after its declaration, and an initializer can only use bindings declared before it. A `let` can start from a `var`, as in `let $start = $tide;`: it takes the value `$tide` has at that moment, and keeps it when `$tide` changes later.

### Changing values

`$tide = ($tide + 1) % $stages;` assigns `$tide` a new value. `+` adds, and `%` gives the remainder after dividing, so the tide goes 0, 1, 2, 3 and back to 0. The other arithmetic operators are `-`, `*` and `/`, which divides and rounds down. Parentheses group as in arithmetic, and `*`, `/` and `%` come before `+` and `-`.

`$beach_visits += 1;` is short for `$beach_visits = $beach_visits + 1;`. There are `-=`, `*=`, `/=` and `%=` too.

Because integers wrap around, so does the count of beach visits: after visit 255 comes visit 0, so on your 256th visit the beach says it is visit number 0, and on visit 257 the count is 1 again, so the beach greets you as if for the first time. That is a lot of walking, so this game does not mind, but a counter that must not wrap can stop instead, with `if $beach_visits < 255 { $beach_visits += 1; }`.

Dividing by zero is an error. When the compiler can see it, as in `$tide / 0`, `qvc` reports it. Otherwise the game checks while it runs, and if the divisor is ever 0, it shows `Questive runtime error: division by zero.` and quits.

### Showing values in messages

A message can show the value of a binding: write its name, with its `$`, in the string. When you come back to the beach, `"You are back on the beach, for visit number $beach_visits. ..."` shows the count as it is then: `for visit number 2.` the first time, and `3` the time after. The name is looked up as it would be in an expression at that point in the game, so a binding must be declared before the message that shows it, and the message shows its value when it is printed, not when the game starts.

An integer is shown as a number, and a boolean as `true` or `false`. That makes messages handy for checking what the game remembers while you write it:

```text
print("tide: $tide, crab found: $found_crab");
```

shows `tide: 0, crab found: false` at the start of the game.

The name is every letter, digit and `_` after the `$`. When the text right after a binding's value starts with one of those, put the name in braces: `"${tide}x"` shows the tide followed by `x`, where `"$tidex"` would look for a binding called `$tidex`.

So `$` in a string always starts a name, and a `$` with no name after it, as in `"$2"`, is an error. To show a dollar sign, write `\$`, as in `"boat trips \$2"`, which shows `boat trips $2`. To show a backslash, write `\\`. A backslash before any other character is an error.

### Making decisions

`if` runs a block only when its condition is true. `else` gives a block to run when it is not, and `else if` tests another condition, so in the cove exactly one of the four descriptions is shown.

Conditions compare integers with `==` (equal), `!=` (not equal), `<`, `<=`, `>` and `>=`, and combine booleans with `&&` (and), `||` (or) and `!` (not). `$tide == 3 && !$found_crab`, the initializer of `$crab_appears`, is true when the tide is going out and the crab has not been found yet. `&&` and `||` look at their right side only when they need to: if the tide is not going out, `!$found_crab` is not tested.

A boolean binding can be a condition on its own, as in `else if $pool_covered`.

### Objects

`ego` is not the only object. `crab` is declared with `unmanaged object`, with a view, `crab_view`, whose file holds the crab's drawings. `unmanaged` makes it decoration: something the game shows, but which is not part of the world the player can pick up or carry. Unlike `ego`, it has no `location`, `x` or `y`: it is nowhere until the game shows it. Objects without `unmanaged` are managed: the game keeps track of where they are, which a later chapter uses.

`crab.show(104, 128);` shows the crab in the room, with its left edge at column 104 and its bottom edge at row 128, on the sand at the edge of the rock pool. `show` is a method: it is called on the object named before the dot. The position must be known when the game is compiled, like `$stages`, and the whole crab must be on the screen there, or `qvc` reports an error.

Once shown, the crab waves its claws on its own, over and over, and stays until you leave the room. It does not move from its place, and `ego` walks past it without bumping into it. `on enter` shows the crab before printing anything, so that it is there as soon as you arrive: each `print` waits for you to close its window before the game goes on. While a message is shown, the whole game waits, so the crab may stand still until you close the window, and then carries on waving. Its message comes later, after the tide's, so the cove tests `$crab_appears` twice. That is why it is a binding: `on enter` sets `$found_crab`, so testing `$tide == 3 && !$found_crab` the second time would give a different answer. The crab is only there on that one visit: on later visits, `$found_crab` is true, and the cove is empty.

## Saving, restoring and restarting

Now that the game has something to remember, it is worth saving. Every game compiled for AGI has the keys of Sierra's own games, with no code needed:

- **F5** saves the game. The interpreter asks where to save it and for a description.
- **F7** restores a saved game. Everything is as it was when you saved: the room, where `ego` stood, every binding, global and room alike, and the crab, if it was there. Restoring does not start the room again, so its `on enter` does not run.
- **F9** restarts the game, after asking first. Every global binding gets its starting value again, and you are back on the beach. Your saved games are kept.

With Sierra's original interpreter, give each game its own save directory when F5 asks for one. Questive games do not yet have names of their own for their save files, so they all use `SG.1`, `SG.2` and so on, and a game could find, and try to restore, another game's saves, including another chapter's (see [#39](https://github.com/questive-tools/questive/issues/39)). ScummVM, started as in [Play it](#play-it), calls the saves `agi-fanmade.001` and so on whatever the game, so give each game its own directory there too, by creating one and naming it with `--savepath`, as in `scummvm --savepath=island-saves -p island agi-fanmade`.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/05-the-turning-tide
qvc island.qv -o island
```

[`art`](art) holds chapter 4's pictures and view, with their scripts, unchanged, and the crab's view, `crab.agv`, which [`crab.py`](art/crab.py) generates. Run `python3 art/crab.py --preview crab.png` to see its poses.

## Play it

Run the directory in ScummVM:

```sh
scummvm -p island agi-fanmade
```

or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

The beach appears as in chapter 4, with its message. Walk `ego` right, off the edge, into the cove: the tide is out. Walk back to the beach, and its message has changed, because you have been there before: it is visit number 2. Each time you come back, the number goes up.

Each time you go back to the cove, the tide has moved on: coming in, then high, with the rock pool covered, then going out. When it is going out for the first time, you find the crab, waving its claws at the edge of the rock pool. Walk `ego` past it. Then the tide is out again, and round it goes, but the crab only appears once: `$found_crab` remembers.

Press F5 on the beach and save the game. Visit the cove, come back, and press F7 to restore it: the next visit to the cove shows the tide you saved, not the one after. Press F9 and Enter to restart, and the beach greets you as on your first visit.

Press Alt+Z to leave.

## Mistakes

Only a `var` binding can be assigned. Declare the tide with `let` instead, as `let $tide = 0;`:

```text
error: cannot assign to `$tide`
  --> island.qv:83:9
   |
83 |         $tide = ($tide + 1) % $stages;
   |         ^^^^^
note: it is declared with `let`, so it is immutable
  --> island.qv:35:1
   |
35 | let $tide = 0;
   | ^^^
  = note: declare it with `var` to be able to assign to it
```

Using a binding that has not been declared, declaring the same name twice, or giving a binding a value of the other type, like `$found_crab = 1;`, are errors too.

A `$` in a message must start the name of a binding. Add a sign to the beach's first message, as `... stands on its headland. A sign says: boat trips $2.");`:

```text
error: expected a binding name after `$` in string literal
  --> island.qv:46:139
   |
46 |             print("You are on a sandy beach on Gull Island. Above you, the old lighthouse stands on its headland. A sign says: boat trips $2.");
   |                                                                                                                                           ^
  = note: `$` followed by a name shows the binding's value; write `\$` for a dollar sign
```

Write `boat trips \$2` instead.

## Exercises

1. Change `let $stages = 4;` to `let $stages = 2;`. Which descriptions of the cove can you still see, and does the crab ever appear?
2. Count the visits to the cove in a new global binding, and add a message for the fifth visit and every one after it.
3. Move `var $tide = 0;` into the cove, before `$pool_covered`. What happens to the tide, and why?
4. Add `print("tide: $tide, crab found: $found_crab");` as the last statement of the cove's `on enter`. Which tide does it show, the one the cove just described or the next one, and when does `crab found` become `true`?
