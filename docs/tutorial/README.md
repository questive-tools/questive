# Questive tutorial

Each chapter is a small, complete game that you can compile and play, introducing a few language features at a time. The tutorial teaches by example; [the design document](../DESIGN.md) describes the language in more detail.

| Chapter | Features | Targets |
|---|---|---|
| [1. Hello, World!](01-hello-world/README.md) | `ego` and its starting `location`, rooms, `on enter`, `print`, `quit`, comments | AGI 2 |

## Before you start

You need the `qvc` compiler. Build it from this repository:

```sh
cargo build --release
```

This puts the compiler at `target/release/qvc`. The chapters assume `qvc` is on your `PATH`.

To play a compiled game you need an AGI interpreter: either [ScummVM](https://www.scummvm.org/), or Sierra's original DOS interpreter, for example under [DOSBox-X](https://dosbox-x.com/). Questive does not include Sierra's interpreter. Its files come from an AGI game you own, and must not be redistributed.

Every chapter is compiled by `cargo test`, so the examples keep working as the compiler changes.
