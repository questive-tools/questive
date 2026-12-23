# Postcards from the island

The lighthouse keeper's island, seen as four postcards: the beach, the cove, the mouth of the caves and the pool inside them, each a room with a picture of its own. F2 shows the next one, and the keeper stays where he stands, as if he had stepped into the next picture. This example shows `ego.move_to`, which moves the player to a room without walking off an edge, from a key or from taking an object.

It stands on its own, outside [the tutorial](../../tutorial/README.md), and assumes you can build and play a game as chapter 1 describes, know areas from chapter 7, and know `on key` from [keyboard shortcuts](../keyboard-shortcuts/README.md). It uses [the lighthouse keeper](../lighthouse-keeper/README.md)'s frames and beach picture, chapter 4's cove, and chapter 9's caves and shell, through `..` in their paths, which are relative to the source file as always.

```sh
qvc postcards.qv -o build
```

Press F2 to go from the beach to the cove, the cave mouth, the pool and the beach again. Walk, and press F2 as you go: the keeper walks on in the next picture. Press F3, anywhere, to go back to the boat. In the pool, type `take shell` to go home. The beach and the cove are also joined by their edges, as in the tutorial, and the caves are not.

## The game

```text
// Postcards from the island: F2 steps through four views of the island,
// each a room with a picture of its own, and the keeper stays where he
// stands. F3 takes him back to his boat. It uses the lighthouse keeper's
// frames and the tutorial's pictures.

object ego {
    location = beach;
    view = keeper_view;
    x = 80;
    y = 140;
}

picture beach_picture {
    file = "../lighthouse-keeper/art/beach.agp";
}

picture cove_picture {
    file = "../../tutorial/04-a-world-to-explore/art/cove.agp";
}

picture cave_mouth_picture {
    file = "../../tutorial/09-a-light-to-carry/art/cave_mouth.agp";
}

picture pool_picture {
    file = "../../tutorial/09-a-light-to-carry/art/underground_pool.agp";
}

// Four loops: right, left, down and up.
view keeper_view {
    directory = "../lighthouse-keeper/art/keeper/";
}

view shell_view {
    file = "../../tutorial/09-a-light-to-carry/art/shell.agv";
}

area island {
    // From anywhere on the island, F3 takes the keeper back to his boat on
    // the beach: even from the beach, where it starts the visit again.
    on key(F3) {
        ego.move_to(beach, 40, 150);
    }

    room beach {
        picture = beach_picture;
        east = cove;

        on enter {
            print("F2 shows the next view of the island. F3 takes you back to the boat.");
        }

        on key(F2) {
            ego.move_to(cove);
        }
    }

    room cove {
        picture = cove_picture;
        west = beach;

        on key(F2) {
            ego.move_to(cave_mouth);
        }
    }

    // The caves are an area of their own, which the keeper enters and
    // leaves.
    area caves {
        on enter {
            print("The air turns cold.");
        }

        on exit {
            print("You blink in the daylight.");
        }

        room cave_mouth {
            picture = cave_mouth_picture;

            on key(F2) {
                ego.move_to(underground_pool);
            }
        }

        room underground_pool {
            picture = pool_picture;

            on key(F2) {
                ego.move_to(beach);
            }
        }
    }
}

// A shell beside the pool. Holding it to his ear takes the keeper home to
// the beach, where he arrives standing where he stood in the cave.
object shell {
    name = "a seashell";
    words = "shell", "seashell";
    location = underground_pool;
    view = shell_view;
    x = 110;
    y = 150;

    on take {
        default();
        print("You hold the shell to your ear, and hear the waves on the beach.");
        ego.move_to(beach);
    }
}
```

## Moving to a room

`ego.move_to(cove);` moves the keeper to the cove, as walking off an edge with an exit to it would, but from wherever he is: the areas he leaves run their `on exit`, and the cove is entered as usual, with its `on draw`, its areas' `on enter` and its own. The caves are an area, so going from the cove to the cave mouth runs its `on enter`, and going from the pool to the beach its `on exit`, which says `You blink in the daylight.` over the pool, before the beach is shown. Going between the cave mouth and the pool, both in the caves, runs neither.

Nothing after a move runs: not the rest of the handler, nor any other key pressed with it, nor a command typed in the same moment. So each `on key(F2)` here ends with its move, and the next room's F2 is pressed afresh.

## Where the keeper arrives

Without a position, the keeper arrives where he stands, facing the same way, and walking on if he was walking. Walking off an edge puts him at the opposite edge of the next room, but moving him does not, even if he is pressed against an edge at the time. So in the cave mouth, which has no exits, walking left to the edge and pressing F2 puts him at the left edge of the pool.

A keeper who keeps walking can walk on out of the room he arrives in. Walking left on the beach, against its left edge, and pressing F2 puts him at the cove's left edge, still walking left, and the cove's `west = beach;` takes him straight back to the beach, at its right edge. Stop him first, by pressing the same arrow again, to stay in the cove.

`ego.move_to(beach, 40, 150);` gives a position, the column of the keeper's left edge and the row of his feet, as for his starting position: F3 puts him by the boat. It works from the beach too, where it is a new visit to the beach: its `on enter` says again what F2 and F3 do. If the position is somewhere the keeper cannot stand, the interpreter moves him to a place nearby, as for an exit. `qvc` checks it against every frame of every view he can have, as he keeps his loop and cel as he moves.

## Moving when an object is taken

Taking the shell runs `default()`, which takes it and prints `Taken.`, then prints a message and moves the keeper to the beach. The shell is carried home, and the keeper arrives standing where he stood in the pool. An `ego.move_to` before `default()` would leave the shell where it was, as nothing after the move runs.

## Where it can be used

`ego.move_to` can be used in `on key`, `on take` and `on drop`, which run when the player acts, and in `on walk_end` and `on play_end`, which run when a scripted walk or animation of `ego` ends. `on draw`, `on enter` and `on exit` run as rooms change, so they cannot move `ego`, and the caves' `on enter` cannot send the keeper back out:

```console
error: `ego.move_to` cannot be used in `on enter`
  --> postcards.qv:71:13
   |
71 |             ego.move_to(beach);
   |             ^^^^^^^^^^^^^^^^^^
  = note: `on draw`, `on enter` and `on exit` run as rooms change, so they cannot move `ego` to a room
  = note: `ego.move_to` can be used in `on key`, `on walk_end`, `on play_end`, `on take` and `on drop`
```

Each visit to a room starts afresh, so stepping through the rooms any number of times never runs out of anything, unlike changing one room's picture again and again, which `on key` cannot do on AGI.
