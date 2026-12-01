//! `qvc`, the Questive compiler.
//!
//! The compiler is not implemented yet. This executable only reports its
//! version and usage.

use anyhow::bail;

const USAGE: &str = "\
Usage: qvc [OPTIONS]

The Questive compiler. Compilation is not implemented yet.

Options:
  -h, --help     Print help
  -V, --version  Print version
";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "-V" || arg == "--version" => {
            println!("qvc {}", env!("CARGO_PKG_VERSION"));
        }
        [arg] if arg == "-h" || arg == "--help" => print!("{USAGE}"),
        [] => bail!("no input given; compilation is not implemented yet\n\n{USAGE}"),
        _ => bail!("unrecognized arguments: {}\n\n{USAGE}", args.join(" ")),
    }
    Ok(())
}
