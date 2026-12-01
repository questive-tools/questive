# Questive agent guidelines

## Development workflow

- All changes must be submitted through pull requests. Do not commit directly to `main`.
- Prefer small, focused pull requests composed of small, focused commits.
- Each pull request should address a clearly defined task.
- Each commit should represent a single logical change and, wherever practical, leave the project buildable and tests passing.
- Avoid mixing unrelated refactoring, formatting changes, and feature development.
- Reference the relevant tracking issues in pull requests.
- Milestones are tracking units, not individual pull request boundaries.

## Language design

- Follow [docs/DESIGN.md](docs/DESIGN.md).
- Respect the current language feature freeze.
- Do not introduce new language features without explicit approval.
- Raise unresolved design questions rather than silently establishing new language semantics.
- Avoid speculative abstractions, particularly for future interpreter backends.

## Rust conventions

- Use Rust 2024 and Cargo.
- Follow the conventions established by [uperl/rust-template](https://github.com/uperl/rust-template).
- Reuse the existing `uperl` CI and release workflows.
- Run `cargo fmt`, `cargo clippy`, and `cargo test` before submitting changes.
- Provide source-located compiler diagnostics.
- Questive is MIT-licensed. Dependencies must have compatible licenses.

## Testing and documentation

- Include automated tests for new functionality and relevant error conditions.
- Accompany implemented language features with small, runnable tutorial examples.
- Keep existing tutorial examples working.
- Update relevant documentation as part of the implementation.
- Preserve compatibility with stock target interpreters; successful execution in ScummVM alone is not sufficient to establish compatibility.

## Scope

Implement the current task, not the entire milestone. Record unrelated improvements and deferred work as separate issues.
