# Questive

Questive is a planned object-oriented programming language and toolchain for parser-driven graphical adventure games, inspired by Inform 6 and Sierra's classic adventure interpreters.

The goal is to describe rooms, objects, characters, grammar and interactions at a high level while compiling to resources usable by original interpreters on vintage hardware.

## Project status

Questive is in early development. `qvc` compiles games to AGI 2 game files, which run in ScummVM and on Sierra's original DOS interpreter. The player walks around with the arrow keys and types commands, and games have rooms, objects to carry and use, characters, and a library of common commands and behavior. Pictures and views are imported from files made with AGI editors.

- Compiler: `qvc`, implemented in Rust.
- Formatter: `qvfmt`, which lays out `.qv` source in Questive's one canonical style.
- Source files: `.qv`.
- Initial target: AGI 2.
- Planned targets: AGI 3 and additional compatible platforms.
- Longer-term possibility: parser-based SCI, beginning with SCI0.

Point-and-click authoring is outside the project's scope.

See [the design document](https://github.com/questive-tools/questive/blob/main/docs/DESIGN.md) for goals, architectural principles and the initial roadmap. The language syntax and command-line interface are not yet stable.

A future website is planned at `questive.wdlabs.com`.

## Play a game made with it

*A Light on Gull Island* is a short, complete adventure, and the game that the tutorial builds. Releases after 0.5.0 have it as `gull-island-vVERSION.zip`, on [the releases page](https://github.com/questive-tools/questive/releases). It needs [ScummVM](https://www.scummvm.org/), or the interpreter of an AGI 2 game you own, and not Questive. The `README.TXT` in it says how to play.

## Usage

Start with [the tutorial](https://github.com/questive-tools/questive/blob/main/docs/tutorial/README.md), which builds and plays a complete Hello World game, then begins an adventure on an island of rooms to walk between.

```sh
qvc hello.qv -o hello       # compile to AGI 2 game files in hello/
qvc --check hello.qv        # report errors without writing files (or -c)
qvc --run hello.qv          # play it from temporary files, in ScummVM (or -r)
```

`qvfmt` formats source files in place, in the style described in [the formatter's documentation](https://github.com/questive-tools/questive/blob/main/docs/qvfmt.md):

```sh
qvfmt hello.qv world/*.qv   # format files in place
qvfmt .                     # format every .qv file under this directory
qvfmt --check .             # report files that are not formatted, changing nothing
qvfmt < hello.qv            # format standard input to standard output
```

A directory is searched for `.qv` files in all its subdirectories, skipping hidden files and, in a git repository, what git ignores. Lines are wrapped at 100 columns, or at the `max_width` set in the `[fmt]` section of the nearest `qv.toml`, or with `--max-width`. With `--check`, the exit status is 1 if a file needs formatting, and 2 for any error.

`qvc` has a small standard library built in, whose [verbs and traits](https://github.com/questive-tools/questive/blob/main/docs/library.md) a game can import, as in `use std::verbs::look;`. Its source is in [`std`](https://github.com/questive-tools/questive/tree/main/std). To use a library of your own instead, give its directory:

```sh
qvc --std-dir my-stdlib hello.qv -o hello
```

`use std::verbs::look;` then imports `my-stdlib/verbs/look.qv`. This replaces the whole library: a module that is not in the directory is an error, even if it is built in.

To read the built-in library, or to start one of your own from it:

```sh
qvc --list-std                        # list the modules
qvc --print-std std::verbs::look      # print the source of one
qvc --export-std my-stdlib            # write them all to my-stdlib/, for --std-dir
```

`--export-std` refuses to replace existing files unless `--force` is given. With `--std-dir`, `--list-std` and `--print-std` show that library instead.

`qvc` refuses to replace existing game files in the output directory, comparing names without regard to case, and writes nothing in that case. Use `--force` (`-f`) to replace them. Other files in the directory, such as an interpreter's, are always kept.

The output contains game data only. To play it, copy in the files of an AGI 2 interpreter, or open the directory in [ScummVM](https://www.scummvm.org/). Interpreter files are not part of Questive; see [the AGI backend](https://github.com/questive-tools/questive/blob/main/docs/agi-backend.md).

### Trying a game

`qvc --run` compiles a game and plays it in [ScummVM](https://www.scummvm.org/), which must be installed. The Debian package installs it too. It is for trying a game while you work on it. The game's files, its saves, and ScummVM's settings, log and screenshots for this run go in a new temporary directory, which is deleted when ScummVM ends. Your own ScummVM settings and saves are neither used nor changed. The caches that ScummVM shares between all games, such as for icons, are in their usual place, and are kept.

- The game plays full screen. Use `--windowed` for a window.
- `scummvm` is looked for on your `PATH`. Use `--runner-path` for another program, such as `--runner-path /Applications/ScummVM.app/Contents/MacOS/scummvm` on macOS. This must be ScummVM itself, or a wrapper that becomes it: a shell script must start it with `exec`. `qvc` waits for, and stops, only the program it started, so with any other wrapper the game's files could be deleted while ScummVM is still running.
- `--run` cannot be combined with `--output`, `--force` or `--check`.
- If the game does not compile, nothing is started. If the emulator fails, `qvc` exits with its status.
- If `qvc` is interrupted, for example with Ctrl+C, it stops the emulator, deletes the directory and exits with status 130. If it is killed outright, or the computer stops, it cannot, and a directory named `qvc-run-` and some letters is left with your temporary files.

ScummVM has an AGI interpreter of its own. To play the game on Sierra's original one, use `--runner sierra`, with [DOSBox-X](https://dosbox-x.com/) installed and the interpreter from an AGI 2 game you own:

```sh
qvc --run --runner sierra --interpreter ~/games/sq2 hello.qv
```

- `--interpreter` is the directory with `SIERRA.COM`, `AGI` and `AGIDATA.OVL`. These, and the interpreter's `*_GRAF.OVL`, `*_OBJS.OVL` and `HGC_FONT` files, are copied into the temporary directory. The directory itself is only read, and the rest of the game in it is not used.
- The interpreter must run by itself from a hard disk, started with `SIERRA.COM`. Some games' interpreters have a loader with another name, or ask for the original floppy disk, and cannot be used. Version 2.936, from *Space Quest II*, is the one this has been tested with.
- DOSBox-X emulates a PC with an EGA card, with its default settings rather than yours, including any in `DOSBOX_` environment variables, and ends when the game does. What it prints is shown only if it fails.
- `--windowed` works as with ScummVM, and `--runner-path` gives the DOSBox-X program, with the same rule for wrappers.

`--runner agi16` does the same with [agi16](https://github.com/gr-dos/agi16), a free AGI 2 interpreter for DOS. Here `--interpreter` is its program, which is copied:

```sh
qvc --run --runner agi16 --interpreter ~/dos/agi16.exe hello.qv
```

agi16 is still being written, and does not have every AGI command that Questive uses. If a game needs one that is missing, agi16 ends, and `qvc` shows its message, which names the command, and exits with its status. Closing the window ends the game without an error, as with the other emulators.

#### Defaults for `--run`

The `[run]` section of `qv.toml` gives defaults for these options. Only `--run` reads it. Your own `qv.toml` can say where things are on your computer:

```toml
[run]
runner = "sierra"
windowed = true

[run.scummvm]
runner_path = "/Applications/ScummVM.app/Contents/MacOS/scummvm"

[run.sierra]
interpreter = "~/games/sq2"

[run.agi16]
interpreter = "~/dos/agi16.exe"
```

| System | Your own `qv.toml` |
|---|---|
| Linux | `~/.config/questive/qv.toml`, or in `$XDG_CONFIG_HOME` instead of `~/.config` |
| macOS | `~/Library/Application Support/questive/qv.toml` |
| Windows | `%APPDATA%\questive\qv.toml` |

- `runner` and `windowed` are the defaults for `--runner` and `--windowed`. Use `--fullscreen` to play full screen once despite `windowed = true`.
- Each runner has a section for its paths: `runner_path`, as for `--runner-path`, and for `sierra` and `agi16`, `interpreter`. They must be full paths, or start with `~/` for your home directory.
- A project can set `runner` and `windowed` too, in the nearest `qv.toml` to the game: in its directory, or else a parent directory. It cannot set paths. Otherwise, a game from someone else could choose which program `qvc --run` starts.
- Options on the command line win over the project's `qv.toml`, which wins over yours.
- An error in the `[run]` section of either file, or a file that is not valid TOML, is reported, and nothing is started.

## Building

Questive uses Rust 2024 and Cargo:

```sh
cargo build --release
./target/release/qvc --version
./target/release/qvfmt --version
```

`cargo run` runs `qvc`; run the formatter with `cargo run --bin qvfmt`.

[web/](https://github.com/questive-tools/questive/tree/main/web) builds the compiler for web pages.

Before submitting changes, run:

```sh
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo run --bin qvfmt -- --check .
```

CI runs the same checks on every pull request; if `qvfmt` reports a `.qv` file as not formatted, run `cargo run --bin qvfmt -- .` to format it. Releases are published automatically when the version in `Cargo.toml` changes on `main`.

## License

Questive is available under the [MIT License](LICENSE), with an exception for the games you compile with it. Parts of Questive end up in each game: code that `qvc` writes, and what the game imports from the standard library. You can distribute your games, free or for sale, under any terms you like, and without including Questive's license or crediting it.

Release packages also include [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), the licenses of the Rust crates `qvc` and `qvfmt` are built with; [docs/provenance.md](https://github.com/questive-tools/questive/blob/main/docs/provenance.md) explains how it is maintained.
