A LIGHT ON GULL ISLAND
======================

The lighthouse on Gull Island has been dark for years, and the supply
boat no longer finds its way. You are on the beach. Perhaps something can
be done about the light.

This is a short adventure game with pictures, in which you type what you
want to do. It was written in Questive, and runs on Sierra's AGI
interpreter, version 2, or in ScummVM.


PLAYING IT IN SCUMMVM

ScummVM runs on most computers, and is free: https://www.scummvm.org/

1. Unpack this archive.
2. Start ScummVM, and choose Add Game.
3. Go into the folder with this file in it, and choose it. ScummVM calls
   the game "Fanmade AGI game".
4. Start the game.

Or, from a command line, in the folder with this file:

    scummvm -p . agi-fanmade


PLAYING IT WITH AN AGI INTERPRETER

You can also play it in DOS, or in an emulator such as DOSBox-X, with the
interpreter from an AGI version 2 game that you own. It is not included
here. The game was tested with version 2.936, from Space Quest II.

1. Copy this folder to a hard disk, under a name that DOS allows, such as
   GULL.
2. Copy the interpreter's files into it: SIERRA.COM, AGI, AGIDATA.OVL,
   the files whose names end in _GRAF.OVL and _OBJS.OVL, and HGC_FONT.
   Do not copy the other game's own files, such as LOGDIR and VOL.0: they
   would replace this game's.
3. Run SIERRA.COM.


KEYS

    Arrow keys    Walk. Press the same one again to stop.
    Enter         Close a message, or finish what you type.
    Tab           See what you are carrying.
    F5            Save the game.
    F7            Restore a saved game.
    F9            Start again.
    Alt+Z         Leave the game.

Walk off the edge of the screen to go somewhere else.


WHAT TO TYPE

Short sentences, such as:

    look
    examine boat
    take shell
    drop shell
    inventory
    open door
    talk to crab

You can also read, close, lock, unlock, enter, climb, give, fill and
light things. Some of them need two things, as in "give shell to crab".

Look at everything, and pick up what you can. You cannot get stuck:
whatever you drop or use up, the game can still be finished.


HOW IT WAS MADE

The game is the last chapter of the Questive tutorial, which builds it
step by step. Its source, and the walkthrough, are at:

    https://github.com/questive-tools/questive

The game is distributed under the MIT License, in LICENSE.TXT.
