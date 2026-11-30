# Questive

Questive is a planned object-oriented programming language and toolchain for parser-driven graphical adventure games, inspired by Inform 6 and Sierra's classic adventure interpreters.

The goal is to describe rooms, objects, characters, grammar and interactions at a high level while compiling to resources usable by original interpreters on vintage hardware.

## Project status

Questive is in the design phase. No compiler or playable release exists yet.

- Compiler: `qvc`, implemented in Rust.
- Source files: `.qv`.
- Initial target: AGI 2.
- Planned targets: AGI 3 and additional compatible platforms.
- Longer-term possibility: parser-based SCI, beginning with SCI0.

Point-and-click authoring is outside the project's scope.

See [the design document](docs/DESIGN.md) for goals, architectural principles and the initial roadmap. The language syntax and command-line interface are not yet stable.

A future website is planned at `questive.wdlabs.com`.
