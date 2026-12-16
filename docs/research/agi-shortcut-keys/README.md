# Shortcut key probe

[`probe.py`](probe.py) writes the hand-assembled AGI 2 game used in [Shortcut keys on AGI 2](../agi-shortcut-keys.md). It needs only Python 3:

```sh
python3 probe.py build              # the counts on the bottom rows
python3 probe.py build-input input  # with the input line on, counts at the top
python3 probe.py build-slow slow    # a cycle every 0.3 seconds
```

Each build is a game directory for an AGI 2 interpreter, without the interpreter's own files. Logic 0 maps F1 to F12 to controllers with `set.key`, and counts the cycles in which each is set. Entering the room prints a message; once it is dismissed, the counts appear on two text rows and change as keys are pressed. Alt+Z quits.
