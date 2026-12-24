# qvfmt: the Questive source formatter

**Status.** Design for #136, with directories as inputs (#157), implemented. `qvfmt` formats files and standard input, with `--check`, as described here, wrapping lines to the width set by `--max-width` or `qv.toml`, and searches the directories it is given. The repository's own sources are formatted, and CI's "Questive formatting" job checks them with `qvfmt --check .`. `qvfmt` is a tooling detour, not a language feature: it changes nothing `qvc` accepts or produces, and it is tracked outside the roadmap's milestones.

`qvfmt` rewrites Questive source in one canonical style, so that every game's source looks the same however it was typed. It ships alongside `qvc`, from the same crate and at the same version, and supports exactly the language that version of `qvc` does.

`qvc` keeps accepting any valid source, whatever its whitespace, including indentation with tabs. The conventions in [Source conventions](DESIGN.md#source-conventions) are a style, which `qvfmt` applies, not rules the compiler enforces. The naming conventions there (`$snake_case`, `PascalCase` and so on) are beyond a formatter, which never renames anything; a future `qvlint` may check them.

## What qvfmt guarantees

- **Only layout changes.** The output has exactly the tokens of the input, in the same order, with every name, number and string literal byte for byte as written. Only the whitespace between tokens changes, and the comments' indentation and tabs (see [Comments](#comments)). Declaration and statement order is kept, and so are parentheses, including redundant ones: `$a + ($b * $c)` stays as written.
- **It checks itself.** Before writing anything, `qvfmt` lexes its own output again and compares it with the input, as described in [The self-check](#the-self-check). A mismatch is an internal error, reported without writing, rather than a changed program.
- **Deterministic and idempotent.** The output depends only on the input and the maximum width, and formatting it again changes nothing.
- **Valid input only.** A file that does not lex and parse is reported with the compiler's own diagnostic and left unchanged. `qvfmt` checks syntax only: a file with, say, an unknown name or a type error is still formatted, as `qvfmt` never resolves names or imports.

## Canonical style

```text
// The keeper's boat.
area island {
    var $visits = 0;

    on key(F3) {
        ego.move_to(beach, 40, 150);
    }

    room beach {
        picture = beach_picture;
        east = cove;

        on enter {
            $visits += 1;
            if $visits == 1 {
                print("The keeper steps off his boat.");
            } else {
                print("Back on the beach again.");
            }
        }
    }
}
```

### Indentation and braces

- Each level of nesting is indented four spaces. The output never contains a tab outside a string literal (see [Tabs](#tabs)).
- An opening brace ends the line that starts its declaration, handler, `if` or block, after one space: `room beach {`, `on key(F3) {`, `if $visits == 1 {`. A standalone block's `{` stands on its own line.
- A closing brace stands on its own line, at the indentation of the line that opened it. `else` and `else if` follow it on the same line: `} else if $tide > 2 {`, `} else {`.
- An empty body is written `{}`, as in `on enter {}` or `room hut {}`.

### One thing per line

Each property, binding, handler, statement, `use` and declaration starts a new line. A property with several values stays on one line when it fits: `words = "shell", "seashell";`.

### Spaces

- One space either side of `=`, compound assignments such as `+=`, and every binary operator: `$a + $b * 2`, `$tide >= 3 && !$raining`.
- No space after `!`: `!$raining`.
- One space after each comma and none before it: `ego.move_to(beach, 40, 150)`.
- No space inside parentheses, before `(` in a call or handler argument list, or around `.` and `::`: `print("Hi")`, `on key(F6)`, `gull.show(36, 60)`, `use world::caves;`.
- No space before `;`.
- Keywords and modifiers are separated by one space: `unmanaged object gull`, `var $x = 1;`.

### Blank lines

- A run of blank lines between two things in the same block or at the top level becomes one blank line, and a single blank line is kept. `qvfmt` adds no blank lines of its own, so the author's grouping survives.
- Blank lines directly after an opening brace or before a closing brace are removed, and so are those at the start and end of the file.
- The file ends with exactly one line feed, and no line ends with spaces.

### Line endings and encoding

The output is UTF-8 without a byte-order mark, with LF line endings, whatever the input used. `qvc` accepts both, and one canonical form keeps diffs clean.

### Wrapping long lines

The maximum width, 100 columns by default (see [Configuration](#configuration)), is a target, not a limit. Columns are counted in Unicode scalar values, as the compiler's diagnostics count them, including the indentation. A statement or a heading, such as `on key(F2) {` or `if CONDITION {`, that would be longer is broken in one of these ways:

1. **A list in parentheses**: a call's arguments, a method call's or a handler's, when the line has no binary operator outside parentheses and only one such list. Each item goes on its own line, indented one level more than the line that opened the list, and the `)` goes on a line of its own at that line's indentation. There is no trailing comma, as the grammar does not accept one.

   ```text
   // With max_width = 32:
   ego.move_to(
       underground_pool,
       110,
       150
   );
   ```

   A list whose only item is a string literal, such as a `print`'s message, is never broken, so that every message reads the same, however long.

2. **A property's list of values**: likewise, one value per line, with the `;` after the last.

   ```text
   words =
       "shell",
       "seashell";
   ```

3. **A binary expression**: before the operators of its lowest-precedence level outside parentheses, with each continuation line indented one level more than the first. An `if`'s condition is broken the same way. A line with such an operator is broken here rather than at an argument list, so that `if lamp.lit(beach, cove) && $raining {` is broken before the `&&`.

   ```text
   if $tide_is_out && $lantern_lit && $visits_to_the_caves > 2
       || $has_rope && $knows_the_way
   {
   ```

   When a condition is broken, its `{` stands on its own line at the `if`'s indentation, so the body is easy to tell apart from the condition. If the first operand is still too long, it is broken at its own operators, with its continuations one level further in than the others, so that the layout shows the precedence:

   ```text
   if $tide_is_out
           && $lantern_lit
           && $visits_to_the_caves > 2
       || $has_rope && $knows_the_way
   {
   ```

   An empty block keeps the `else` or `else if` after it on its line, so one line can hold several conditions, as in `if $a {} else if $b {}`. Each is wrapped on its own, never as one expression across the others. A heading follows the one before on its line if they fit together; if not, the one before ends before its `{}`, which goes on a line of its own, as a broken condition's `{` does, and the next heading follows it there:

   ```text
   if $first || $second
   {} else if $third
       && $fourth
   {}
   ```

The parts produced by a break are formatted by the same rules, so a broken argument that is still too long is broken again inside. A line is broken only if every line that results fits; otherwise it is left as it is, however long. So a long string literal, a long name, an expression in parentheses, which is not broken inside, or a line whose breaks would still leave a part too long stays whole. `qvfmt` never splits or changes a string literal, so a long `print` stays one line.

Only a whole statement or heading is wrapped. A comment after it is not counted in its width, and stays after its last line. A statement that a comment already breaks across lines (see [Comments](#comments)) is left as it is.

### Comments

- A comment on its own line is indented like the next line of code at the same level; at the end of a block, like the block's contents.
- A comment after code on the same line stays there, one space after the code. Alignment between such comments on neighbouring lines is not kept.
- A comment inside a statement or a declaration's heading, such as between two arguments, stays between the same two tokens. It ends its line, and what follows goes on the next line, indented one level more, as does a comment on its own line there. A comment between a `}` and its `else` keeps the `else` on the next line.
- A comment's text is kept as written, except that spaces at the end of it are removed and each tab is replaced by spaces up to the next multiple of four columns, counted from the comment's `//`. The comment's own alignment therefore survives it being moved to another indentation. Comments are never reflowed or rewrapped, and a long comment line is left long.

### Tabs

- Tabs used as whitespace between tokens, including indentation, are replaced by the canonical layout.
- Tabs in comments are expanded to spaces, as described in [Comments](#comments).
- A tab inside a string literal is part of the program, so `qvfmt` keeps it and warns at its position that the output still contains a tab. The rest of the file is formatted and written as usual, but `qvfmt --check` reports the file as not canonical, so a tab in a string never passes a check. A tab in a message is already an error on AGI; one in a resource path, such as a picture's `file`, is not.

## Configuration

Formatting is configured in `qv.toml`, a project file meant to be shared with future tools, each in a section of its own. `qvfmt` reads only the `[fmt]` section, and `max_width` is its only setting:

```toml
[fmt]
max_width = 120
```

- **`max_width`** is an integer from 40 to 1000, 100 by default. It may be written in any form TOML allows for an integer, such as `1_000` or `0x50`.
- **Finding the file.** `qvfmt` looks for `qv.toml` in the directory of the file it formats, after following symbolic links as `qvc` does (see [Files and links](#files-and-links)), then in each parent directory up to the root, and uses the first one it finds. For standard input it starts at the directory of `--stdin-path` if given, following symbolic links if that path exists; if it does not, at its nearest ancestor directory that does, so that a new file in directories not yet made, as an editor may format it, finds its project's `qv.toml` wherever the editor runs. Without `--stdin-path`, it starts at the current directory. Only a file, or a link to one, counts, so a directory named `qv.toml` is passed over. A `qv.toml` that cannot be looked at, such as a broken link or one into a directory that cannot be read, is an error, rather than passed over for one further up with other settings; so is a `--stdin-path` with a directory on the way that cannot be looked at, rather than falling back to the current directory. Only the nearest `qv.toml` counts: one without a `[fmt]` section gives the default width, and settings are never merged from several files. Files formatted in one run each use their own nearest `qv.toml`.
- **Precedence.** `--max-width` on the command line wins over `qv.toml`, which wins over the default. With `--max-width`, which takes the same range as `max_width`, `qv.toml` is not read at all, so it is used even where a `qv.toml` has errors.
- **Errors.** A `qv.toml` that is not valid TOML, a `[fmt]` that is not a table, an unknown key in `[fmt]`, and a `max_width` that is not an integer from 40 to 1000 are errors, shown like the compiler's, at their line and column in the file, which is named by its path from the current directory where it is in it. Every problem in a file is reported, once in a run however many files use it, and each file that would be formatted under it is left unchanged and named, with exit status 2. A `qv.toml` that is not valid UTF-8 is an error too, and a byte-order mark at its start is ignored. Other sections and their keys are ignored, so other tools can use the same file: `qvc --run` reads its `[run]` section (see the [README](../README.md#defaults-for---run)). The `qv.toml` of a user's own that `qvc --run` also reads is not read by `qvfmt`, so that a project's format does not depend on who formats it.

Further settings, such as indentation or brace placement, are deliberately not planned: one style, everywhere, is the point. A new setting would need a concrete case and a design decision of its own.

The tutorial uses 80 columns, through a `qv.toml` in `docs/tutorial`; games with longer lines, like the examples, can choose a wider limit.

## Command line

```sh
qvfmt game.qv world/*.qv            # format files in place
qvfmt .                             # every .qv file under this directory
qvfmt --check .                     # report files that are not formatted
qvfmt docs/tutorial demo game.qv    # directories and files together
qvfmt --max-width 120 game.qv       # override qv.toml
qvfmt < game.qv > formatted.qv      # standard input to standard output
qvfmt --stdin-path world/caves.qv < caves.qv
```

- **Files.** Each file named is formatted in place, as described in [Files and links](#files-and-links). A file whose formatting is unchanged is not written, so its modification time stays. Imports are not followed: only the files named, and those found in the directories named, are formatted.
- **Directories.** Each directory named is searched for source files, in all its subdirectories, as described in [Directories](#directories).
- **Standard input.** With no file names, `qvfmt` reads standard input and writes the formatted source to standard output, and nothing else; diagnostics always go to standard error. `--stdin-path PATH` gives the path used to find `qv.toml` and shown in diagnostics; the file need not exist.
- **`--check`.** Nothing is written. Each file that formatting would change, or that has a tab in a string literal, is named on standard error. With standard input, nothing is written to standard output.
- **Several files.** Each file, named or found, is handled on its own: an error in one is reported, leaves that file unchanged, and does not stop the others.
- **Exit status.** 0 when every file was formatted or, with `--check`, was already canonical; 1 when `--check` found a file to format, and no file had an error; 2 when any file or configuration had an error, or for a usage error.
- **Diagnostics** look like `qvc`'s, with the file, line, column and source line.

### Files and links

`qvfmt` follows the compiler's policy for symbolic links (see [Explicit imports and source order](DESIGN.md#explicit-imports-and-source-order)): a source file is identified by its canonical path, after following symbolic links, and `qvc` resolves its resource and `use` paths from that path's directory.

- **Symbolic links.** A file named through a symbolic link, or through a directory that is one, is resolved to its canonical path first. That path decides which `qv.toml` applies, and it is the file rewritten: the link itself is left as it is and still points to the formatted file. Diagnostics name the file as it was given on the command line.
- **Replacing a file.** The formatted source is written to a new temporary file in the canonical file's directory, which then replaces the canonical file by renaming, so an interrupted run leaves either the old file or the new one, never part of each. The file's permissions are kept. If the temporary file cannot be created or renamed, the file is left unchanged and the error reported.
- **Hard links.** Renaming over a file with more than one hard link would separate it from its other names, which would keep the old source. `qvfmt` therefore refuses to rewrite such a file, reporting how many links it has, and leaves it unchanged. `--check` still checks it, and standard input and output can format it by hand.
- **The same file twice.** Names that reach the same canonical file, through links or by being repeated, format it once. So do overlapping inputs, such as a directory and a file or subdirectory inside it, and the file is handled at its first appearance in the order below.

### Directories

A directory on the command line is searched for source files, in all its subdirectories, without any option to ask for it. This is how a project, or the repository's CI, checks all its source with one command, `qvfmt --check .`, and a newly added file is included without listing it.

- **Source files.** A regular file whose name ends in `.qv`, the extension `use` adds, is formatted. Any other file is ignored, and nothing found is followed through its `use` imports.
- **Ignored files.** Inside a git repository, the search skips whatever git itself ignores: the patterns in the `.gitignore` files of the searched directory, of its subdirectories and of its parents up to the repository's top, in `.git/info/exclude`, and in the user's global excludes file. A game's build output and Cargo's `target` directory are usually ignored there already, and the Questive repository's `target/tmp` holds many `.qv` files written by its tests, some deliberately invalid, which `qvfmt --check .` must not see. Outside a git repository, nothing is skipped for this reason. No other ignore files are read, and `qv.toml` has no setting for it.
- **Hidden entries.** A directory or file whose name starts with `.`, such as `.git` or `.github`, is skipped, and so, on Windows, is one with the hidden attribute.
- **Symbolic links.** A symbolic link found in the search is skipped, whether it points to a directory or a file. Not entering linked directories means the search cannot loop or leave the tree it was given; a linked file is formatted when its target is in the tree, and otherwise can be named explicitly.
- **Named paths.** These rules apply only to what a search finds. A file or directory named on the command line is always used, even if it is hidden or ignored, and a symbolic link named there is followed, as [Files and links](#files-and-links) describes; within a named directory, the rules apply to what it contains.
- **Order.** Inputs are handled in the order given on the command line. In each directory, files and subdirectories are visited in order of their names, compared byte by byte, with each subdirectory searched where its name falls, so the order does not depend on the filesystem.
- **Configuration.** Each file found uses its own nearest `qv.toml`, with `--max-width` winning over it, exactly as a file named on the command line does.
- **Names.** A file found is named by the directory given followed by its path in it, so `qvfmt game` shows `game/world/caves.qv`, and `qvfmt .` shows `world/caves.qv`, without the `./`.
- **Errors.** A directory or entry that cannot be read, or an ignore file that cannot be read, is an error naming its path, with exit status 2, as for any other error; the search goes on with the rest. A directory with no source files in it is not an error.

## How it is built

- **Shared front end.** `qvfmt` uses the compiler's own lexer and parser, so it accepts exactly what `qvc` accepts. The lexer gains an option to return the comments it now skips, with their spans; `qvc` does not use it, and its behaviour is unchanged.
- **Printing from tokens.** The parser only checks that the file is valid. The formatter then prints the file's tokens and comments, in the order they appear in the source, choosing nothing but the whitespace between them: line breaks and indentation from the braces, semicolons and comments, and spaces from each pair of neighbouring tokens. Tokens, literals included, are copied from the source text exactly, never rebuilt from their values. Printing this way cannot reorder anything. The syntax tree keeps some declarations' members in separate lists (an object's properties and handlers, a room's properties, bindings and handlers, and an area's items and handlers), so printing from it would have had to merge them back by position, and a declaration added later could get this wrong. Every comment is printed where it was, between the same two tokens, even inside an expression.
- **Wrapping** (see [Plan](#plan)) finds argument lists and lists of values from their parentheses and commas, and the levels of binary operators from the parser's table of precedence, applied within each pair of parentheses.
- **Self-check.** See [The self-check](#the-self-check).
- **TOML.** `qv.toml` is read with the [`toml`](https://crates.io/crates/toml) crate, licensed MIT or Apache-2.0, compatible with Questive's MIT licence, and added to the third-party notices. Only its parser is used, which keeps each value's position for errors, without its `serde` support. The library's `config` module reads the file, so that other tools can share it.
- **Searching directories.** The search uses the [`ignore`](https://crates.io/crates/ignore) crate, from ripgrep, licensed Unlicense or MIT, with its own ignore files and its `.rgignore` support turned off, so only git's rules apply. It and its dependencies are added to the third-party notices under MIT, or MIT or Apache-2.0.
- **Hard links on Windows.** Stable Rust gives a file's number of hard links only on Unix, so on Windows `qvfmt` reads it from the file's handle, as `GetFileInformationByHandle` gives it, through the [`winapi-util`](https://crates.io/crates/winapi-util) crate, licensed Unlicense or MIT, a Windows-only dependency.
- **Packaging.** `qvfmt` is a second binary of the `questive` crate, `src/bin/qvfmt.rs`, with the formatter itself in the library, and the release workflow bundles it with `qvc` through the shared workflow's `extra-bin-names`.

### The self-check

Both the input and the output are lexed, keeping comments, into one sequence each, in source order, of two kinds of element:

- a **token**: its kind and its exact spelling, the bytes of the source text it covers, so a changed name, number or string literal is a mismatch even though its kind is the same;
- a **comment**: its text after the changes `qvfmt` makes to comments, with spaces at its end removed and its tabs expanded from its `//`, which do not depend on where the comment is placed.

The two sequences must be equal, element by element. Because comments are interleaved with the tokens rather than compared as a separate list, a comment that moves across a token, from before a `}` to after it, say, is a mismatch too. Positions are not compared, as reformatting changes them all. The self-check is a function of its own, tested directly with outputs that a faulty printer could produce: a changed spelling of a name, a number and a string literal, a token added, dropped or swapped, a comment moved across a token, and a comment's text changed. Each must be rejected.

## Plan

Each step is a pull request, and each leaves `qvc` unchanged:

1. This design.
2. The lexer's option to keep comments, with tests showing `qvc`'s results are unchanged.
3. The formatter, without wrapping, in two pull requests:
   1. The formatter in the library, with the self-check and its negative tests. Tests format every `.qv` file in the repository, check that each is idempotent and still compiles to the same game files, and cover comments, tabs and literals, and members of objects, rooms and areas interleaved in every order with comments between them.
   2. A minimal `qvfmt` reading files or standard input, with `--check` and the handling of links. Tests in temporary directories cover a file named through a symbolic link and through a linked directory (the link kept, its target formatted), a hard-linked file (refused and unchanged), and one file named twice.
4. Wrapping at the maximum width, with tests at 80, 100 and 120 columns, and for long indivisible tokens, strings, nesting and precedence.
5. `qv.toml` and `--max-width`, with tests for finding the file, precedence, a missing `[fmt]`, invalid settings, unrelated sections and standard input, in temporary directories.
6. Packaging and documentation: the release workflow, the README, and the third-party notices.
7. Directories as inputs (#157), with tests in temporary directories, some inside a git repository made for the test: nested directories, mixed and overlapping inputs, only `.qv` files chosen, the order of discovery, ignored and hidden entries skipped but used when named, symbolic links to files and directories skipped, a link to a parent directory not looping, each file's own `qv.toml`, an unreadable directory reported, and unchanged files not rewritten. A misformatted file deep in a tree makes `--check` fail without writing anything, and after formatting the tree, `--check` passes.

Then, once the formatter is stable, two more pull requests, apart from the implementation:

8. Formatting the repository's own Questive source, with a `qv.toml` in `docs/tutorial` giving 80 columns, and the examples at the default of 100. The examples' and chapters' READMEs show their games' source, which the tests compare with the files, so each README listing is updated with its file. Only formatting changes.
9. A CI step that builds `qvfmt` from the checkout and runs `cargo run --bin qvfmt -- --check .` at the repository's top, so CI fails on any source that is not canonical or that `qvfmt` reports an error for, including a new file, without the workflow naming any. CI never rewrites source.
