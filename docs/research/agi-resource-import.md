# AGI picture and view import investigation

Status: accepted for M2 (#23). The decision is recorded in [DESIGN.md](../DESIGN.md#picture-and-view-resources); this document is its rationale and the detailed import contract, kept as written at acceptance apart from this status line. Verification on interpreter 2.936 and with real editor exports is still pending, as described below.

## Summary

**Recommendation: import pictures and views as raw AGI resource payloads, exactly the bytes a resource occupies in a `VOL` file after its 5-byte (AGI 2) or 7-byte (AGI 3) header, uncompressed.** Package them unchanged, after validating them strictly against what Sierra's interpreter needs, not only what ScummVM tolerates.

The reasons:

- **It is the common interchange format.** WinAGI (`.agp`, `.agv`), AGI Studio for Windows and Qt AGI Studio (`PICTURE.005`, `picture.005`, `VIEW.005`) and both versions of PICEDIT all write this format, and all of them decompress AGI 3 data before writing. WinAGI's documentation calls its files equivalent to AGI Studio's. Users of any of these editors can produce input for `qvc` without converting anything.
- **No editor is required.** The format belongs to AGI, not to a tool, so the contract names no editor, and `qvc` does not need a third-party library or compiler to read it. This follows the backend decision in [DESIGN.md](../DESIGN.md#agi-backend-decision).
- **Passing bytes through keeps builds deterministic** and keeps the author's file authoritative. `qvc` never needs to re-encode a picture or view, so it cannot introduce encoding bugs of its own, like the ones found in one editor below.
- **Validation is still needed.** Editors differ in how carefully they write views, and ScummVM is more lenient than Sierra's interpreter. In particular, Sierra's interpreter flips mirrored cels in place, so their encoded data must leave room for the flipped version, and ScummVM never checks this.

Formats that do not match, and that `qvc` should reject with specific diagnostics rather than guess at: AGDS files with their `VOL` header still attached, nibble-packed AGI 3 pictures, Agikit's JSON pictures, and AGI256 views. Reading resources directly out of a game's `VOL` files is also left out; authors export them first.

## Scope and criteria

The M2 milestone (#23) asks to "verify the exact native resource export formats of existing AGI editors before settling the import contract; do not require a particular editor or external compiler". Pictures must keep their priority and control information, and views their loops and animation cels.

Criteria, from #23, [AGENTS.md](../../AGENTS.md) and [DESIGN.md](../DESIGN.md):

- Stock interpreter compatibility, with Sierra's 2.936 as the baseline target and ScummVM as a second check.
- No required editor, compiler or library; dependencies compatible with MIT distribution.
- Deterministic builds and source-located diagnostics for missing, malformed or unsupported resources.
- Questive manages symbolic references and packaging; it does not need an integrated graphics editor ([DESIGN.md](../DESIGN.md#graphics-and-spatial-interaction)).

## Method

Every claim about an editor was checked against its source code where source exists, and against its bundled documentation or sample files otherwise. The sources were read, not built or run. Most of these tools are GPL-licensed or have no licence; no code was copied. Each section names the version examined, and [References](#references) lists where each one came from. The main claims were spot-checked a second time against the source.

## Editors

### WinAGI GDS

Version 3.0.1 (C#, November 2026, the current release) and version 1.1.22 (VB6, the only older source available) behave the same on every point below. No source was found for the 2.x releases.

- **Format.** Pictures export as `.agp` and views as `.agv`. Export writes the resource's in-memory data and nothing else (`AGIResource.cs` 836–841). Loading strips the `VOL` header and decompresses AGI 3 pictures and LZW data (`AGIResource.cs` 679–749), so an exported file is always the raw, uncompressed payload. The help calls these files "equivalent to PICTURE.001 … VIEW.001 … files in AGI Studio".
- **Pictures** are never re-encoded on save. Opening a picture in the editor appends a missing `FF` end marker and cuts anything after the first `FF`; these fixes become permanent if the user saves.
- **Views** are passed through unchanged unless edited, or unless loading produced a warning, in which case WinAGI rebuilds them: bytes 0–1 become `01 01`, offsets are recomputed, cel data is re-encoded with runs of at most 15 pixels, and the view description is written after the cel data. Mirrored cels are padded with `00` bytes so the flipped cel fits (`ResourceFunctions.cs` 1121–1126).
- **Extras** such as a background tracing image, IDs and descriptions are stored in the project's `.wag` file, never in the exported files.
- **Import** reads a whole file as the payload with no header detection and almost no validation.
- **Projects.** A WinAGI game keeps its resources only in the standard `DIR` and `VOL` files. Copies in the project's `src` directory are written by Auto Export (on by default), Export All or backups, and can be missing or out of date.
- Licence GPL-3.0-or-later (3.x) and GPL-2.0-or-later (1.x). Windows only. Maintained at <https://github.com/AGKorson/WinAGI-GDS>.

### AGI Studio (Windows) and Qt AGI Studio

The original Delphi AGI Studio (version 1.37, 2002) and Qt AGI Studio (the maintained fork at commit `c9beb81f`, July 2025) share their view code, which was ported from one to the other.

- **Format.** *Extract* writes the payload with nothing added (Qt `resources.cpp` 389; Delphi `VolMan2.pas` 219). The 1.31 help says: "The 5 byte or 7 byte resource header used in the VOL files is not saved... In version 3 games, the resource is uncompressed before saving to disk." Default names are `PICTURE.005` (Windows, configurable) and `picture.005` (Qt).
- **Pictures.** Loading keeps bytes up to the first `FF`; saving writes them back and appends `FF`. Nothing is optimised.
- **Views** are rebuilt on every save from the view editor, as in WinAGI: `01 01` header bytes, re-encoded cel data, the description at the end, the lower-numbered loop of a mirrored pair as the source, no mirroring for loops 8 and above, and padding for mirrored cels (Qt `view.cpp` 249–375). Only *Extract* gives byte-for-byte output.
- **Import** reads the whole file as the payload. The resource type is guessed from the file name.
- Licence GPL-2.0-or-later. The Windows version is frozen and Windows only. Qt AGI Studio runs on Linux, macOS and Windows and is maintained at <https://github.com/Deledrius/agistudio>.

### PICEDIT

- **DOS PICEDIT 1.2** (Lance Ewing, 1997) saves and loads only files named `PICTURE.` plus a number. A saved picture is the command bytes followed by `FF`; loading reads up to the first `FF`. Background tracing images are never saved. The archive includes no licence.
- **Java PICEDIT** (2013, unmaintained, no licence) writes the same format under any file name, but reparses on load: it drops unpaired coordinates and exits on an unknown command, so loading and saving can change bytes.

### Agikit

Agikit (version 0.8.x, August 2022, now dormant) is a project-based toolkit rather than an editor that exports files.

- **Views** are stored as `src/view/N.agiview`, the raw payload, and passed through unchanged when it builds.
- **Pictures** are stored as `src/pic/N.agipic` in JSON since 0.8.0 (`{"commands":[{"type":"SetPictureColor","colorNumber":6}, …]}`) and re-encoded when it builds. Projects from before 0.8.0 have raw `.agipic` files.
- **Its view editor writes bad views.** Reading `BuildView.ts`: runs of 16 or more pixels of one colour are written with the length truncated to 4 bits, so such cels are corrupt, and mirrored cels get no padding for in-place flipping.
- **Licence.** The repository has no LICENSE file. The CLI and editor packages declare MIT, but `@agikit/core`, which holds all the format code, declares no licence. Agikit is a format reference only.

### AGDS and AGI256

- **AGDS**, a Russian DOS suite from about 1990, has no available source. Its documentation and every sample file show that its picture and view files keep the 5-byte `VOL` header: `12 34`, volume, little-endian length, where the length plus 5 equals the file size.
- **AGI256 views**, from Brian Provinciano's AGI256 View Editor, start with `0F F0`, have no mirroring and store cel data unencoded. They need a modified interpreter and are not standard AGI.

## Comparison

| Tool | Picture file | View file | Header | Compressed | Rewrites on save |
| --- | --- | --- | --- | --- | --- |
| WinAGI 1.x, 3.x | `.agp` | `.agv` | none | never | views when edited or repaired |
| AGI Studio, Qt AGI Studio | `PICTURE.NNN` | `VIEW.NNN` | none | never | views from the view editor; *Extract* is exact |
| PICEDIT (DOS) | `PICTURE.N` | — | none | never | no |
| PICEDIT (Java) | any name | — | none | never | reparses pictures |
| Agikit 0.8+ | JSON `.agipic` | `.agiview` | none | never | re-encodes pictures; its view editor re-encodes views |
| AGDS | `PIC.SAV`, `PICTURE.NNN` | `VIEW.SAV`, `VIEW.NNN` | 5-byte `VOL` header | not seen | unknown |

Every tool except AGDS and Agikit's JSON pictures writes the same thing. File names and extensions vary, so `qvc` should not infer anything from them: the source declaration says whether a file is a picture or a view, and resource numbers are allocated by `qvc`, not taken from file names.

## The formats

AGI 2 and AGI 3 use the same picture and view formats once AGI 3 compression is undone. These are summaries; [the AGI specifications](http://www.agidev.com/articles/agispec/) and ScummVM's `engines/agi/picture.cpp` and `view.cpp` have the details.

### Pictures

A picture is a stream of drawing commands for two screens at once: the visual screen and the priority screen. Priority values 0–3 are not depth bands but control lines: 0 blocks movement, 1 blocks conditionally, 2 is a trigger (setting flag 3 for ego) and 3 is water. So priority and control information is part of the same command stream, and importing the stream unchanged keeps both.

Commands are bytes `F0`–`FA`; every argument byte is below `F0`; `FF` ends the picture. Coordinates are at most 159 for x and 167 for y. AGI 3 games may store pictures nibble-packed: the colour argument of `F0` and `F2` is stored as 4 bits, and the rest of the stream is shifted half a byte until the next colour realigns it. None of the editors above writes this form to a file.

ScummVM accepts a missing `FF`, skips unknown commands and stray bytes, and drops or clamps coordinates out of range. Sierra's behaviour on such data is undocumented, so `qvc` should not rely on any of it.

### Views

A view has a header (two bytes Sierra's source names step size and cycle time, which AGI 2 ignores; a loop count; the offset of an optional description; a table of loop offsets), then loops, each a cel count and a table of cel offsets relative to the loop. Each cel has a width, a height and a byte holding its transparent colour (bits 0–3), a source loop number (bits 4–6) and a mirror flag (bit 7), followed by run-length-encoded rows. A run byte is a colour and a length of 1–15 pixels; `00` ends each row, and a trailing transparent run may be left out. The description is NUL-terminated text with `0A` line breaks.

**Mirroring.** Two loop table entries can point to the same loop data; one of the two loops is then drawn flipped. Sierra's interpreter does not keep a separate flipped copy. It flips the cel data in place and rewrites the source loop number, so **the flipped encoding must fit in the bytes the cel already occupies**. The AGI specifications observed this on interpreter 2.917; editors that know about it (WinAGI, both AGI Studios) pad mirrored cels with `00` bytes, and Agikit does not. Sierra's recovered source for an older interpreter also builds the flipped cel in a 2,048-byte buffer and uses only 2 bits for the source loop number, where ScummVM reads 3. ScummVM decodes mirrored cels into separate bitmaps, so it never shows the problem.

## Proposed import contract

To be confirmed while settling the resource syntax (step 2 of #23):

1. **Input** is a file holding a raw, uncompressed AGI picture or view payload. The file's name and extension carry no meaning. The source declaration states the resource kind.
2. **Packaging** copies the bytes unchanged into a `VOL` file, behind the 5-byte AGI 2 header, with a resource number allocated by `qvc`. `qvc` does not repair, convert, re-encode or optimise resources. If an editor produces a non-compliant resource, the author may repair or convert it outside `qvc` (for example, by adding sufficient mirrored-cel padding and adjusting affected offsets), then submit the corrected native payload to the compiler. The corrected file must pass the same validation as any other input and is packaged unchanged. External repair utilities are not a compiler dependency or an M2 deliverable.
3. **Pictures are validated strictly:** only commands `F0`–`FA` and `FF`; correct argument counts and ranges (colours 0–15, pen settings with only the defined bits); every coordinate within 159 × 167, including the end points of relative lines; and an `FF` end marker. Bytes after the first `FF` are an error for M2. Reject missing terminators, invalid commands, truncated arguments and trailing data rather than silently repairing, trimming or re-encoding the payload. If actual editor exports demonstrate a legitimate need for trailing bytes, revisit this restriction explicitly; accepted resources must still be packaged byte-for-byte.
4. **Views are validated structurally:**

   - **Basic structure.** Every offset in range; at least one loop, and at least one cel per loop; cel sizes from 1 × 1 to 160 × 168; every row decoding to at most the cel width and ending in `00`; no zero-length runs; and, if present, an in-range, NUL-terminated description.
   - **Descriptions.** Imported descriptions already contain target-native bytes, not Questive Unicode string literals. M2 validates description structure only (offset, non-overlap and NUL termination); accepts native extended characters, percent signs and control bytes without text-specific warnings or errors; and preserves the bytes unchanged. M2 does not generate `show.obj` or other operations that display view descriptions. This is not a guarantee that arbitrary description bytes are safe to display. Establish target-specific text safety before supporting such operations (see the open questions below and #9).
   - **Mirror references.** For mirrored loops, check that the source loop exists and both loop table entries point to the same data.
   - **Storage boundaries and aliasing.** Validate the header, loop tables, cel headers and description as distinct occupied structures, allowing intentional same-kind aliasing at identical offsets but rejecting incompatible overlaps or pointers into another structure. Collect their distinct start offsets before decoding cel data. Each distinct cel's storage interval runs from its header offset (inclusive) to the next distinct structure start (exclusive), or the end of the resource if none follows. The three-byte cel header and every encoded row must fit within this interval; only the bytes after the header are available for encoded rows and padding. A shared cel offset does not introduce a new boundary. Do not count neighboring structure bytes as padding.
   - **Flip model.** For mirrored cels, compute the actual encoded byte counts written by the recovered Sierra flip routine (`CMOBJSBR.ASM`) as a provisional behavioral model, including its handling of transparency, runs and row terminators, rather than using an optimal RLE re-encoding.
   - **Termination and computational limits.** Model successive flips in both directions, including changes to the stored representation, and require every resulting write to fit in the available storage. Track previously encountered states, including the stored cel encoding and source-loop/orientation metadata (and any other state relevant to subsequent flips). Stop successfully once a complete relevant state repeats, provided every intervening write has passed validation; deterministic subsequent flips then repeat the already checked cycle. Do not assume that two flips restore the original encoding. Enforce a finite, conservative simulation budget (both per cel and across the resource), with documented limits and bounded state tracking; if the budget is exhausted before a repeat establishes safety, reject the resource with a source-located diagnostic explaining that mirror safety could not be established within the validation limit. Never continue flipping indefinitely or accept an unverified cycle.
   - **Regression tests.** Include regression tests for a repeating state, a representation that changes after a round trip, an unsafe intermediate write, and budget exhaustion.
   - **Interpreter verification and provisional limits.** Implement the checks independently in Rust; validate the model against 2.936 before relaxing it. Provisionally enforce the older interpreter's 2,048-byte temporary buffer limit on the encoded data used for flipping and reject mirrored cels requiring a source loop number above 3 until the 2.936 behavior is established.
5. **Specific diagnostics, not guesses,** for known mismatched formats: a leading `12 34` with a matching length (a file with its `VOL` header still attached, as AGDS writes), a picture that parses only as nibble-packed AGI 3 data, a file that looks like JSON (Agikit 0.8+), and a view starting `0F F0` (AGI256). First validate the payload as the declared native resource type. Only if validation fails, try to identify a known alternative format with sufficient confidence, using structural evidence as well as signatures where possible. A signature alone must never override successful native validation; ambiguous input retains the original structural error. Diagnostics for identified alternatives explain how to obtain a raw export.
6. **Size limits** that come from the format (resource length, loop and cel counts) are errors. Practical interpreter memory limits remain #15.

These are format checks for the AGI 2 target. Like the existing `%` check, they belong to the target, not to Questive's language semantics.

## Not proposed

- **Reading resources from a game's `VOL` files**, such as a WinAGI project or an original game. That needs AGI 3 decompression and a way to name resources inside another game, and authors can export what they need with WinAGI or AGI Studio. It could be added later without changing the contract.
- **Unpacking AGI 3 pictures or converting Agikit JSON.** Both are mechanical, but no M2 need has appeared for either; a diagnostic is enough for now.
- **Stripping AGDS headers automatically.** A matching header and length are useful diagnostic evidence after native validation fails, but a view could match such a signature by coincidence. AGDS is rare, and a diagnostic rather than automatic stripping keeps the input format single.
- **Importing images**, such as PNG backgrounds or cel bitmaps. Qt AGI Studio can already convert images into pictures and cels. #121 later accepted building views from directories of PNG frames, one per cel (see [Views from directories of PNG frames](../DESIGN.md#views-from-directories-of-png-frames)); native files remain the only input for pictures.

## Risks and open questions

These need Sierra's interpreter 2.936, under DOSBox-X and on hardware, and are best tested in the steps that first need them (ego's view in step 4):

- **Mirroring on 2.936 — interim restrictions:** require sufficient storage according to the recovered flip routine, conservatively enforce the 2,048-byte buffer bound from the older source, and reject source loop numbers above 3. In-place storage requirements were observed on 2.917; the bit width, buffer bound and exact flip behavior remain provisional for 2.936.
- **Mirroring on 2.936 — tests needed:** test an asymmetric cel with omitted trailing transparency whose flipped encoding needs more bytes, shared loop offsets and repeated switches between orientations. Keep tutorial mirror pairs within loops 0–3. Check whether native exports from Qt AGI Studio or WinAGI meet the storage requirements and package accepted exports byte-for-byte. If editor padding and the provisional Sierra flip model disagree, investigate the discrepancy: verified 2.936 behavior is authoritative, and until verified the conservative Sierra model takes precedence over an editor's padding calculation. Do not weaken validation merely to accommodate an editor export. Record any incompatibility and, if needed, repair the resource externally before importing it. Confirm correct rendering and absence of observable corruption on 2.936, including physical DOS hardware; use ScummVM as a comparison, not as proof of safety. Investigate source-loop bit width and buffer limits using interpreter analysis or carefully controlled tests before relaxing the restrictions. Keep deliberately malformed or insufficiently padded fixtures in compiler rejection tests rather than running them on physical hardware.
- **Pen commands on 2.936:** the specifications say Space Quest II is the only AGI 2 game using `F9` and `FA`, and that older interpreters "most likely" lack them. The Space Quest II picture bundled with PICEDIT as a sample (`PICTURE.16`) uses `F9` once and `FA` 22 times, and 2.936 is the interpreter shipped with the GOG release of Space Quest II. That is strong evidence that 2.936 supports them, but not a test: the sample's game version is unknown.
- **Malformed data on 2.936:** how Sierra handles `FB`–`FE`, coordinates out of range or a missing `FF` is undocumented. The strict checks avoid depending on it.
- **View descriptions (deferred until display support):** before generating `show.obj` or any other operation that displays descriptions, establish how 2.936 reads and displays native description bytes, including whether it passes them through the logic-message formatter or another formatting path. Determine necessary target-specific restrictions independently of Questive source strings. M2 accepts structurally valid descriptions unchanged because it does not generate such display operations; this does not establish their rendering safety.
- **WinAGI 2.x** behaviour is inferred from versions 1.1.22 and 3.0.1, which agree.

## Practical editor-export verification

The source inspection establishes a proposed import contract, not an end-to-end test of editor interoperability. During M2, create and export at least one original picture and one original view with a supported editor, preferably Qt AGI Studio on Linux. Use these as redistributable cumulative tutorial assets where practical. Record the editor version, export steps, asset provenance and licensing, and verify that compliant exported payloads compile without modification and are packaged byte-for-byte. If an export needs external repair, record the original validation failure, the repair procedure and the corrected asset's provenance, and verify the corrected payload is packaged unchanged. Exercise picture priority/control information and view animation (including mirroring where applicable) on Sierra 2.936 and ScummVM, with the final M2 tutorial also verified on physical DOS hardware as required by #23. Include reproducible authoring instructions in the relevant tutorial chapters. No particular editor becomes a compiler dependency, and no proprietary Sierra assets are redistributed. These are planned checks, not results of the present research.

## References

Editors, as examined:

- WinAGI GDS 3.0.1: <https://github.com/AGKorson/WinAGI-GDS>, tag `v3.0.1`, commit `69e41ec12b4205de5093173c438571f99ca7858f`.
- WinAGI 1.1.22 source: `http://www.winagi.com/files/WinAGI%20Source%201_1_22.zip`, Wayback Machine snapshot `20111007001401`.
- Qt AGI Studio: <https://github.com/Deledrius/agistudio>, commit `c9beb81f`.
- AGI Studio 1.37 source: <https://agiwiki.sierrahelp.com/images/1/1c/AGI_Studio_137_SRC.zip>; 1.31 binary and help: <https://ifarchive.org/if-archive/programming/agi/agistudio.zip>.
- DOS PICEDIT 1.2 with source: <https://agiwiki.sierrahelp.com/images/2/27/PicEdit-1.2_wSRC.zip>; Java PICEDIT: <https://github.com/lanceewing/picedit>, commit `a177d750`.
- Agikit: <https://github.com/nbudin/agikit>, `main` at `3c30e576367c781e92adc1bf34c23d082a194724`.
- AGDS: <https://ifarchive.org/if-archive/programming/agi/agds.zip>.
- AGI256 View Editor 1.10: Wayback Machine copy of sierrahelp's `AGI256_View_Editor_(VEAGI256).zip`.

Formats:

- The AGI Specifications (Peter Kelly, Lance Ewing, Claudio Matsuoka and others): <http://www.agidev.com/articles/agispec/>, sections 5 (resources), 7 (pictures) and 8 (views).
- ScummVM AGI engine: <https://github.com/scummvm/scummvm>, commit `e7a57281a0fce13a800a5d95b24d26b8e703d82e`, `engines/agi/picture.cpp`, `view.cpp`, `loader_v2.cpp`, `loader_v3.cpp`, `checks.cpp`.
- Sierra AGI interpreter source recovered from Space Quest II and King's Quest III disks (an interpreter older than 2.936): <https://github.com/lanceewing/agi>, commit `3762f8a6aa99453c834ece98c2d905d26f15d26f`, `VIEW.H` and `CMOBJSBR.ASM`.
