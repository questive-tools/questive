# Showing binding values in AGI 2 messages

An investigation for #52, which lets a string literal show the values of bindings, as in `print("You have $dollars dollars.");` (see [String interpolation](../DESIGN.md#string-interpolation)). It reads Sierra's recovered source for an older interpreter (<https://github.com/lanceewing/agi>, commit `3762f8a6aa99453c834ece98c2d905d26f15d26f`), as earlier investigations did, and checks what it finds on 2.936 and ScummVM.

## The interpreter's formatter

`print` passes its message to `WindowNoWait` in `PRINT.C`, which formats it in two stages, as the [`%` investigation](../agi-backend.md#message-text) found:

1. `Print` and `_Print` copy the message into a buffer of 600 bytes, wrapping it to the window's width and counting its lines, and expand these sequences:
   - `\` followed by any character: that character, unexpanded;
   - `%vN`: the value of variable `N`, in decimal, as `IToA` writes it, with no leading zeros;
   - `%vN|W`: the same, with leading zeros to make it at least `W` digits (`LeadingZeros` in `ETC.C`);
   - `%sN`: string `N`, one of the 12 strings (`NUMSTRINGS` in `GAME.H`) that `set.string` and similar commands set;
   - `%wN`, `%mN`, `%gN` and `%oN`: the `N`th word the player typed, a message of this logic, a message of logic 0, and the name of the inventory object whose number is in variable `N`.

   An expanded string goes through `_Print` again, so it is wrapped too, and the window is sized from the result.
2. The expanded buffer is written to the screen with `printf`, which formats it a second time. This is what makes a literal `%` unsafe (#17).

`NumFromStr` reads `N` and `W` as every decimal digit that follows, with no limit. So `%v42` followed by the text `5` is read as `%v425`, a variable that does not exist. A `\` stops the number: `%v42\5` is variable 42 followed by the text `5`, as the escape copies the next character as it is. The same is true of a `|` after `%vN`, which would otherwise start a width.

Neither stage can turn a substitution into a `%`: `%v` gives digits, and the `true` and `false` used below are letters. So the second stage does not change substituted text, and the rejection of a literal `%` (#17) is not needed for it.

## Booleans

Boolean bindings are flags, which no sequence displays. The obvious lowering, printing one of two messages depending on the flag, needs 2<sup>n</sup> messages for `n` booleans in one string. Instead, each boolean can be copied into one of the interpreter's strings before the message is printed, with `set.string(sK, "true")` or `set.string(sK, "false")` depending on the flag, and displayed with `%sK`. That is two messages for the whole logic, `true` and `false`, and a few bytes of code for each boolean, and the string only has to hold its value until `print` returns.

## Test game

A test game, not part of the repository, was compiled from commit `4333dc5` through the library, with its room's logic replaced by hand-written code and messages, so that its messages could use the sequences above. The room set `v40` to 0, `v41` to 255, `v42` to 7, `v43` to 42, `v255` to 99, set `f40` and reset `f41`, copied `f40` and `f41` into `s1` and `s2` as above, and printed the messages in the table. It then set `v43` to 200, reset `f40`, copied `f40` into `s1` again, and printed the last two. It was run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. Both showed the same text:

| Stored message | Displayed |
|---|---|
| `A: zero=%v40 max=%v41 seven=%v42 x=%v43.` | `A: zero=0 max=255 seven=7 x=42.` |
| `B: %v42th visit; x%v43y; (%v42)` | `B: 7th visit; x42y; (7)` |
| `C: escaped digit %v42\5 apples (want 75).` | `C: escaped digit 75 apples (want 75).` |
| `D: adjacent %v42%v43 (want 742), repeat %v42 %v42 %v42.` | `D: adjacent 742 (want 742), repeat 7 7 7.` |
| `E: pipe %v42\|3 (want 007); escaped pipe a%v42\\|b (want a7\|b).` | `E: pipe 007 (want 007); escaped pipe a7\|b (want a7\|b).` |
| `F: ready=%s1 done=%s2 (want true, false).` | `F: ready=true done=false (want true, false).` |
| `G:` and `%v41`, 30 times, then `end.` | 30 times `255`, wrapped over five lines in a window sized for them |
| `H: dollar $5 and $score stay literal.` | `H: dollar $5 and $score stay literal.` |
| `I: v255=%v255 v0=%v0.` | `I: v255=99 v0=1.` (`v0` is the room number) |
| `J: changed: x=%v43 ready=%s1.` | `J: changed: x=200 ready=false.` |
| `K: unescaped digit %v425 (hazard).` | `K: unescaped digit 0 (hazard).` |

The last message shows the danger of a digit after `%vN`: both interpreters read a variable 425, beyond the 256 there are, and showed 0. On 2.936 that is whatever is in memory after the variables.

The values were read when each message was shown, not when the logic was loaded: `J` showed the new values.

Physical hardware has not been tested yet.

## Proposed lowering

For a string literal with interpolations in a `print`:

- Literal text is encoded as now: printable ASCII, a backslash doubled, and `%` rejected.
- A binding whose value is known at compile time is written into the message as text: its decimal value, or `true` or `false`.
- An integer binding stored in variable `N` becomes `%vN`. If the next character of the message is a digit or `|`, it is written with a `\` before it.
- A boolean binding stored in flag `F` is copied, just before the `print`, into a string, with `set.string` and the messages `true` and `false`, and becomes `%sK`. Each boolean in the message has a string of its own, from `s1` up, so a message can show at most 11 booleans whose values are not known; more is a source-located error. `s0` is left alone, as descriptions of AGI give it a special role as the input prompt, which the recovered source does not settle. A string holds up to 40 bytes (`STRLENGTH` in `GAME.H`). The strings are not otherwise used by Questive games, and need not be kept between messages.
- Messages are shared as now, by their encoded text, so the same interpolation of the same binding in one logic is stored once.

The bindings' variables and flags are those the binding already has: a local, a shadowing binding or a `let` worked out at run time is shown from its own slot, which holds its value while the `print` runs, because the interpreter formats the message before `print` returns.

Text that does not fit the message window remains unchecked, as for messages without interpolations: an interpolated integer can be up to 3 characters, and a boolean 5.
