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

`NumFromStr` reads `N` and `W` as every decimal digit that follows, with no limit. So `%v42` followed by the text `5` is read as `%v425`, a variable that does not exist. A `\` stops the number: `%v42\5` is variable 42 followed by the text `5`, as the escape copies the next character as it is. The same is true of a `|` after `%vN`, which would otherwise start a width, and of a digit after `%sN`.

Neither stage can turn a substitution into a `%`: `%v` gives digits, and the `true` and `false` used below are letters. So the second stage does not change substituted text, and the rejection of a literal `%` (#17) is not needed for it.

## Booleans

Boolean bindings are flags, which no sequence displays. The obvious lowering, printing one of two messages depending on the flag, needs 2<sup>n</sup> messages for `n` booleans in one string. Instead, each boolean can be copied into one of the interpreter's strings before the message is printed, with `set.string(sK, "true")` or `set.string(sK, "false")` depending on the flag, and displayed with `%sK`. That is two messages for the whole logic, `true` and `false`, and a few bytes of code for each boolean, and the string only has to hold its value until `print` returns.

## The formatter's buffer

The buffer `_Print` writes into is `printBuf`, 600 bytes on the stack of `WindowNoWait`. `_Print` does not count bytes. It stops when the message has more lines than the window can hold: before each line, it returns if `numLines` is more than `winBot - WINTOP`, 19 with the default `winBot` of 20, and each line holds at most `WINWIDTH`, 30, characters. `WindowNoWait` checks the line count afterwards, and if there are too many lines it shows "Message too verbose" with the first 20 bytes of the stored message instead.

So whether the buffer is overrun depends on how the text wraps:

- A line that wraps at a space ends with a newline in place of the space, so it takes no more bytes than the characters it shows.
- A line without a space is broken after 30 characters with a newline added, 31 bytes.
- `Print` adds a terminating zero after the last line.

For text that shows `L` characters, whether written or substituted, the buffer holds at most `L + L / 30 + 1` bytes, which is no more than 600 while `L` is at most 580. Beyond that, a message without spaces can fill 20 lines of 31 bytes and the zero, 621 bytes, before `_Print` stops, and the checks come too late. Escapes and `%` sequences take fewer bytes in the buffer than in the stored message, so the stored length does not matter.

A window shows at most 19 lines of 30 characters. The loop that fills a line stops once it holds 30 characters and adds a newline whether or not the text has ended, and `Print` then counts the line after it, so a message whose last line is full takes 20 lines and is too verbose. So a message shows at most 569 characters on 2.936, whatever its wrapping, and one that shows at most 569 cannot overrun the buffer. `winBot` is changed for Hercules graphics, but the bound above does not depend on it. A message can also be too verbose with fewer characters, as wrapping at spaces leaves lines short; that is a matter of layout, which is not checked, as before.

## Test game

The test game is written by [`examples/agi_format_probe.rs`](../../examples/agi_format_probe.rs), which compiles a one-room game through the library and replaces its room's logic with hand-written code and messages, so that the messages can use any of the sequences above. It writes only the game's own files:

```text
cargo run --example agi_format_probe -- OUTPUT_DIR
```

Copy an interpreter's files beside them to run it. The room sets `v40` to 0, `v41` to 255, `v42` to 7, `v43` to 42 and `v255` to 99, sets `f40` and resets `f41`, copies `f40` and `f41` into `s1` and `s2` as above, and prints its messages one after another. Before `J`, it sets `v43` to 200, resets `f40` and copies `f40` into `s1` again. The game was compiled from commit `4333dc5` with the example's code, and run on interpreter 2.936 under DOSBox-X 2026.01.02 and on ScummVM 2026.1.0. Both showed the same text for every message up to `P`:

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
| `L: string then digit %s1\5 (want true5); %s1\|3 (want true\|3).` | `L: string then digit true5 (want true5); true\|3 (want true\|3).` |
| `M: string then string %s1%s2 (want truefalse); value then string %v42%s1 (want 7true).` | `M: string then string truefalse (want truefalse); value then string 7true (want 7true).` |
| `N: digit before 5%v42 (want 57); at end %v42` | `N: digit before 57 (want 57); at end 7` |
| `O: back\\slash, \\%v42 (want \\7), %v42\\ (want 7\\), two \\\\ (want \\\\).` | `O: back\slash, \7 (want \7), 7\ (want 7\), two \\ (want \\).` |
| `P: ends with a backslash \\` | `P: ends with a backslash \` |
| `J: changed: x=%v43 ready=%s1 (want 200, false).` | `J: changed: x=200 ready=false (want 200, false).` |

The values were read when each message was shown, not when the logic was loaded: `J` showed the new values. A `|` after `%sN` is not special, unlike after `%vN`, but escaping it does no harm.

The long messages, each a label and a run of characters without spaces:

| Message | Shows | 2.936 | ScummVM |
|---|---|---|---|
| `Q:` and 560 `x` | 562 characters | 19 lines, the window's height | the same |
| `R:` and 150 `%v41`, 602 bytes stored | 452 characters | 16 lines | the same |
| `S:` and 575 `x` | 577 characters | "Message too verbose", then the game went on | the whole text, in a window of 20 lines |
| `V:` and 567 `x` | 569 characters | 19 lines, the last of 29 characters | the same |
| `W:` and 568 `x` | 570 characters | "Message too verbose", then the game went on | the whole text, in a window of 20 lines, the last empty |
| `X:` and 569 `x` | 571 characters | "Message too verbose", then the game went on | a window taller than 2.936 allows |
| `U:` and 640 `x`, shown last | 642 characters | no window; the screen stayed black, and Alt+Z then showed no quit dialog: the interpreter had stopped | the whole text, in a window that did not close when Enter was pressed |

`U` overruns the buffer on 2.936, as the source predicts, and stops the interpreter. ScummVM does not limit messages in the same way, so it is not evidence that a long message is safe.

And the hazards, shown after `X`:

| Stored message | 2.936 and ScummVM display |
|---|---|
| `K: unescaped digit %v425 (hazard).` | `K: unescaped digit 0 (hazard).` |
| `T: unescaped digit %s15 (hazard).` | `T: unescaped digit  (hazard).` |

Both read a variable 425 and a string 15, beyond the 256 variables and 12 strings there are. On 2.936, that is whatever is in memory after them.

Physical hardware has not been tested yet.

## Proposed lowering

For a string literal with interpolations in a `print`, the message is built from its segments in order, and then encoded:

- Literal text is encoded as now: printable ASCII, a backslash doubled, and `%` rejected.
- A binding whose value is known at compile time is written into the message as text: its decimal value, or `true` or `false`. It is then literal text like the rest.
- An integer binding stored in variable `N` becomes `%vN`.
- A boolean binding stored in flag `F` is copied, just before the `print`, into a string, with `set.string` and the messages `true` and `false`, and becomes `%sK`. The strings `s1` to `s11` are the compiler's scratch space for this: each boolean binding in the message has one of its own, live from its `set.string` until the `print` returns, and the same binding used more than once in a message, found by the binding it resolves to rather than by its spelling, is copied once and uses the same string. So a message can show at most 11 different booleans whose values are not known when the game is compiled; more is a source-located error. `s0` is left alone, as descriptions of AGI give it a special role as the input prompt, which the recovered source does not settle. A string holds up to 40 bytes (`STRLENGTH` in `GAME.H`), and nothing else in a Questive game uses the strings yet, so they need not be kept between messages. When string bindings or other values shown through strings (#97) need the interpreter's strings, this scratch space can be allocated differently.
- After the segments are joined, every `%vN` or `%sN` that is followed by a digit or a `|` has a `\` written before that character, whatever segment it comes from: written text, a substituted value known at compile time, or nothing in between, as at the end of one interpolation and the start of the next. So `print("$foo$bar");` with `$foo` in `v42` and `$bar` known to be 5 is stored as `%v42\5`, not `%v425`.
- A message whose text could show more than 569 characters is a source-located error, whether or not it interpolates (see [the formatter's buffer](#the-formatters-buffer)). Its length counts each written character once, a value known at compile time by its text, an integer that is not known as 3 characters and a boolean that is not known as 5.
- Messages are shared as now, by their encoded text, so the same interpolation of the same binding in one logic is stored once.

The bindings' variables and flags are those the binding already has: a local, a shadowing binding or a `let` worked out at run time is shown from its own slot, which holds its value while the `print` runs, because the interpreter formats the message before `print` returns.

Text that does not fit the message window for other reasons, such as wrapping, remains unchecked, as for messages without interpolations.

## Tests for the implementation

The implementation's tests should cover, besides the language rules:

- the encoded message for adjacent interpolations, an interpolation followed by written digits, a `|`, or a value known at compile time, a boolean followed by a known integer, and an interpolation at the end of a message;
- `\$`, `\\`, a backslash written before an interpolation, and `\$` followed by a name, which is text;
- a boolean used more than once in a message, sharing one string, and the limit of 11 different booleans, with 11 accepted and 12 an error;
- the length limit, with 569 shown characters accepted and 570 an error, counting unknown integers and booleans at their widest, and a message without interpolations over the limit.

## Compiled interpolation

The test game above was written by hand. To check what the compiler itself generates, [`agi-interpolation/probe.qv`](agi-interpolation/probe.qv) is an ordinary Questive game that uses interpolation, and it is compiled with `qvc`:

```text
qvc -o OUTPUT_DIR docs/research/agi-interpolation/probe.qv
```

Copy an interpreter's files beside the output to run it. Its room prints nine messages, each labelled with a letter and saying what it should show. The game was compiled with `qvc` from commit `32b57f3` with the source in this directory, and run on interpreter 2.936 under DOSBox-X 2026.01.02. Every message showed what it says it should:

| Message | Covers | 2.936 shows |
|---|---|---|
| `A` | integers that are not known (`$n`, `$big`) and one that is (`$k`) | `n=7 big=255 k=5` |
| `B` | one boolean shown three times, sharing a string | `true, true, true` |
| `C` | an integer and a boolean assigned between messages | `n=42 ready=false` |
| `D` | adjacent interpolations, and a written or known digit or `\|` after an integer or boolean | `425 420 42\|3 false5 false\| 4242` |
| `E` | `\$`, `\\`, a backslash before and after an interpolation, and two backslashes | `$n \ \42 42\ \\` |
| `F` | 11 different booleans in one message, using `s1` to `s11` | `true false true false true false true false true false true` |
| `G` | three of those booleans changed, and one shown twice | `false true false false` |
| `H` | 569 characters without spaces: `H:`, `$big` as 255, `$ready` as `false` and 559 dots | the whole message in 19 lines, the last of 29 characters |
| `I` | the game going on after `H` | `done` |

With one more dot, `H` is an error at compile time, as it could show 570 characters. The test `interpolation_probe_shows_what_2936_showed` in `src/agi/lower.rs` runs the same game in the simulator and checks that it shows this text, so the simulator and the interpreter can be compared.
