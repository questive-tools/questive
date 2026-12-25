# The Questive compiler for web pages

This builds the compiler as WebAssembly, so that a web page can compile a game without a server. It is the same compiler as `qvc`, and gives the same game files and diagnostics; only the reading of files is different, as a project is held in memory.

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked -p questive-web --profile web --target wasm32-unknown-unknown
```

That makes `target/wasm32-unknown-unknown/web/questive_web.wasm`. [`qvc.js`](qvc.js) is a JavaScript module which runs it, and says how to use it. The two change together, so use the ones from the same commit.

It only compiles. Something else has to play the game, such as [wasm-agi-player](https://github.com/questive-tools/wasm-agi-player).

It has code from some of the crates in [THIRD-PARTY-NOTICES.txt](../THIRD-PARTY-NOTICES.txt), so publish that and [LICENSE](../LICENSE) with it.

## Testing

```sh
cargo test -p questive-web
cargo build --locked
node web/test.mjs target/debug/qvc target/wasm32-unknown-unknown/web/questive_web.wasm
```

The last compares it with `qvc`, for every tutorial game and example, and needs Node.js 22 or later.
