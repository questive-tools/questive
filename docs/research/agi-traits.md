# Traits on AGI 2

An investigation for M10 (#224), which lets objects share properties, state and behaviour through [traits](../DESIGN.md#traits-and-object-state).

AGI has no objects with behaviour. A trait has to become ordinary logic code. The question is whether `qvc` can compile a trait's handlers and methods once for each object and place that needs them, which is simple, or has to share the code.

## Cost for each object

[`agi-traits/cost.py`](agi-traits/cost.py) writes games with 1, 10 and 44 lamps, 44 being the most objects a game can have the player carry. What a trait would give each lamp is written out in it: three handlers, and one boolean. The sizes are of logic 0, which holds every object's handlers, with its messages:

| | 1 lamp | 10 lamps | 44 lamps | Code for each more |
|---|---|---|---|---|
| No handlers | 782 bytes | 1,565 bytes | 4,523 bytes | 87 bytes |
| Three handlers that print | 926 bytes | 2,114 bytes | 6,602 bytes | 132 bytes |
| Three handlers with `if` and `else`, and a boolean | 1,012 bytes | 2,767 bytes | 9,397 bytes | 195 bytes |

- **The handlers cost 108 bytes for each lamp,** besides the 87 an object with words costs in any case. For all 44 it is less than 5 KB, of a heap of 57,728 bytes on 2.936, and of the 64 KiB a logic can have.
- **Messages are stored once** in a logic, however many handlers print them, so a trait's text costs logic 0 the same for one object as for 44.
- **State** takes one of the interpreter's flags for each boolean and one variable for each integer, for each object. There are 256 of each, some of them reserved, and they are shared with the game's other bindings (see [Bindings](../agi-backend.md#bindings)). Which limit a game meets first depends on the game. Ten objects with three integers each take 30 variables and little code. A game with hundreds of objects that are only scenery, which are not limited to 44, or with much longer handlers, could run out of code or heap first.

The game with 44 lamps was played on interpreter 2.936 in DOSBox-X and on ScummVM, with the same results: lighting the first and the last lamp left the others unlit, and each kept its own state. How long a command takes with that many objects was not measured.

## Calling a method

Handlers for commands are in logic 0, but a method can also be called from a room, whose code is in another logic. [`agi-traits/calls.py`](agi-traits/calls.py) is a hand-assembled probe of the ways to do that. It runs a method of 19 bytes, which tests a flag and changes it, on 2.936 in DOSBox-X at `cycles=300`, about the speed of an XT. The times are from the interpreter's clock, in whole seconds:

| | Runs | Time | For each run |
|---|---|---|---|
| The method's code, copied to each place | 5,000 | 3 seconds | about 0.6 to 0.8 ms |
| `call`, of a logic that `load.logics` loaded | 5,000 | 5 seconds | about 1.0 to 1.2 ms |
| `call`, of a logic that is not loaded | 250 | 3 seconds | about 12 to 16 ms |
| The code copied to each place, on a flag whose number is in a variable | 5,000 | 3 seconds | about 0.6 to 0.8 ms |

- **A `call` works on both interpreters.** The called logic prints its own messages and shares the caller's variables, and the caller goes on after it. If it changes rooms, neither it nor the caller goes on, on 2.936 and on ScummVM.
- **A logic that is not loaded is read from the disk at every call.** Here that was a folder of the host, with nothing on the screen to redraw. From a floppy it will be slower, which was not measured.
- **It is also unsafe for a method that loads a view,** if the reconstruction of `LOGIC.C` published with Sierra's sources is right: after the call, `_CallLogic` frees the logic and everything loaded after it. This was not tested. `load.logics` avoids it, but takes the method's memory in every room that might call it, and an entry in the script buffer.
- **Finding the state through a variable costs little.** The last row is also a copy at each place, and not one body that several objects share. It shows only that using a flag through a variable takes about as long as using it directly. What sharing one body would cost altogether was not measured: it would need this and a `call`, and code to find each object's state.
- **Copies cost size.** Each room that calls a method gets its code and its messages again, and so does each place in a room that calls it.

An emulator's cycle count is not a measurement of a real XT, and nothing here has been run on physical hardware.

## Conclusion

Compile a trait's handlers once for each object, and copy a method's code to each place that calls it, as if both were written there. It is the simplest, nothing measured here was faster, and the sizes are small for objects and methods like these. That makes it the one to start with, not the best for every game.

Sharing the code, with indirect flags and variables in a loaded logic, would change nothing an author can see. It can be added later if a game's size needs it.
