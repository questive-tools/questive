# Inventory and input probe

`probe.py` writes the hand-assembled AGI 2 game used in [Inventory and typed commands on AGI 2](../agi-inventory-input.md#the-probe). It needs only Python 3, and writes game data only. To play it, copy an AGI 2 interpreter's files into the output directory, or open the directory in ScummVM. Sierra's interpreter files are not part of Questive and must not be committed.

The probe builds:

```sh
python3 probe.py A                     # input off, Tab not mapped
python3 probe.py B accept tab          # input on, Tab shows the inventory
python3 probe.py C accept tab newroom  # `look` changes rooms
python3 probe.py D accept tab restart once  # keys mapped once (#109)
python3 probe.py E accept tab restart once items256  # 256 items
```

Every build has:

- **Words.**
  - `take` and `get` (one group), `drop`, `inventory` and `i` (one group), and `look`;
  - the nouns `shell` and `seashell` (one group) and `candle`;
  - `the` and `an`, which are ignored.
- **Items.** The shell is in room 1, and the candle is carried.
- **Responses.** The game answers `take`, `drop`, `inventory` and `look` commands. A sentence it does not match gets one of two replies, with `v9` shown:
  - `I don't understand that word.` when there is an unknown word;
  - `I don't understand.` otherwise.

Build E adds:

- **Items.** Items 3 to 254 have empty names and are in room 0. Item 255, `the last item`, is in room 1.
- **Words.** `put`, `where` and `last`.
- **Responses.** `take last`, `drop last` and `put last` move item 255 to room 255, room 0 and the current room. `where` reports its room, and whether `has` and `obj.in.room` are true for it.
