//! Gives the compiler the same stack in a web page as `qvc` gives it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("wasm") {
        println!(
            "cargo:rustc-link-arg-cdylib=-zstack-size={}",
            32 * 1024 * 1024
        );
    }
}
