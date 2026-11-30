# Questive design

Status: initial design; not a frozen language specification.

## Purpose

Questive is an object-oriented language and toolchain for creating parser-driven graphical adventure games for classic interpreters. It takes inspiration from Inform 6's world model and standard library, and Sierra's AGI and SCI games.

Authors should describe a world of interacting objects rather than manually allocating interpreter variables, flags, and resource numbers or repeatedly implementing common adventure mechanics.

The motivating games are Uncle Fatty (originally implemented in Inform 6 for the Z-machine) and Arizona Fish Story. Questive is an independent, reusable toolchain, not a game-specific framework.

## Project identity

- Language and project: Questive
- Compiler: `qvc`
- Source extension: `.qv`
- Implementation: Rust
- Repository: `questive-tools/questive`
- Future website: `questive.wdlabs.com`

The website is not a prerequisite for compiler development. Manifest naming and CLI syntax remain provisional.

## Goals

- Declarative rooms, objects, actors, properties, classes, and relationships.
- Reusable standard-library behavior, with game-specific overrides.
- Text grammar and object-aware action dispatch.
- First-class graphics, animation, movement, and spatial interaction.
- Stock interpreter compatibility, including original DOS interpreters and real vintage hardware.
- Compile-time resolution and optimization wherever practical.
- Symbolic resource and runtime-state allocation, with useful diagnostics.
- Command-line-first, reproducible builds on modern development systems.
- Engine-independent language concepts where sensible, with explicit target capabilities and low-level escape hatches.

## Scope and non-goals

The MVP targets AGI 2 and demonstrates a small playable adventure on an original interpreter. AGI 3 and additional platform profiles follow. SCI0 is a possible longer-term backend, explicitly outside the MVP.

The project focuses on typed commands as the primary means of interacting with the world. Mouse or joystick movement, menus, and other auxiliary input are compatible with this goal. Point-and-click adventure authoring is out of scope.

Questive is not a universal adventure engine, a replacement interpreter, or an attempt to guarantee source compatibility between AGI and SCI. It does not aim to implement the entire Inform parser on AGI or automatically translate Inform 6 games.

## Source conventions

Questive uses a single variable sigil: `# Questive design

Status: initial design; not a frozen language specification.

## Purpose

Questive is an object-oriented language and toolchain for creating parser-driven graphical adventure games for classic interpreters. It takes inspiration from Inform 6's world model and standard library, and Sierra's AGI and SCI games.

Authors should describe a world of interacting objects rather than manually allocating interpreter variables, flags, and resource numbers or repeatedly implementing common adventure mechanics.

The motivating games are Uncle Fatty (originally implemented in Inform 6 for the Z-machine) and Arizona Fish Story. Questive is an independent, reusable toolchain, not a game-specific framework.

## Project identity

- Language and project: Questive
- Compiler: `qvc`
- Source extension: `.qv`
- Implementation: Rust
- Repository: `questive-tools/questive`
- Future website: `questive.wdlabs.com`

The website is not a prerequisite for compiler development. Manifest naming and CLI syntax remain provisional.

## Goals

- Declarative rooms, objects, actors, properties, classes, and relationships.
- Reusable standard-library behavior, with game-specific overrides.
- Text grammar and object-aware action dispatch.
- First-class graphics, animation, movement, and spatial interaction.
- Stock interpreter compatibility, including original DOS interpreters and real vintage hardware.
- Compile-time resolution and optimization wherever practical.
- Symbolic resource and runtime-state allocation, with useful diagnostics.
- Command-line-first, reproducible builds on modern development systems.
- Engine-independent language concepts where sensible, with explicit target capabilities and low-level escape hatches.

## Scope and non-goals

The MVP targets AGI 2 and demonstrates a small playable adventure on an original interpreter. AGI 3 and additional platform profiles follow. SCI0 is a possible longer-term backend, explicitly outside the MVP.

The project focuses on typed commands as the primary means of interacting with the world. Mouse or joystick movement, menus, and other auxiliary input are compatible with this goal. Point-and-click adventure authoring is out of scope.

Questive is not a universal adventure engine, a replacement interpreter, or an attempt to guarantee source compatibility between AGI and SCI. It does not aim to implement the entire Inform parser on AGI or automatically translate Inform 6 games.

. Local variables, global variables, and parameters all use it, regardless of type, scope, lifetime, or target storage representation. No other sigils are assigned to variable categories. In particular, Boolean variables do not have a special flag sigil, and future collections should retain the same sigil when indexed. Named world objects, properties, methods, functions, types, constants, and resource identifiers are not sigil-prefixed.

Source uses four spaces for indentation, not tabs. Whitespace and line breaks are not syntactically significant outside constructs such as literals and line comments. Braces delimit blocks; statements that require terminators use explicit semicolons. There is no automatic semicolon insertion.

Naming conventions:

- Variables and parameters: `$snake_case`.
- Named objects, rooms, properties, functions, methods, actions, and resources: `snake_case`.
- Classes and types: `PascalCase`.
- Named constants: `SCREAMING_SNAKE_CASE`.

For example (declaration and type syntax remain illustrative):

```text
var $score: int = 0;

method award_points($points: int) {
    $score += $points;
}
```

A future formatter should implement these conventions. Whether stylistic deviations are diagnosed by the compiler or a separate formatter/linter remains open.

## The player object

The canonical name of the player-controlled actor is `ego`, following Sierra terminology. It is a named world object, not a variable, so it has no sigil. Game authors should be able to customize its properties and behavior. On AGI, its graphical representation maps to animated object 0; that mapping belongs to the backend rather than the language's object identity model.

```text
object ego : Player {
    location = lakeside;
    view = "ego.view";
    position = (80, 140);
}
```

The exact declaration mechanism, including whether `ego` is a predefined library symbol or a reserved identifier, remains open. A standard-library `Player` class derived from `Actor` is the proposed model.

## Language and world model

The language should support logical object identity independent of interpreter resource IDs. Rooms are locations; objects may belong to rooms, actors, or containers. Classes supply reusable properties and behavior. Actions can be overridden while retaining access to default behavior.

Logical objects and graphical objects need not correspond one-to-one. A refrigerator can be part of a background picture, have a separate animation, and contain multiple portable objects. A character can use several views while representing a single logical actor.

Illustrative syntax (not a commitment):

```text
object tackle_box : Container, Openable, Lockable {
    location = cabin;
    key = small_key;
    initially = closed, locked;
    description = "A battered metal tackle box.";
}

object fishing_hook : Portable {
    location = tackle_box;
}
```

Common behaviors should be provided by the standard library rather than hardcoded into every game. Possible library concepts include portable objects, containers, supporters, doors, locks, scenery, actors, food, wearable objects, and interaction regions. These are candidates, not all MVP requirements.

Mutable state, static properties, and derived properties should be distinguished. Static descriptions and relationships should not consume runtime variables unnecessarily.

## Parser and actions

Grammar declarations should describe verbs, synonyms, direct and indirect objects, and prepositions. The compiler and library should implement visibility, reachability, inventory requirements, and object-specific action dispatch within target limits.

Illustrative syntax:

```text
verb unlock {
    grammar "unlock <object> with <held_object>";
    dispatch $object.unlock($held_object);
}
```

AGI's vocabulary groups and said tests provide the initial implementation substrate. Its parser is less expressive than Inform 6's library parser. Advanced disambiguation, pronouns, multiple-object commands, and richer error handling require feasibility and performance investigation; they are not guaranteed MVP features.

Action processing should distinguish recognizing a command, resolving objects, checking preconditions, performing behavior, and providing a response. The precise lifecycle remains to be designed, including how grammar captures are bound to action parameters. The example assumes captures become variables.

## Graphics and spatial interaction

Rooms reference pictures; actors and animated scenery reference views. The author should be able to define positions, interaction regions, visibility, and proximity checks independently of parser grammar.

Graphics may initially be authored with existing AGI resource editors. Questive should manage symbolic references and packaging rather than require an integrated graphical editor.

Automatic walking to interaction points is a possible later feature. Coordinate spaces and animation semantics are target-dependent; AGI's dimensions are not universal language constraints.

## Compiler architecture

A proposed pipeline:

1. Parse source into an abstract syntax tree.
2. Resolve names, types, classes, properties, and grammar.
3. Construct a semantic representation of the world and actions.
4. Lower to target-specific operations.
5. Allocate runtime state and resources; optimize and validate limits.
6. Generate logic and package game resources.

The frontend should not represent logical objects as AGI inventory indices, or treat AGI variables and flags as fundamental language types. Grammar should not be represented solely as said tests. Target-specific intrinsics should be isolated from portable library interfaces.

Investigate existing AGI compilers and resource tools, including Agikit, before choosing a backend. Generating readable conventional AGI logic initially may make debugging easier. Direct bytecode generation is also an option. No dependency or backend implementation is selected yet.

Avoid speculative backend frameworks and universal runtime abstractions. Maintain clear boundaries, and refactor as actual requirements become known.

## AGI runtime constraints

AGI provides 256 eight-bit variables and 256 flags, with reserved slots, limited resource identifiers, constrained strings, and interpreter-dependent memory limits. The compiler must account for reserved resources and actual interpreter behavior.

Candidate techniques include flattening inheritance, eliminating unused library features, embedding constants, using native inventory state where appropriate, sharing scratch variables, and reusing nonpersistent room-local storage. Packing state may be useful only where supported efficiently. Persistent state must survive room transitions and behave correctly with save and restore.

Provide diagnostics and allocation reports for variables, flags, resources, generated logic size, and other measurable budgets. Do not silently truncate values or allocate conflicting resources. Validate interpreter heap and performance empirically rather than assuming emulator success proves hardware compatibility.

## Target profiles and distribution

A single portable AGI game source tree should ordinarily compile for AGI 2 and AGI 3 by selecting compiler flags. AGI 2 is the compatibility baseline; AGI 3 is a useful alternative for DOS distribution, including compressed resources. The core runtime limitations are largely shared.

Interpreter version and hardware platform are separate target dimensions. A platform may require particular resource formats, interpreter quirks, packaging, or restrictions. Support must be validated rather than inferred from a version label.

Illustrative CLI:

```sh
qvc --target agi2 uncle-fatty.qv
qvc --target agi3 uncle-fatty.qv
```

Exact version profiles, default interpreter versions, and platform selection syntax are open decisions. Late AGI 2 and AGI 3 DOS interpreters are natural starting candidates.

Build compatible game resources separately from interpreter binaries. Redistribution of original Sierra interpreters requires separate rights analysis; no redistribution permission is assumed. ScummVM is useful for testing and distribution where appropriate, but extensions must not silently enter stock-interpreter targets.

## Future SCI support

SCI0 is an attractive future target because its VM provides native objects, classes, properties, and methods, and its parser is richer than AGI's. Developers should be able to transfer their Questive knowledge to new SCI games.

SCI may require different libraries, graphics conventions, and language capabilities. An AGI game is not required to compile unchanged for SCI, and SCI should not be restricted to AGI's lowest common denominator.

Keep SCI out of the MVP. Design semantic abstractions independently of AGI's limitations where practical, but do not implement speculative SCI functionality. Later parser-based SCI targets may be evaluated; point-and-click support remains out of scope.

## MVP acceptance and roadmap

The initial proof of concept should contain two rooms, an animated player (`ego`), a portable key, a locked door, a container with an item, scenery, an NPC, and at least one proximity-dependent or multi-object puzzle. Basic default actions and overrides should be expressed in Questive without handwritten AGI logic for the demonstration.

Suggested development sequence:

1. Investigate existing AGI tools, specifications, interpreter profiles, and resource constraints.
2. Define a minimal language grammar and semantic model with tests.
3. Implement rooms, symbolic resources, object state, and AGI 2 output.
4. Implement portable objects, basic grammar, actions, classes, and reusable library behavior.
5. Add spatial interaction, animation, and the playable demonstration.
6. Verify output on a stock DOS interpreter, ScummVM, and real XT-class or 286 hardware; measure performance and state usage.
7. After the MVP, add AGI 3 packaging, additional platform profiles, richer library and parser features, and develop real games.
8. Investigate SCI0 once the AGI toolchain is established.

Automated tests should cover parsing, semantic errors, resource allocation, code generation, and deterministic builds. Hardware testing remains essential.

## Open decisions

- Exact syntax, type system, module system, inheritance rules, and action lifecycle.
- Backend dependencies and licensing.
- Interpreter versions and platform-specific compatibility profiles.
- Runtime allocation strategy and measured memory budgets.
- Resource import formats, project manifest, CLI, and testing interfaces.
- Project license and interpreter distribution arrangements.

These decisions should be made incrementally through implementation and review. The guiding question is whether a restriction belongs to Questive's language semantics or merely to its current target engine.
