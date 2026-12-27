# 14. A Light in the Dark

You have a lamp without oil, a can of oil, and a candle. This chapter puts them together, and lets the story end: the light goes on, and somebody sees it.

There is nothing new in the language this time. The chapter is about finishing a game: a puzzle with several steps that a player can try in any order, things that are used up, and an ending that is worth getting to. When you are done, Gull Island is a whole adventure, from the first beach to the last.

Target: AGI 2.

## The game

The game is in eleven files: chapter 13's ten, and [`world/light.qv`](world/light.qv).

| File | What it holds |
|---|---|
| [`island.qv`](island.qv) | The main file: `ego`, `$stages`, and the `use` lines that import the others |
| [`art/resources.qv`](art/resources.qv) | The pictures and views, now with the closing picture |
| [`world/island.qv`](world/island.qv) | The gulls, the crab as it is drawn, and the island with the beach and the cove, unchanged |
| [`world/things.qv`](world/things.qv) | The seashell and the candle, unchanged |
| [`world/caves.qv`](world/caves.qv) | The caves, unchanged |
| [`world/chart.qv`](world/chart.qv) | The chart, unchanged |
| [`world/verbs.qv`](world/verbs.qv) | The game's own commands, now with `fill` and `light` |
| [`world/chest.qv`](world/chest.qv) | The boat, the key, the chest and the logbook, and what you see when you look around. The lighthouse and the boat now have something to show in the closing room, and the lighthouse once it is lit |
| [`world/lighthouse.qv`](world/lighthouse.qv) | The lighthouse's door, the latchkey and the lamp room. The lamp has moved to `world/light.qv`, and there is no going in from the closing room |
| [`world/crab.qv`](world/crab.qv) | The crab, the rock pool, the oilcan and the trade. The crab has something to say about the light |
| [`world/light.qv`](world/light.qv) | The lamp, the closing room, and the morning after |

[`island.qv`](island.qv):

```text
// Chapter 14 of the tutorial: a light in the dark. The game of chapter 13,
// with a lamp to light, and an ending. This is the whole of A Light on Gull
// Island.
// This is the main file, which you give to qvc. It imports the others with
// use, and each file's declarations take their place at its first use.

object ego {
    location = beach;
    view = ego_view;
    x = 80;
    y = 140;
}

// The pictures and views, in art/resources.qv.
use art::resources;

// The tide goes round four stages: 0 is low, 1 rising, 2 high and 3
// falling. This is true everywhere, so it is a global binding. It is
// declared before the island, which uses it.
let $stages = 4;

// The island, with the beach and the cove, the things you can carry, and
// then the caves, which need the candle.
use world::island;
use world::things;
use world::caves;

// What this game takes from the library. A path that starts with std is a
// module of the library, not a file of the game. Each trait brings the verbs
// that it responds to, such as open and lock, so only look is imported by
// itself.
use std::verbs::look;
use std::traits::lockable;
use std::traits::locked_door;

// The game's own commands, and the chest and the lighthouse, which have the
// library's traits.
use world::verbs;
use world::chest;
use world::lighthouse;

// The crab, which has something to say about the things and the rooms above.
use world::crab;

// The lamp, and the end of the story.
use world::light;

// The chart, which adds to the island and its rooms.
use world::chart;
```

[`world/light.qv`](world/light.qv):

```text
// The great lamp, what it takes to light it, and the end of the story.

// The lamp in the lamp room. It has the library's Described, and two bindings
// that say how far you have come.
object lamp : Described {
    words = "lamp", "light";
    location = lamp_room;
    description = "The great glass is whole, and somebody has trimmed the wick.";

    var $full = false;
    var $lit = false;

    // What Described says, and then what has changed. Described calls this
    // when the lamp is examined.
    method describe() {
        Described::describe();
        if $lit {
            print("It burns with a clear, steady flame.");
        } else if $full {
            print("It is full of oil, and ready to light.");
        } else {
            print("There is no oil left in it.");
        }
    }

    // Without this, the library's verb would say that you can't open it.
    on open {
        if $lit {
            print("It is much too hot to touch.");
        } else {
            print("You swing the great glass open on its hinge, and find not a speck of dust inside. You close it again with care.");
        }
    }

    // The oil is used up here, and nowhere else. The oilcan goes with it, so
    // the lamp can only be filled once.
    on fill(oilcan) {
        oilcan.remove();
        $full = true;
        print("You pour in the oil, down to the last drop, and put the empty can away under the stairs.");
    }

    // Everything that could be wrong comes first, and changes nothing. Only
    // the last case does something.
    on light(candle) {
        if $lit {
            print("It is burning already.");
        } else if !$full {
            print("You hold your candle to the wick. It smokes a little, and goes out. There is no oil in the lamp.");
        } else {
            $lit = true;
            print("You hold your candle to the wick. A small blue flame runs round it, and then the whole lamp room fills with light.");
            print("You run down the stairs and out onto the beach to see.");
            // Between the rowing boat and the rock, with a clear way to both
            // sides.
            ego.move_to(night, 80, 142);
        }
    }

    // The shorter sentences ask for what is missing.
    on fill_alone {
        if $full {
            print("It is full already.");
        } else {
            print("What do you want to fill it with?");
        }
    }

    on light_alone {
        if $lit {
            print("It is burning already.");
        } else {
            print("What do you want to light it with?");
        }
    }
}

// The candle needs no lighting of its own.
object candle {
    on light_alone {
        print("You will light it when you step into the dark.");
    }
}

area island {
    // Whether you have seen the morning after.
    var $morning = false;

    // The closing room. Nothing here ends the game: the player can look at it
    // for as long as they like, and then leave, by either side.
    room night {
        picture = night_picture;
        west = beach;
        east = beach;

        on enter {
            // The crab has come out to look as well.
            crab.move_to(night);
            drawn_crab.show(92, 158);
            // A word names one object in the whole game, so the lighthouse
            // and the boat come along too. In this room, the boat is the
            // supply boat. What they do here is in world/chest.qv and
            // world/lighthouse.qv.
            lighthouse.move_to(night);
            boat.move_to(night);
            print("The light sweeps out over the dark sea, further than you can follow it. Then, far out, a horn answers.");
            print("It is the supply boat. It has found the island again, because you keep the light.");
            print("Congratulations! You have finished A Light on Gull Island. Stay on the beach for as long as you like. Walk on, and it will be morning. Alt+Z leaves the game.");
        }

        on look {
            print("The beam turns above you, and the supply boat rides at anchor in its light. All along the headland, the gulls are complaining.");
        }

        // You can't come back to this room, so nothing may be left in it.
        on drop {
            print("You would never find it again in the dark.");
        }
    }

    // The first time you come back to the beach after that. This runs after
    // the beach's other on enter handlers.
    room beach {
        on enter {
            if lamp.$lit && !$morning {
                $morning = true;
                lighthouse.move_to(beach);
                boat.move_to(beach);
                print("It is morning. The supply boat came in at first light with oil enough for the winter, and had put out to sea again before you woke.");
            }
        }
    }
}
```

[`world/verbs.qv`](world/verbs.qv):

```text
// The commands that this game adds to those of the library, and to take, drop
// and inventory, which every game has.

// <held> is an object you must be carrying.
verb read {
    grammar = "read <held>";

    default {
        print("There is nothing written on it.");
    }
}

// Talking to somebody, or trying to.
verb talk {
    grammar = "talk to <object>", "speak to <object>";

    default {
        print("There is no answer.");
    }
}

// Two objects: something you are carrying, and whoever you give it to.
verb give {
    grammar = "give <held> to <object>";

    default {
        print("There is nobody there to take it.");
    }
}

// The last two steps of the story. Each verb names two objects.
verb fill {
    grammar = "fill <object> with <held>";

    default {
        print("That doesn't work.");
    }
}

verb light {
    grammar = "light <object> with <held>";

    default {
        print("That doesn't work.");
    }
}

// The same with only one object, for a player who does not say what with. All
// the sentences of a verb name the same objects, so these are verbs of their
// own.
verb fill_alone {
    grammar = "fill <object>";

    default {
        print("You can't fill that.");
    }
}

verb light_alone {
    grammar = "light <object>";

    default {
        print("You can't light that.");
    }
}

// More ways to go through something. The library declares this verb, in
// std::verbs::traverse, with "enter" and "go through". Declaring it again adds
// sentences to it. It has a default already, so this has none.
verb traverse {
    grammar = "climb <object>", "go up <object>", "go down <object>";
}

// More ways to say take and drop. They have a default already.
verb take {
    grammar = "pick up <object>";
}

verb drop {
    grammar = "put down <held>";
}
```

[`world/crab.qv`](world/crab.qv):

```text
// The crab, who lives in the rock pool, and has found something on the beach.
//
// The crab is two objects, as the chest is. This one can be named, talked to
// and given things, and knows what has happened. drawn_crab, in
// world/island.qv, is the one you see, and it can walk. Where this one is
// says where the crab is: a room that moves it there shows the other in the
// same handler, so you can never see a crab that does not answer, or talk to
// one that you cannot see.
object crab {
    words = "crab";

    // Whether it has the shell, and so no longer minds about the oilcan.
    var $traded = false;

    // Whether it has come to the beach, and brought the oilcan.
    var $came = false;

    on examine {
        if crab.is_in(cove) {
            print("It is a small red crab, waving its claws at you from the edge of the rock pool.");
        } else if $traded {
            print("It is a small red crab. It looks pleased with itself.");
        } else {
            print("It is a small red crab, marching up and down in front of the oilcan like a sentry.");
        }
    }

    // What it says depends on where it is, on what has happened, and on what
    // you have with you. The first that fits is the one it says.
    on talk {
        if crab.is_in(cove) {
            print("'Can't stop,' says the crab. 'Tide's going out, and there are things to be found on the beach. Come and see me there.'");
        } else if crab.is_in(night) {
            print("'Now that,' says the crab, 'is a nice evening.'");
        } else if lamp.$lit {
            print("'Morning, keeper,' says the crab. 'Did you see the boat? That was my oil, that was.' It thinks about this. 'Our oil.'");
        } else if $traded {
            print("'No returns,' says the crab. Then it nods at the headland. 'You could do something about that lamp, now. We used to have such nice evenings.'");
        } else if ego.has(shell) {
            print("'That shell,' says the crab, and can't take its eyes off it. 'I'd give anything for a shell like that. I'd give an oilcan.'");
        } else {
            print("'My oilcan,' says the crab. 'I found it. I don't know what it's for, but it's mine. Now, if you had a nice shell, we could talk.'");
        }
    }
}

// The rock pool, which the cove's picture shows. The crab is nowhere until
// you have seen it, then here, and then on the beach.
object pool {
    words = "pool";
    location = cove;

    on examine {
        if crab.is_nowhere() {
            print("Small claw marks go down into it. Somebody lives here, and is waiting for the tide to turn and go out.");
        } else if crab.is_in(cove) {
            print("The crab is sitting at the edge of it, looking at you.");
        } else {
            print("It is quiet, now that the crab has gone to the beach.");
        }
    }
}

// It is nowhere until the crab brings it to the beach.
object oilcan {
    name = "an oilcan";
    words = "oilcan", "oil", "can";
    view = oilcan_view;
    x = 112;
    y = 151;

    on examine {
        print("It is heavy, and something sloshes about inside. It says LAMP OIL on the side.");
    }

    // The crab lets nobody have it before the trade.
    on take {
        if crab.$traded {
            default();
        } else {
            print("The crab gets there first, and raises its claws. 'Mine,' it says.");
        }
    }
}

// The trade. The shell was declared in world/things.qv. on give(crab) runs
// only when the crab is the second object of the command, the one that you
// give it to. The crab has nothing to trade until it is on the beach, so in
// the cove you keep the shell. After the trade the shell is gone, so this can
// only happen once.
object shell {
    on give(crab) {
        if crab.is_in(cove) {
            print("'Not now,' says the crab, though it looks at the shell for a long time. 'Bring it to the beach. I may have something for you.'");
        } else {
            shell.remove();
            crab.$traded = true;
            print("The crab holds the shell up to the light, turns it over twice, and hides it under the old boat.");
            print("'Done,' it says. 'The oilcan's yours.'");
        }
    }
}

// What the crab says to everything else you could give it. You keep the
// thing, as nothing here moves it.
trait Unwanted {
    on give(crab) {
        print("The crab looks it over, and pushes it back to you. 'Very nice,' it says. 'Not for me.'");
    }
}

object candle : Unwanted {}
object iron_key : Unwanted {}
object latchkey : Unwanted {}
object logbook : Unwanted {}
object oilcan : Unwanted {}

area island {
    room beach {
        // Runs after the beach's on enter in world/island.qv. The crab is on
        // the beach whenever you come back, once you have seen it.
        on enter {
            if !crab.is_nowhere() {
                // The can comes with it, the first time. After that, the can
                // is wherever you have put it.
                let $first = !crab.$came;
                crab.$came = true;
                crab.move_to(beach);
                drawn_crab.show(92, 158);
                drawn_crab.walk_to(132, 158);
                if $first {
                    oilcan.move_to(beach);
                    print("The crab from the rock pool has got here before you. It is marching up and down in front of an oilcan.");
                }
            }
        }

        // At each end of its march, the crab turns round.
        on walk_end(drawn_crab) {
            if drawn_crab.is_facing(east) {
                drawn_crab.walk_to(92, 158);
            } else {
                drawn_crab.walk_to(132, 158);
            }
        }
    }
}
```

[`world/lighthouse.qv`](world/lighthouse.qv):

```text
// The lighthouse: its door, the latchkey that opens it, and the lamp room at
// the top of the stairs.

// The beach's picture shows the door, so it needs no view. LockedDoor is a
// door with a lock, so it does all that the chest does, and it leads somewhere
// when it is open.
object door : LockedDoor {
    words = "door";
    location = beach;
    key = latchkey;
    description = "It is a stout oak door, at the top of the path. A small anchor is stamped on its brass lock.";
    shut_text = "The door is shut.";
    open_text = "The door stands open.";
    locked_text = "The door is locked.";
    leads_to = lamp_room;
    arrive_x = 46;
    arrive_y = 146;
}

// The lighthouse was declared in world/chest.qv. Going into it means going in
// by its door, and so does opening it. These do what the player's own command
// for the door would do, but only on the beach: the closing room shows the
// lighthouse too, and there is no way in from there.
object lighthouse {
    on traverse {
        if lighthouse.is_in(night) {
            print("You have only just come down. Look at it from here for a while.");
        } else {
            door.try_traverse();
        }
    }

    on open {
        if lighthouse.is_in(night) {
            print("You left the door open behind you. Look at the light from here for a while.");
        } else {
            door.try_open();
        }
    }
}

// It is in the chest, so it is nowhere until the chest is opened.
object latchkey {
    name = "a brass latchkey";
    words = "latchkey";
    view = latchkey_view;
    x = 84;
    y = 148;

    on examine {
        print("It is small and bright. The keeper must have polished it every day.");
    }
}

// Scenery in the lamp room. Described is all that most scenery needs. The lamp
// is in world/light.qv.
object stairs : Described {
    words = "stairs", "steps";
    location = lamp_room;
    description = "They wind down inside the wall, all the way to the door.";

    // The way back. A door from the library leads one way only.
    on traverse {
        ego.move_to(beach, 138, 126);
    }
}

// The lamp room is on the island, so it can use the island's bindings.
area island {
    room lamp_room {
        picture = lamp_room_picture;

        on enter {
            print("You climb the winding stairs, round and round, and come out beside the great lamp.");
        }

        on look {
            print("You can see the whole of Gull Island from up here, and the sea all round it. You count $gulls gulls below you.");
        }
    }
}
```

[`world/chest.qv`](world/chest.qv):

```text
// The keeper's chest in the mouth of the cave, the key that opens it, and the
// logbook inside. This file also says what you see when you look at things.

// Scenery: these have words, so you can name them, but no name, so you
// cannot take them. The beach's picture shows them already, so they need no
// view.
object lighthouse {
    words = "lighthouse", "tower";
    location = beach;

    on examine {
        if lighthouse.is_in(night) {
            print("The lamp room blazes at the top of the tower, and the beam reaches out from it over the sea. You did that.");
        } else if lamp.$lit {
            print("Its red and white paint is peeling, but somebody keeps it again. It is you.");
        } else {
            print("Its red and white paint is peeling, and its lamp is dark. Nobody has kept it for years.");
        }
    }
}

object boat {
    words = "boat", "rowboat", "ship";
    location = beach;

    // The key is nowhere until you find it. In the closing room, this is the
    // supply boat: see world/light.qv.
    on examine {
        if boat.is_in(night) {
            print("The supply boat has a red hull, a white cabin and a lantern at her masthead. Somebody on deck is waving.");
        } else if iron_key.is_nowhere() {
            iron_key.move_to(beach);
            print("You look under the seat of the old rowing boat, and an iron key drops out onto the sand.");
        } else {
            print("It is an old rowing boat, and it has not been to sea for years.");
        }
    }
}

// It has no location, so it starts nowhere. Its x and y are where it is
// drawn when the boat's handler moves it to the beach.
object iron_key {
    name = "an iron key";
    words = "key";
    view = key_view;
    x = 64;
    y = 154;

    on examine {
        print("It is heavy and rusty. A small anchor is stamped on it.");
    }
}

// The chest you can name. The two objects after it draw it. It has the
// library's trait Lockable, so it can be examined, opened, closed, locked and
// unlocked, and it starts shut and locked.
object chest : Lockable {
    words = "chest", "box";
    location = cave_mouth;
    key = iron_key;
    description = "It is an old sea chest, bound with iron. A small anchor is stamped on its brass lock.";

    // The trait has a text of its own for each of these. These replace some
    // of them.
    shut_text = "Its lid is down.";
    open_text = "Its lid is up. A small anchor is carved inside it.";
    opens_text = "The lid creaks open.";
    unlocks_text = "The key grates in the lock, and turns.";

    // The trait calls this each time the chest has been opened, whoever opens
    // it. The book and the latchkey fall out only the first time.
    method opened() {
        shut_chest.remove();
        open_chest.move_to(cave_mouth);
        if logbook.is_nowhere() {
            logbook.move_to(cave_mouth);
            latchkey.move_to(cave_mouth);
            print("A book slides out onto the floor of the cave, and a brass latchkey after it.");
        }
    }

    // And this each time it has been closed.
    method closed() {
        open_chest.remove();
        shut_chest.move_to(cave_mouth);
    }
}

// The chest as it is drawn, shut and then open. They have no words, so the
// player cannot name them.
object shut_chest {
    location = cave_mouth;
    view = shut_chest_view;
    x = 46;
    y = 136;
}

object open_chest {
    view = open_chest_view;
    x = 46;
    y = 136;
}

object logbook {
    name = "an old logbook";
    words = "logbook", "book";
    view = logbook_view;
    x = 64;
    y = 142;

    // The verb's default, and then more.
    on examine {
        default();
        print("Its pages are full of neat writing, though. You could read it.");
    }

    on read {
        print("The last page says: No oil left for the lamp, and no sign of the supply boat. I have locked this book away, with the latchkey to the door, for whoever keeps the light next.");
        print("For whoever keeps the light next. You look up towards the headland.");
    }
}

// The shell was declared in world/things.qv. This adds to it.
object shell {
    on examine {
        print("You hold it to your ear, and hear the sea. Or perhaps it is only the shell.");
    }
}

// What you see when you look around. A room's handler runs instead of its
// area's, and an area's instead of the verb's default.
area island {
    room beach {
        on look {
            print("The sand curves round to the headland, where a path climbs to the door of the old lighthouse. A rowing boat lies on the beach, with an oar beside it.");
        }
    }

    // A room's handlers can use the bindings of the room and its areas.
    room cove {
        on look {
            if $pool_covered {
                print("Cliffs shelter the cove. The sea has covered the rock pool, and a cave opens in the rock to the east.");
            } else {
                print("Cliffs shelter the cove. There is a rock pool in the sand, and a cave opens in the rock to the east.");
            }
        }
    }

    area caves {
        // For every room in the caves without an on look of its own.
        on look {
            print("You are under the headland, with rock on every side. Somewhere, water is dripping.");
        }

        room cave_mouth {
            on look {
                // The chest's $open, which it has from Openable.
                if chest.$open {
                    print("An old sea chest stands open where the daylight reaches into the cave.");
                } else {
                    print("An old sea chest stands where the daylight reaches into the cave.");
                }
            }
        }

        // A room can respond to take and drop as well.
        room underground_pool {
            on drop {
                default();
                print("The sound echoes round the cavern.");
            }
        }
    }
}
```

[`art/resources.qv`](art/resources.qv):

```text
// The pictures and views of Gull Island. Each file is in this directory,
// beside this file: a resource's file is found relative to the source file
// that declares it.

picture beach_picture {
    file = "beach.agp";
}

picture cove_picture {
    file = "cove.agp";
}

picture cave_mouth_picture {
    file = "cave_mouth.agp";
}

picture dark_cave_mouth_picture {
    file = "dark_cave_mouth.agp";
}

picture pool_picture {
    file = "underground_pool.agp";
}

picture dark_pool_picture {
    file = "dark_underground_pool.agp";
}

picture lamp_room_picture {
    file = "lamp_room.agp";
}

picture night_picture {
    file = "night.agp";
}

view ego_view {
    file = "ego.agv";
}

view crab_view {
    file = "crab.agv";
}

view gull_view {
    file = "gull.agv";
}

view shell_view {
    file = "shell.agv";
}

view candle_view {
    file = "candle.agv";
}

view key_view {
    file = "key.agv";
}

view shut_chest_view {
    file = "shut_chest.agv";
}

view open_chest_view {
    file = "open_chest.agv";
}

view logbook_view {
    file = "logbook.agv";
}

view latchkey_view {
    file = "latchkey.agv";
}

view oilcan_view {
    file = "oilcan.agv";
}
```

The other files are the same as chapter 13's.

[`world/island.qv`](world/island.qv):

```text
// Gull Island: its creatures, and the beach and the cove. The tide uses
// $stages, which is declared in island.qv before this file is imported.

// The crab as it is drawn, in the cove and on the beach. The crab that the
// player can name is in world/crab.qv.
unmanaged object drawn_crab {
    view = crab_view;
}

// Gulls in the sky. They share a view, and start their flapping at
// different points, so the flock does not flap in unison.
unmanaged object gull_1 {
    view = gull_view;
}

unmanaged object gull_2 {
    view = gull_view;
}

unmanaged object gull_3 {
    view = gull_view;
}

unmanaged object gull_4 {
    view = gull_view;
}

unmanaged object gull_5 {
    view = gull_view;
}

unmanaged object gull_6 {
    view = gull_view;
}

// Gull Island. Its bindings are kept while you are anywhere on the island.
area island {
    var $tide = 0;
    var $beach_visits = 0;

    // The gulls nesting on the headland.
    var $gulls = 3;

    // How many times you have been into the caves.
    var $cave_trips = 0;

    room beach {
        picture = beach_picture;
        east = cove;

        on enter {
            $beach_visits += 1;

            // A few more gulls come back to the headland each time, up to
            // 20. $returning is only needed here, so it lives in a block of
            // its own.
            {
                let $returning = $beach_visits % 3 + 1;
                if $gulls < 18 {
                    $gulls += $returning;
                }
            }

            // The more gulls there are, the more you see over the headland.
            // They are shown before any message, so that they are there as
            // soon as you arrive.
            gull_1.show(110, 28);
            gull_2.show(148, 20);
            if $gulls >= 6 {
                gull_3.show(96, 16);
                gull_4.show(116, 10);
            }
            if $gulls >= 12 {
                gull_5.show(100, 38);
                gull_6.show(147, 34);
            }

            if $beach_visits == 1 {
                print("You are on a sandy beach on Gull Island. Above you, the old lighthouse stands on its headland.");
            } else {
                print("You are back on the beach, for visit number $beach_visits. Above you, the lighthouse keeps watch from its headland.");
            }

            // At high tide the waves drive the gulls up onto the headland, and
            // they make twice the noise.
            var $noise = $gulls;
            if $tide == 2 {
                $noise *= 2;
            }
            if $noise < 6 {
                print("A few gulls wheel over the headland: you count $gulls.");
            } else if $noise < 12 {
                print("Gulls crowd the ledges of the headland, calling to each other. You count $gulls.");
            } else {
                print("The headland is white with $gulls gulls, and their cries drown out the sea.");
            }
        }
    }

    room cove {
        picture = cove_picture;
        west = beach;
        east = cave_mouth;

        // The cliff hides half of the headland from the cove. In the cove,
        // $gulls means the gulls you can see from here: this binding hides
        // the island's $gulls, which its initializer uses and does not
        // change.
        let $gulls = $gulls / 2;

        // Worked out afresh each time you come into the cove.
        var $pool_covered = $tide == 2;
        let $crab_appears = $tide == 3 && crab.is_nowhere();

        on enter {
            // The crab and the gulls are shown first, so that they are there
            // as soon as you arrive, before any message.
            if $crab_appears {
                crab.move_to(cove);
                drawn_crab.show(104, 128);
            } else if crab.is_in(cove) {
                // You have been in the caves, and it did not wait.
                crab.move_to(beach);
            }

            // The same gulls as on the beach, over the cliff. Here, $gulls is
            // the cove's: the ones you can see from the cove.
            gull_1.show(30, 26);
            if $gulls >= 3 {
                gull_2.show(60, 16);
            }
            if $gulls >= 6 {
                gull_3.show(80, 30);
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

            if $gulls < 3 {
                print("A gull drifts over the top of the cliff.");
            } else if $gulls < 6 {
                print("Gulls glide over the top of the cliff, from the headland beyond: you can see $gulls of them from here.");
            } else {
                print("Gulls stream over the top of the cliff in a noisy cloud: you can see $gulls of them from here.");
            }

            $tide = ($tide + 1) % $stages;
        }
    }
}
```

[`world/things.qv`](world/things.qv):

```text
// The things you can carry on Gull Island: a seashell on the beach, and a
// stub of candle in the cove, which lights your way in the caves.

// A seashell, lying on the beach. Its name is what the inventory shows, its
// words are what you can type for it, and its view, x and y draw it on the
// sand.
object shell {
    name = "a seashell";
    words = "shell", "seashell";
    location = beach;
    view = shell_view;
    x = 40;
    y = 150;

    // Taking the shell does what take always does, and then says more.
    on take {
        default();
        print("You turn the shell over in your hand, and wonder what lived inside it.");
    }
}

// A stub of candle beside the rock pool in the cove. The caves are dark
// unless you carry it into them.
object candle {
    name = "a stub of candle";
    words = "candle", "stub";
    location = cove;
    view = candle_view;
    x = 128;
    y = 152;
}

// The candle burns down in the caves, and when it is gone, the sea brings
// another.
area island {
    // How many more visits to the underground pool the candle will last.
    var $candle_left = 3;

    room cove {
        // Runs after the cove's on enter in world/island.qv. The new candle
        // is put beside the rock pool again: move_to(cove) alone would keep
        // the position the last one had, wherever you dropped it.
        on enter {
            if candle.is_nowhere() {
                $candle_left = 3;
                candle.move_to(cove, 128, 152);
                print("A fresh stub of candle has washed up beside the rock pool.");
            }
        }
    }
}
```

[`world/caves.qv`](world/caves.qv):

```text
// The caves under the headland. They use the island's bindings, so this
// file imports the island first, and the things, for the candle and how
// long it will last. A use path starts from the directory of the main file,
// island.qv, so it is world::island here too, not island. The main file has
// imported both already, so these uses add nothing.
use world::island;
use world::things;

// The caves are in the island, so this declares the island again, which
// reopens it: it is the same island as in world/island.qv, with the same
// bindings.
area island {
    // The caves under the headland, reached from the cove. They are in the
    // island, so they can use its bindings. Each cave is lit if you carry
    // the candle when you come into it: ego.has(candle) tests whether you
    // do. Dropping the candle, or taking it, in a cave changes nothing until
    // you next come into one; only the candle going out darkens the pool at
    // once.
    area caves {
        // Runs each time you go into the caves from the cove, before the
        // room's own on enter.
        on enter {
            $cave_trips += 1;
            if !ego.has(candle) {
                print("You step into the dark, with nothing to light your way.");
            } else if $cave_trips == 1 {
                print("You light your stub of candle, and step into the dark.");
            } else {
                print("You light your candle for trip $cave_trips into the caves, and step into the dark again.");
            }
        }

        // Runs each time you leave the caves, while you are still in the
        // cave.
        on exit {
            if ego.has(candle) {
                print("You blow out your candle, and step out into the daylight.");
            } else {
                print("You stumble out into the daylight, blinking.");
            }
        }

        room cave_mouth {
            west = cove;
            east = underground_pool;

            // Chooses the picture before the cave mouth is shown: lit by the
            // candle, or only by the daylight from the cove.
            on draw {
                if ego.has(candle) {
                    picture = cave_mouth_picture;
                } else {
                    picture = dark_cave_mouth_picture;
                }
            }

            on enter {
                if ego.has(candle) {
                    print("Daylight from the cove falls on the walls of the cave. A passage leads on into the dark.");
                } else {
                    print("Without a light, only the daylight from the cove shows you the way out.");
                }
            }
        }

        room underground_pool {
            picture = pool_picture;
            west = cave_mouth;

            // The pool is dark from the start if you have no candle.
            on draw {
                if !ego.has(candle) {
                    picture = dark_pool_picture;
                }
            }

            on enter {
                // Whether the candle was lighting your way when you came in.
                let $was_lit = ego.has(candle);

                // The candle burns down each time you come to the pool, and
                // when it has burned away, it is gone: remove() takes it out
                // of the game, and out of your inventory.
                if $was_lit {
                    $candle_left -= 1;
                    if $candle_left == 0 {
                        candle.remove();
                    }
                }

                if !ego.has(candle) {
                    if $was_lit {
                        // The pool goes dark in front of you.
                        picture = dark_pool_picture;
                        print("Your candle gutters and goes out, and nothing is left of it but a puddle of wax. In the dark, you hear water lapping.");
                    } else {
                        print("It is pitch dark. Somewhere in front of you, water laps against the rock.");
                    }
                } else {
                    // The pool is joined to the sea, and rises with the tide.
                    if $tide == 2 {
                        print("The sea has found a way in: the pool is brimming, and rises and falls with the waves.");
                    } else {
                        print("A still, black pool fills the cavern. Drops of water fall into it from the roof.");
                    }
                    if $candle_left == 1 {
                        print("Your candle is burning low.");
                    }
                }
            }
        }
    }
}
```

[`world/chart.qv`](world/chart.qv):

```text
// The chart of Gull Island that you draw as you explore it. This file adds
// to the island, its caves and their rooms, which are declared in the other
// files in world: declaring an area or a room again reopens it. A handler
// here runs after the one declared before it for the same room or area, so
// you chart a place after it has been described.

area island {
    // The places you have charted, and how many.
    var $charted = 0;
    var $beach_charted = false;
    var $cove_charted = false;
    var $cave_mouth_charted = false;
    var $pool_charted = false;
    var $chart_done = false;

    room beach {
        on enter {
            if !$beach_charted {
                $beach_charted = true;
                $charted += 1;
                print("You sketch the beach and the headland on your chart. Places charted: $charted of 4.");
            }
        }
    }

    room cove {
        on enter {
            if !$cove_charted {
                $cove_charted = true;
                $charted += 1;
                print("You add the cove and its rock pool to your chart. Places charted: $charted of 4.");
            }
        }
    }

    // The caves are reopened inside the island, where they were first
    // declared.
    area caves {
        // Runs when you leave the caves, after the on exit in
        // world/caves.qv.
        on exit {
            if $charted == 4 && !$chart_done {
                $chart_done = true;
                print("Back in the daylight, you look over your chart. Gull Island is charted, from the beach to the underground pool.");
            }
        }

        // You can only chart the caves by the light of your candle.
        room cave_mouth {
            on enter {
                if !$cave_mouth_charted && ego.has(candle) {
                    $cave_mouth_charted = true;
                    $charted += 1;
                    print("By the light of your candle, you draw the mouth of the cave on your chart. Places charted: $charted of 4.");
                }
            }
        }

        room underground_pool {
            on enter {
                if !$pool_charted && ego.has(candle) {
                    $pool_charted = true;
                    $charted += 1;
                    print("You mark the underground pool on your chart, deep under the headland. Places charted: $charted of 4.");
                }
            }
        }
    }
}
```

## What's new

### A puzzle of several steps

Lighting the lamp needs a good deal: the iron key, the chest, the latchkey, the door, the shell, the crab, the oil and the candle. Nothing in the game lists them in order. Each step only asks for what it needs itself: the door needs the latchkey, and the lamp needs the oil. So the player can find the key first or meet the crab first, and the game doesn't have to know.

The lamp remembers two things, `$full` and `$lit`. They are the lamp's own, and the crab and the lighthouse read them as `lamp.$lit` when they have something to say about it.

### Check everything, then use it up

A player tries things in the wrong order. That is what puzzles are for. Look at `on light(candle)`: each `if` is something that could be wrong, and says so, and changes nothing. Only the last branch changes anything.

It matters most where something is used up. If lighting an empty lamp burned the candle away for good, the player could lose the game without knowing it, and go on playing for an hour. So for everything that can be used up, ask what happens if it goes too soon:

- **The oil** is only used by filling the lamp, which can always be done, and lasts.
- **The candle** burns away in the caves, but the sea brings another.
- **The shell** is only taken by the crab when it has the oilcan to give.
- **The keys** are never used up, and the crab gives them back.

### Things left behind

A thing can be dropped in any room, and fetched from there, as long as the player can go back to that room. You can go back to every room on the island but one: the closing room. So `on drop` in that room does not call `default()`, and nothing can be left there.

### The shorter sentence

Many players will type `light lamp`. All the sentences of a verb name the same objects, so `light <object>` needs a verb of its own, `light_alone`. It does nothing but ask what with, which is a hint as well as an answer.

### An ending

`quit();` would end the game as soon as the last message is gone. That is no way to treat somebody who has just lit a lighthouse. The ending here is a room like any other, with a picture, something to look at and somebody to talk to. `ego.move_to(night, 80, 142);` takes the player there, and nothing hurries them out again.

Choose where `ego` arrives with the picture in mind. An earlier version of this game used row 140, level with the rowing boat, and `ego` could not walk past it to the left.

The message tells them what they can do: stay, walk on, or leave with Alt+Z. Walking on leads back to the beach, the next morning, and the game goes on. The beach's `on enter` in `world/light.qv` says so once, and `$morning` remembers that it has.

A world that knows what you did is a good reward. It takes little: `examine lighthouse`, `examine lamp` and `talk to crab` have one more case each.

The player will want to look at the lighthouse and the boat in the picture. A word names one object in the whole game, so there can't be a second `lighthouse`. Instead, the closing room's `on enter` moves the beach's lighthouse and boat there, as it does the crab, and the next morning moves them back.

An object that is moved brings everything it does with it. `enter lighthouse` would lead from the ending straight back up the stairs. So look at each handler of a thing that you move, and decide what it should do in the new place: here, they ask `lighthouse.is_in(night)` first.

### Try to break it

Before you give a game to anybody, try to lose it. Take each thing that matters, drop it in each room, and see if you can still finish. Let the candle burn away just before you need it. Do everything twice. Save at each step, and restore. Gull Island is tested this way each time `qvc` changes.

## Build it

From the root of the repository:

```sh
cd docs/tutorial/14-a-light-in-the-dark
qvc island.qv -o island
```

[`art`](art) holds chapter 13's pictures and views and the closing picture, with their scripts.

## Play it

Run the directory in ScummVM:

```sh
scummvm --savepath=island-saves -p island agi-fanmade
```

after creating the `island-saves` directory, or copy the interpreter files of an AGI 2 game you own into `island` and run `SIERRA.COM`, as [chapter 1](../01-hello-world/README.md#play-it) describes.

## What happens

This gives the whole story away. You may want to play it first. If you get lost, [the walkthrough](WALKTHROUGH.md) lists every step.

On the beach, `take shell`, `examine boat` and `take key`. Walk east through the cove to the caves, `unlock chest with key`, `open chest` and `take latchkey`.

Go to and fro between the cove and the beach until the crab is at the rock pool, and `take candle` while you are there. Meet the crab on the beach, `give shell to crab`, and `take oilcan`.

`unlock door with latchkey`, `open door` and `enter door`. In the lamp room, `light lamp with candle`: it only smokes, as there is no oil. `fill lamp with oil`, and `light lamp with candle` once more.

It is night, and the lighthouse shines over the sea. Behind the messages is the supply boat. `look`, `examine lighthouse`, `examine boat` and `talk to crab`. When you have seen enough, walk off to either side, and it is morning on the beach. The crab has a new name for you.

If your candle burns away in the caves, there is a fresh one in the cove. Saving and restoring keep how far you have come. Press Alt+Z to leave.

## Mistakes

Give `verb light` both sentences, in `world/verbs.qv`:

```text
verb light {
    grammar = "light <object> with <held>", "light <object>";
```

A handler such as `on light(candle)` relies on there being a second object, so every sentence must have one:

```text
error: every sentence of `light` must name the same objects
  --> world/verbs.qv:41:45
   |
41 |     grammar = "light <object> with <held>", "light <object>";
   |                                             ^^^^^^^^^^^^^^^^ this names `<object>`
note: this names `<object>` then `<held>`
  --> world/verbs.qv:41:15
   |
41 |     grammar = "light <object> with <held>", "light <object>";
   |               ^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  = note: a verb's sentences have the same `<object>` and `<held>`, in the same order, so that what responds always means the same thing
```

Declare a second verb for the shorter sentence, as the game does with `light_alone`.

Some mistakes only show when somebody plays. Move `$lit = true;` below `ego.move_to(night, 80, 142);`, and the game compiles, but the lamp never counts as lit: moving to another room ends the handler there.

## Exercises

1. Let the player type `pour oil into lamp`. Which object responds? Put what filling the lamp does in a method, so that it is written once.
2. The logbook still says that there is no oil left. Let the keeper read something else in it once the lamp is lit.
3. Show the beach at night with the lighthouse dark, if the player comes back without lighting the lamp after dark. What has to remember what time it is?
4. Take away the `on drop` in the closing room, and find out how to lose something there for good. Does it matter, that late in the game?
5. Draw a map of what needs what in this game, from the lamp back to the first beach. Where could you add another step, and which steps can be done in either order?

## Where to go from here

That was the last chapter. You have seen all of the language that this tutorial covers, and a complete game that uses it. [The design document](../../DESIGN.md) describes everything in detail, [the library's reference](../../library.md) lists what you can import, and [the examples](../../examples) show features that the island had no use for. The best next chapter is a game of your own.
