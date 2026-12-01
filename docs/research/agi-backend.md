# AGI backend investigation

Status: recommendation accepted (issue #3). The decision is recorded in [DESIGN.md](../DESIGN.md#agi-backend-decision); this document is its rationale and is kept as written at acceptance, apart from this status line.

## Summary

**Recommendation: generate AGI logic bytecode and resource files directly in Rust, without a third-party AGI compiler or library at build time or run time.** Use existing tools and specifications as references and as independent test oracles, not as dependencies.

The main reasons:

- The AGI 2 container formats that `qvc` must write are small and well documented. A dependency-free experiment of about 380 lines, including AGI 3 LZW and picture compressors, produces an AGI 2 and an AGI 3 "Hello, World!" game. ScummVM runs both. Under DOSBox-X, Sierra's original interpreters run both: version 2.936 runs the AGI 2 game and version 3.002.149 the AGI 3 game, uncompressed or compressed (see [Experiment](#experiment)).
- No existing AGI compiler is a good fit as a library. The maintained ones are GPL-licensed (WinAGI, QT AGI Studio) or are a stale TypeScript project with incomplete license metadata (Agikit). None are in Rust.
- Emitting conventional logic source for an external compiler would add a second compiler and a second diagnostics layer. Mapping its errors back to Questive source would be awkward, and it would tie builds to another toolchain (Node.js or .NET).
- Direct generation keeps reproducible builds, source-located diagnostics, resource allocation reports and future WASM builds entirely under our control.

The recommendation is limited to the backend output layer. It does not add language features, and it does not commit to a backend framework. M1 needs only logic, message, directory and volume output for AGI 2.

## Scope and criteria

The issue asks for a comparison of three approaches:

1. Generate conventional AGI logic source and compile it with an existing compiler.
2. Reuse an existing compiler library.
3. Generate bytecode and resources directly.

The criteria come from the issue, [AGENTS.md](../../AGENTS.md) and [DESIGN.md](../DESIGN.md):

- AGI 2 as the baseline, with AGI 3 later.
- Reproducible builds.
- Source-located diagnostics.
- Testability.
- Dependencies compatible with MIT distribution.
- WASM portability, without making WASM a requirement.
- Stock interpreter compatibility, not just ScummVM compatibility.

## What the backend must write

An AGI game is a set of data files that a separate interpreter loads. The interpreter is not part of `qvc`'s output.

| File | AGI 2 | AGI 3 | Contents |
| --- | --- | --- | --- |
| Directories | `LOGDIR`, `PICDIR`, `VIEWDIR`, `SNDDIR` | One `<ID>DIR` file with an 8-byte header of four little-endian offsets, followed by the four directories in the order logic, picture, view, sound | 3-byte entries: 4-bit volume number, 20-bit offset, big-endian. `FF FF FF` marks a missing resource. At most 256 entries per type. |
| Volumes | `VOL.0` to `VOL.15` | `<ID>VOL.0` to `<ID>VOL.15` | Resources, each with a header starting `12 34`. AGI 2: volume byte and little-endian length (5 bytes). AGI 3: volume byte, uncompressed length and stored length (7 bytes). The top bit of the volume byte marks a picture-compressed resource, and stock interpreters then always apply picture decompression. For other resources, equal lengths mean the resource is stored uncompressed and different lengths mean LZW. An uncompressed picture must therefore not set the flag (see [Experiment](#experiment)). |
| Logic | Uncompressed; messages XOR-encrypted with `Avis Durgan` | LZW-compressed with unencrypted messages, or uncompressed with encrypted messages | A little-endian code length, bytecode, then a message section. |
| Vocabulary | `WORDS.TOK` | Same | 26 big-endian letter offsets, then prefix-compressed words with characters XORed with `0x7F` and a big-endian group number for each word. |
| Inventory | `OBJECT` | Same | Name offsets and starting rooms, XOR-encrypted with `Avis Durgan`. |
| Pictures, views, sounds | Vector picture commands, cel bitmaps, PC speaker sound | Pictures use a nibble-packed compression; other resources use LZW | Authored with existing editors for now (DESIGN.md, "Graphics and spatial interaction"). |

Logic bytecode is a flat stream. Action commands are a 1-byte opcode followed by fixed-size arguments. `0xFF` opens and closes an `if` condition list, followed by a 2-byte little-endian forward jump. `0xFE` is an unconditional relative jump (used for `else` and `goto`). `0xFD` negates the next test and `0xFC` brackets an OR group. Opcode `0x00` returns. The interpreter's command table, including argument counts and types, comes from the interpreter release (`AGIDATA.OVL` in DOS releases). That is why the target interpreter version matters even for "AGI 2".

I checked the details above against three sources: the AGI Specifications, Agikit's resource writer, and NAGI's resource loader. One detail the specification pages leave unclear: message offsets in a logic resource are relative to the byte after the message count, and entry 0 of the offset table is the end-of-text pointer. Encryption covers only the text, and restarts the key at the first message. The experiment encodes this and ScummVM decodes it correctly.

## Existing tools

| Tool | Language | License | Logic compiler | AGI 2 / AGI 3 output | Status | As a Questive dependency |
| --- | --- | --- | --- | --- | --- | --- |
| [Agikit](https://github.com/nbudin/agikit) | TypeScript (Node.js) | `@agikit/cli` declares MIT. `@agikit/core`, which holds the compiler, declares no license, and the repository has no `LICENSE` file. | Its own `.agilogic` syntax, not yet compatible with WinAGI projects. | Builds logic, picture, view, sound, `WORDS.TOK`, `OBJECT`; AGI 2 and AGI 3 including LZW and picture compression. | Last commit August 2022 (0.8.x). Per its changelog, only the compression code has tests. | Needs Node.js. License of the core package must be clarified before reuse. |
| [WinAGI GDS](https://github.com/AGKorson/WinAGI-GDS) | C# (.NET 8); earlier VB6 | GPL-3.0-or-later (C# version); the [wiki](https://wiki.sierrahelp.com/index.php/WinAGI) lists GPL-2 for the VB6 line. | Two compilers (Sierra syntax and the community "fan" syntax), about 9,400 lines combined. | Full game editor. | Active; 3.0.1 released November 2026. | GPL rules out linking into MIT `qvc`. A separate-process build step would require .NET and is Windows-focused. |
| [QT AGI Studio](https://github.com/Deledrius/agistudio) | C++ (Qt 6) | GPL-2.0 | AGI Studio syntax. | Full game editor. | Maintained fork; 1.4.00. | GPL, GUI application. Whether the compiler can run separately was not verified. |
| [NAGI](https://github.com/sonneveld/nagi) | C (SDL2) | X11 (MIT-style) | None; it is an interpreter. | Reads AGI 2 and AGI 3. | Last commit May 2022. | Not a compiler. Its X11-licensed loader code is a useful reference for format details. |
| [ScummVM AGI engine](https://github.com/scummvm/scummvm/tree/master/engines/agi) | C++ | GPL-3.0-or-later | None; it is an interpreter. | Reads AGI 2 and AGI 3. | Active. | Test target only. Do not copy code. |
| Rust projects ([RAGI](https://github.com/SavourySnaX/RAGI), [agi-pic-viewer](https://github.com/felstead/agi-pic-viewer)) | Rust | Not stated | None | Read-only (interpreter, picture viewer) | Small, inactive since 2022–2023. | No Rust crate for writing AGI resources was found. |
| [lanceewing/agi](https://github.com/lanceewing/agi) | Assembly/C | No license; recovered Sierra source | — | — | Historical | Reference for interpreter behavior only. Do not copy. |

Specifications: the [AGI Specifications](https://wiki.sierrahelp.com/index.php/AGI_Specs) (Lance Ewing, Peter Kelly and others, 1997–1998; also mirrored on the [ScummVM wiki](https://wiki.scummvm.org/index.php/AGI/Specifications)). No explicit license for the specification text was found. We can implement from the documented facts, but should not copy large passages into our documentation.

## Alternatives

### 1. Generate conventional logic source

`qvc` would lower Questive to AGI Studio, WinAGI or Agikit logic source, then call that tool to produce resources.

- **For:** The intermediate output is readable and familiar to AGI developers. The external compiler takes care of bytecode details.
- **Against:**
  - Every candidate compiler is GPL-licensed or has unclear license metadata. Running it as a separate process may avoid linking concerns, but users and CI would then need Node.js or .NET, and Windows for WinAGI in practice.
  - Diagnostics from the second compiler refer to generated code, not Questive source. `qvc` would need to avoid ever producing code that the second compiler rejects, which means reimplementing most of its checks anyway.
  - Logic syntaxes are not interchangeable between tools, and none is a stable, specified interface.
  - `qvc` still has to write or call something for `WORDS.TOK`, `OBJECT`, packaging and AGI 3 compression, so the dependency does not remove the resource layer.
  - Reproducibility depends on another tool's version.
  - Running in WASM would require the external tool to run there too.

### 2. Reuse a compiler library

`qvc` would call an existing compiler's internal API.

- **For:** Saves writing an assembler and LZW compressor.
- **Against:**
  - There is no Rust library. Agikit's `@agikit/core` would require embedding a JavaScript runtime. WinAGI's compiler is C#, GPL, and coupled to its editor.
  - Of the candidates, only Agikit could be MIT-compatible, and its core package's license is not stated.
  - The parts that could be reused (the assembler, XOR encryption and LZW) are a small fraction of the work. The hard parts of `qvc`, such as allocation, lowering and diagnostics, are Questive-specific and gain nothing from these libraries.

A Rust port of selected Agikit or NAGI algorithms is possible, with attribution, once the licenses are confirmed. It is not needed for M1.

### 3. Generate bytecode and resources directly (recommended)

`qvc` lowers to an in-memory list of AGI logic instructions and resolved jumps, assembles them, and writes directories, volumes, `WORDS.TOK` and `OBJECT` itself.

- **For:**
  - No runtime or build-time dependencies. MIT licensing stays simple.
  - Diagnostics, limit checks and allocation reports are reported against Questive source positions, because `qvc` controls every step.
  - Output is a pure function of the input. With fixed resource ordering and no timestamps, builds are byte-for-byte reproducible. The experiment's output is already identical across runs.
  - Testing is straightforward: golden byte tests for each encoder, round-trip tests through an in-tree decoder, and smoke tests in ScummVM.
  - The AGI 3 differences (combined directory, 7-byte headers, LZW, picture compression) are self-contained additions to the same writer.
  - Pure Rust with byte-buffer output compiles to `wasm32` without changes. Only the CLI's file input and output depend on the platform.
- **Against:**
  - We own correctness for every encoding. This is mitigated by the specifications, by cross-checking with independent decoders (ScummVM, NAGI, Agikit's extractor), and by testing on stock interpreters.
  - Without an intermediate source language there is no readable intermediate output for debugging. A debug listing of the generated instructions would cover this. That is a tooling feature, not a language feature; whether and when to add it is a separate decision.
  - AGI 3 LZW and picture compression must be written and tested. The experiment shows both are small (about 80 and 20 lines) and work on a stock interpreter. AGI 3 is post-MVP.

## Experiment

[`agi-backend/hello_agi.rs`](agi-backend/hello_agi.rs) is a standalone, dependency-free Rust program. It is not production code and is not part of a Cargo workspace. It writes the equivalent of:

```text
if (!isset(f200)) { set(f200); print("Hello, World!"); }
return();
```

as logic 0, with an empty picture 0, an empty vocabulary and a one-entry `OBJECT` file. It can produce either AGI 2 (`LOGDIR` … `VOL.0`) or AGI 3 (`<ID>DIR`, `<ID>VOL.0`, game ID `QV` unless another is given). With `--lzw`, AGI 3 logic 0 is stored LZW-compressed, with unencrypted messages as AGI 3 requires. To exercise every code width and table reset, "Hello, World!" is then message 200, after 199 deterministic filler messages that are never printed. Only the last message is displayed, so it appears correctly only if the whole stream decodes correctly.

With `--pic`, logic 0 also loads, draws and shows a 54-byte test picture: a red box filled yellow, two diagonal lines, a light red fill outside the box, and lines drawn with visual drawing off and in black. It changes the visual or priority colour seven times, so compressed colour nibbles shift the alignment of later bytes back and forth. With `--pic-compress` (AGI 3 only), the picture is stored with AGI 3 picture compression: the colour after each `F0` or `F2` command is stored as a single nibble, and all other bytes keep 8 bits.

```sh
rustc --edition 2024 -O docs/research/agi-backend/hello_agi.rs -o hello_agi
./hello_agi v2 out/v2
./hello_agi v3 out/v3
./hello_agi v3 out/gr GR   # game ID expected by the Gold Rush! interpreter
./hello_agi v3 out/lzw GR --lzw
./hello_agi v3 out/picraw GR --pic
./hello_agi v3 out/piccmp GR --pic --pic-compress
./hello_agi v3 out/quit GR --quit   # exit to DOS after the message
```

With `--quit`, logic 0 calls `quit(1)` after the message, so dismissing it exits to DOS. This is convenient for hardware testing.

Results, on Linux under Xvfb:

- **Stock interpreter:** Sierra's original DOS interpreter, version 2.936 (the one shipped with the GOG release of Space Quest II, dated January 5, 1989), runs the AGI 2 game under DOSBox-X 2026.01.02 and displays the "Hello, World!" message box. The test directory contained only the interpreter files (`SIERRA.COM`, `AGI`, `AGIDATA.OVL`, the `*_GRAF.OVL` and `*_OBJS.OVL` overlays and `HGC_FONT`) plus the generated data files. No Space Quest II game data was used, and none of these files are committed.
- **Stock AGI 3 interpreter:** Sierra's original interpreter version 3.002.149, with its `LOADER v3.0` (`GR.COM`) from the Steam release of Gold Rush!, runs the AGI 3 game generated with game ID `GR` and displays the same message box. As before, only the interpreter files (`GR.COM`, `AGI`, `AGIDATA.OVL` and the `*_GRAF.OVL` overlays) were copied next to the generated data.
- **LZW on a stock AGI 3 interpreter:** with `--lzw`, the 8,590-byte logic resource compresses to 7,233 bytes. The stream uses 9-, 10- and 11-bit codes and resets the table three times after the initial reset. Interpreter 3.002.149 decompresses it and displays "Hello, World!", and so does ScummVM. As a negative control, flipping one byte in the middle of the compressed data makes the stock interpreter stop with "Disk error.", so a passing run does mean the stream decoded correctly. A separate decoder, transcribed from NAGI's `lzw_decompress`, also reproduces the original resource byte for byte.
- **Picture compression on a stock AGI 3 interpreter:** the 54-byte test picture compresses to 51 bytes. Interpreter 3.002.149 renders it pixel-identically to the same picture stored uncompressed, and also when combined with LZW-compressed logic. A separate decoder, transcribed from NAGI's `pic_decompress`, reproduces the original picture byte for byte. ScummVM also renders the compressed and uncompressed pictures identically. As a negative control, changing one nibble inside the first line command produces a visibly different picture: the red box and the light red fill are missing.
- **The picture flag always means picture compression.** The first uncompressed control set the picture flag with equal lengths, which the specification pages suggest means "stored uncompressed". Interpreter 3.002.149 then showed neither the picture nor the message. NAGI's loader explains why: it calls picture decompression for every flagged resource and checks sizes only for unflagged ones. Agikit avoids the problem because it always picture-compresses AGI 3 pictures. The earlier AGI 3 builds of the experiment also flagged their uncompressed empty picture. That worked only because a lone `FF` decodes the same either way. The experiment now sets the flag only on compressed pictures, and the plain and LZW builds were retested on 3.002.149 with screenshots identical to before.
- **Quitting:** with `--quit`, pressing Enter at the message returns to the DOS prompt on both stock interpreters (2.936 with the AGI 2 game, and 3.002.149 with LZW and picture compression). Before the keypress, the screens are identical to the builds without `--quit`. Both interpreters accept `quit` with one argument.
- **AGI 3 game IDs are built into stock interpreters.** With the `QV` output and the loader renamed to `QV.COM`, interpreter 3.002.149 reports "Can't find logdir": it found no `QVDIR` and fell back to looking for AGI 2 directory files. The executable `AGI` contains the string `GR` (at offset 0x60D7), so a stock AGI 3 interpreter loads only data files that use its own game's prefix.
- **Real hardware (80286):** the user ran three test folders on an 80286 PC with VGA (a machine named Julian), each with the original interpreter files copied next to the generated data:
  - AGI 2 with interpreter 2.936: shows "Hello, World!" in the usual message box (black text, red and white border).
  - AGI 3 with interpreter 3.002.149, LZW-compressed logic, empty picture: same result. This build predates the picture-flag fix; as under emulation, a lone `FF` decodes the same either way.
  - AGI 3 with interpreter 3.002.149, LZW-compressed logic and the picture-compressed test picture: the same message box over the picture. The user saw an orange background, which is how AGI light red (colour 12, the colour of the outside fill) can look on a real VGA monitor, plus the yellow rectangle crossed by the blue and green diagonals.

  Timing was not measured, and none of these builds used `--quit`.
- **ScummVM 2026.1.0:** ScummVM's game detection identifies the AGI 2 output as "Fanmade AGI game (Unknown v2 Game/DOS)" and the AGI 3 output as "Fanmade AGI game (Unknown v3 Game/DOS)". Both run and display the message box. ScummVM emulates Sierra AGI v2.917 for the AGI 2 game by default.
- Two runs of the generator produce byte-identical output.
- The AGI 2 game is 111 bytes across seven files.

Limitations:

- One stock interpreter version was tested for each of AGI 2 (2.936) and AGI 3 (3.002.149), under DOSBox-X and on one 80286 PC with VGA. Slower XT-class hardware has not been tried.
- LZW and picture compression were each exercised with one resource. The test picture uses only line, fill and colour commands, not pen or plot commands.
- The LZW encoder follows the decoder's timing for code width changes, and resets the table before it reaches the decoder's 2,048-entry limit. Sierra's own compressor may choose different reset points; that does not matter as long as stock decoders accept the stream.
- The minimal `WORDS.TOK` and `OBJECT` files, the empty view and sound directories, and the single-picture directory were accepted by both stock interpreters and by ScummVM. Other interpreter versions may be stricter.
- No views, sounds or input handling.

## Risks and open questions

These need answers during M1 or later. None of them change the recommendation.

- **Interpreter profiles.** Command availability and argument counts differ between interpreter releases. The backend needs one command table per supported interpreter profile, starting with a single late AGI 2 profile. DESIGN.md already leaves the exact version open. The candidate should be chosen from interpreter versions that can be tested legally on stock DOS.
- **Stock interpreter validation.** The experiment shows that a legally obtained interpreter (here, 2.936 from a GOG release) can be run headless in DOSBox-X with only its interpreter files copied next to generated data. This needs to become a repeatable procedure, for local or self-hosted CI. Public CI must not commit or download the interpreter. The same procedure worked for AGI 3 interpreter 3.002.149 from a Steam release of Gold Rush!. Interpreter 2.936 is a natural first candidate for the AGI 2 profile, because it is the version we have already tested.
- **Minimum game file set.** Interpreters 2.936 and 3.002.149 accepted the experiment's minimal file set. Confirm this for any other interpreter version we support, and as games add views, sounds and inventory.
- **AGI 3 game IDs.** Because stock AGI 3 interpreters have a game ID built in, an AGI 3 target needs to choose an ID to match the interpreter it will ship with, or document how users obtain a matching interpreter. Patching interpreter binaries is out of scope here and would raise its own redistribution questions. This is post-MVP, but it affects how the AGI 3 target profile is specified.
- **Volume layout.** Floppy-sized volumes and resource placement matter for real hardware distribution, not for M1.
- **Reference licensing.** The experiment's LZW encoder was written from the specification and from the behavior of NAGI's X11-licensed decoder, without Agikit's code, so clarifying the `@agikit/core` license is no longer needed for LZW. The picture compressor was written the same way, from the specification and NAGI's decoder. Do not copy GPL code from ScummVM, WinAGI or AGI Studio.
- **Oracle tooling in CI.** ScummVM headless smoke tests (the `--detect` check, plus screen capture under Xvfb as in the experiment) are practical on Linux. Running the experiment needed only ScummVM's Debian package and three library packages, extracted without root.

## Proposed next steps

After review and acceptance:

1. Record the decision in DESIGN.md under "Compiler architecture", replacing "No dependency or backend implementation is selected yet", and keep this document as the rationale.
2. In M1, implement a small `qvc` backend module covering AGI 2 logic assembly (with resolved jumps), message encoding, directories and volumes, plus golden-byte tests. Do not move the experiment code into the compiler as is.
3. Track as separate issues: interpreter profile selection, stock interpreter test procedure, ScummVM smoke tests in CI, and AGI 3 picture compression and LZW production code (post-MVP).

## References

- AGI Specifications, Chapter 5 (resource formats): <https://wiki.sierrahelp.com/index.php/AGI_Specifications:_Chapter_5_-_Resource_Formats>
- AGI Specifications, Chapter 6 (logic resources): <https://wiki.sierrahelp.com/index.php/AGI_Specifications:_Chapter_6_-_Logic_Resources>
- AGI DIR file: <https://wiki.sierrahelp.com/index.php/AGI_DIR_File>
- VOL file: <https://wiki.sierrahelp.com/index.php/VOL_File_(AGI)>
- Agikit, resource and logic writers: `packages/core/src/Build/WriteResources.ts`, `packages/core/src/Scripting/WriteLogic.ts`, `packages/core/src/Build/BuildWordsTok.ts`, `packages/core/src/Build/BuildObjectList.ts` at <https://github.com/nbudin/agikit>
- NAGI, logic loading and message decryption: `src/logic/logic_base.c`, `src/decrypt.c` at <https://github.com/sonneveld/nagi>
- WinAGI GDS: <https://github.com/AGKorson/WinAGI-GDS>
- QT AGI Studio: <https://github.com/Deledrius/agistudio>, <https://sourceforge.net/projects/agistudio/>
- ScummVM AGI engine: <https://github.com/scummvm/scummvm/tree/master/engines/agi>
