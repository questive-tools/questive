use std::path::PathBuf;
use std::process::{Command, Output};

const HELLO: &str = "\
object ego {
    location = hello;
}

room hello {
    on enter {
        print(\"Hello, World!\");
        quit();
    }
}
";

fn qvc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qvc"))
        .args(args)
        .output()
        .expect("run qvc")
}

/// Writes a source file into a per-test directory and returns its path.
fn source(test: &str, name: &str, contents: &[u8]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn version() {
    for flag in ["--version", "-V"] {
        let out = qvc(&[flag]);
        assert!(out.status.success());
        let expected = format!("qvc {}\n", env!("CARGO_PKG_VERSION"));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    }
}

#[test]
fn help() {
    let out = qvc(&["--help"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Usage: qvc [OPTIONS] <INPUT>"), "{stdout}");
    assert!(stdout.contains("--check"), "{stdout}");
}

#[test]
fn input_is_required() {
    let out = qvc(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("<INPUT>"));
}

#[test]
fn check_accepts_hello_world() {
    let path = source("check_accepts_hello_world", "hello.qv", HELLO.as_bytes());
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());
}

#[test]
fn check_accepts_bom_and_crlf() {
    let text = format!("\u{FEFF}{}", HELLO.replace('\n', "\r\n"));
    let path = source("check_accepts_bom_and_crlf", "hello.qv", text.as_bytes());
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn code_generation_is_not_implemented_yet() {
    let path = source("code_generation", "hello.qv", HELLO.as_bytes());
    let out = qvc(&[path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("error: code generation is not implemented yet"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn missing_file() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("does-not-exist.qv");
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).starts_with("error: cannot read `"));
}

/// Checks a source file in a directory named after the test, so the file
/// name in diagnostics is just `game.qv`.
fn check_errors(test: &str, contents: &[u8]) -> String {
    let path = source(test, "game.qv", contents);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    stderr(&out)
}

#[test]
fn syntax_error_is_source_located() {
    let text = HELLO.replace("quit();", "quit()");
    assert_eq!(
        check_errors("syntax_error", text.as_bytes()),
        "\
error: expected `;`, found `}`
 --> game.qv:9:5
  |
9 |     }
  |     ^
"
    );
}

#[test]
fn multiple_semantic_errors_are_reported() {
    let text = "\
object ego {
    location = hallway;
}

room hall {
    on enter {
        prnt(\"Hello\");
        quit(\"now\");
    }
}
";
    assert_eq!(
        check_errors("semantic_errors", text.as_bytes()),
        "\
error: cannot find room `hallway`
 --> game.qv:2:16
  |
2 |     location = hallway;
  |                ^^^^^^^
  = note: the game starts in the room named by `ego`'s `location` property

error: cannot find function `prnt`
 --> game.qv:7:9
  |
7 |         prnt(\"Hello\");
  |         ^^^^
  = note: the available functions are `print` and `quit`

error: `quit` takes 0 arguments but 1 was given
 --> game.qv:8:9
  |
8 |         quit(\"now\");
  |         ^^^^^^^^^^^
"
    );
}

#[test]
fn lexical_errors_are_source_located() {
    let text = "room r {\n    on enter { print(\"a\\n\"); }\n}\n";
    assert_eq!(
        check_errors("backslash", text.as_bytes()),
        "\
error: backslash in string literal
 --> game.qv:2:24
  |
2 |     on enter { print(\"a\\n\"); }
  |                        ^ reserved for future escape syntax
"
    );
}

#[test]
fn invalid_utf8_is_source_located() {
    assert_eq!(
        check_errors("invalid_utf8", b"// caf\xC3\xA9\n// \xFF\n"),
        "\
error: source is not valid UTF-8
 --> game.qv:2:4
  |
2 | //\x20
  |    ^ invalid byte sequence starts here
"
    );
}

#[test]
fn columns_count_characters_not_bytes() {
    let text = "room r { on enter { print(\"café\"); } } $\n";
    let stderr = check_errors("columns", text.as_bytes());
    // `$` is byte 41 but character 40 on its line.
    assert!(stderr.contains(" --> game.qv:1:40\n"), "{stderr}");
}

#[test]
fn control_characters_are_escaped_in_diagnostics() {
    // Terminal control sequences in a string literal on the erroneous line.
    let text = "room r { on enter { print(\"\u{1b}[2J\u{1b}]0;title\u{7}\"); $ } }\n";
    let stderr = check_errors("control_characters", text.as_bytes());
    assert!(!stderr.contains(['\u{1b}', '\u{7}']), "{stderr:?}");
    assert_eq!(
        stderr,
        "\
error: unexpected character `$`
 --> game.qv:1:46
  |
1 | room r { on enter { print(\"<U+001B>[2J<U+001B>]0;title<U+0007>\"); $ } }
  |                                                                   ^
  = note: variables are not supported yet
"
    );
}
