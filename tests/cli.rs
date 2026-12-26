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
    assert!(stdout.contains("--output <DIR>"), "{stdout}");
    assert!(stdout.contains("-c, --check"), "{stdout}");
    assert!(stdout.contains("-f, --force"), "{stdout}");
    assert!(stdout.contains("-r, --run"), "{stdout}");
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

/// The files `qvc` writes for an AGI 2 game.
const AGI2_FILES: [&str; 7] = [
    "LOGDIR",
    "PICDIR",
    "VIEWDIR",
    "SNDDIR",
    "VOL.0",
    "WORDS.TOK",
    "OBJECT",
];

/// Compiles Hello World and compares the output with `tests/golden/hello`.
/// Run with `UPDATE_GOLDEN=1` to regenerate the golden files after an
/// intended change to the output.
#[test]
fn compiles_hello_world_to_agi2() {
    let path = source("compiles_hello_world", "hello.qv", HELLO.as_bytes());
    let out_dir = path.parent().unwrap().join("game");
    let _ = std::fs::remove_dir_all(&out_dir);
    let out = qvc(&[path.to_str().unwrap(), "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());

    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/hello");
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    if update {
        std::fs::create_dir_all(&golden).unwrap();
    }
    for name in AGI2_FILES {
        let actual = std::fs::read(out_dir.join(name)).unwrap();
        if update {
            std::fs::write(golden.join(name), &actual).unwrap();
        }
        let expected = std::fs::read(golden.join(name)).unwrap();
        assert_eq!(actual, expected, "{name} differs from tests/golden/hello");
    }
    let mut written: Vec<_> = std::fs::read_dir(&out_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    written.sort();
    let mut expected = AGI2_FILES.to_vec();
    expected.sort();
    assert_eq!(written, expected);
}

#[test]
fn check_writes_nothing() {
    for flag in ["--check", "-c"] {
        let test = format!("check_writes_nothing{flag}");
        let path = source(&test, "hello.qv", HELLO.as_bytes());
        let out = qvc(&[flag, path.to_str().unwrap()]);
        assert!(out.status.success(), "{flag}: {}", stderr(&out));
        let entries = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(entries, 1, "{flag}");
    }
}

#[test]
fn output_is_required_without_check() {
    let path = source("output_is_required", "hello.qv", HELLO.as_bytes());
    let out = qvc(&[path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--output <DIR>"), "{}", stderr(&out));
}

#[test]
fn check_and_output_conflict() {
    for flag in ["--check", "-c"] {
        let out = qvc(&[flag, "-o", "out", "hello.qv"]);
        assert_eq!(out.status.code(), Some(2), "{flag}");
        assert!(
            stderr(&out).contains("cannot be used with"),
            "{flag}: {}",
            stderr(&out)
        );
    }
}

#[test]
fn backend_errors_are_source_located() {
    let text = HELLO.replace("Hello, World!", "Héllo, World!");
    let path = source("backend_errors", "game.qv", text.as_bytes());
    let out_dir = path.parent().unwrap().join("game");
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: character U+00E9 cannot be used in a message
 --> game.qv:7:17
  |
7 |         print(\"Héllo, World!\");
  |                 ^
  = note: messages may only contain printable ASCII characters (U+0020 to U+007E) so far
"
    );
    assert!(!out_dir.exists());
    // `--check` reports backend errors too.
    assert_eq!(
        check_errors("backend_errors_check", text.as_bytes())
            .lines()
            .next(),
        Some("error: character U+00E9 cannot be used in a message")
    );
}

#[test]
fn object_handler_diagnostics_are_source_located() {
    let text = "object ego { location = r; }\n\
                picture p { file = \"p.agp\"; }\n\
                object rock { words = \"rock\"; location = r; on take {} }\n\
                object shell { name = \"a shell\"; words = \"shell\"; location = r;\n\
                \x20   on take { picture = p; } }\n\
                room r { picture = p; }\n";
    let path = source("object_handlers", "game.qv", text.as_bytes());
    std::fs::write(path.with_file_name("p.agp"), [0xF0, 1, 0xFF]).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
warning: object `rock` has no `name`, so its `on take` never runs
 --> game.qv:3:45
  |
3 | object rock { words = \"rock\"; location = r; on take {} }
  |                                             ^^^^^^^
  = note: only an object with a `name` can be taken and dropped

error: an object's handler for a command cannot change the picture on AGI
 --> game.qv:5:15
  |
5 |     on take { picture = p; } }
  |               ^^^^^^^^^^^
  = note: the interpreter records every picture change in a buffer of 50 entries until the player leaves the room, and stops the game when it is full; a command can be typed any number of times in one visit
  = note: this is a limit of the AGI backend, not of the language
"
    );
    assert!(!path.with_file_name("game").exists());
}

#[test]
fn variables_and_conditionals_compile() {
    let text = "\
var $visits = 0;

object ego { location = beach; }

room beach {
    on enter {
        $visits += 1;
        if $visits == 1 {
            print(\"Hello.\");
        }
    }
}
";
    let path = source("variables_compile", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game", "--force"])
        .output()
        .expect("run qvc");
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
    assert!(path.parent().unwrap().join("game/LOGDIR").exists());
}

#[test]
fn areas_compile() {
    let text = "\
var $trips = 0;

object ego { location = beach; }

area island {
    var $tide = 0;

    on enter {
        $trips += 1;
    }

    room beach {
        east = cove;
    }

    area caves {
        var $candle = 10;

        on exit {
            print(\"You blow out the candle.\");
        }

        room cove {
            west = beach;
            on enter {
                $candle -= 1;
            }
        }
    }
}
";
    let path = source("areas_compile", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game", "--force"])
        .output()
        .expect("run qvc");
    // `ego` has no view, so the exits are warned about.
    assert!(stderr(&out).starts_with("warning:"), "{}", stderr(&out));
    assert_eq!(out.status.code(), Some(0));
    assert!(path.parent().unwrap().join("game/LOGDIR").exists());
}

#[test]
fn programs_at_the_parser_limits_are_checked() {
    // 256 binary operators in an expression, and 64 levels of blocks,
    // including standalone blocks, parentheses and `!`, as the parser
    // allows, with errors at the bottom.
    let text = format!(
        "var $n = 1{sum};\n\
         object ego {{ location = r; }}\n\
         room r {{ on enter {{ {ifs}$n = {nots}true{parens};{braces} }} }}\n",
        sum = " + 1".repeat(256),
        ifs = "if $n == 1 { { ".repeat(15) + "if $n == 1 {",
        nots = "!(".repeat(16),
        parens = ")".repeat(16),
        braces = "}".repeat(31),
    );
    let errors = check_errors("parser_limits", text.as_bytes());
    assert!(
        errors.starts_with("error: expected an integer, found a boolean\n"),
        "{errors}"
    );
}

#[test]
fn known_values_are_checked() {
    let text = "\
let $none = 0;
var $score = 200 + 100;

object ego { location = beach; }

room beach {
    on enter {
        $score /= $none;
    }
}
";
    assert_eq!(
        check_errors("known_values", text.as_bytes()),
        "\
error: integer out of range for AGI
 --> game.qv:2:14
  |
2 | var $score = 200 + 100;
  |              ^^^^^^^^^ this works out to 300
  = note: AGI integers are from 0 to 255

error: division by zero
 --> game.qv:8:19
  |
8 |         $score /= $none;
  |                   ^^^^^ this is always 0
"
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
error: unknown escape `\\n` in string literal
 --> game.qv:2:24
  |
2 |     on enter { print(\"a\\n\"); }
  |                        ^^
  = note: a string literal can use `\\$` for a dollar sign and `\\\\` for a backslash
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
    let text = "room r { on enter { print(\"café\"); } } #\n";
    let stderr = check_errors("columns", text.as_bytes());
    // `#` is byte 41 but character 40 on its line.
    assert!(stderr.contains(" --> game.qv:1:40\n"), "{stderr}");
}

#[test]
fn control_characters_are_escaped_in_diagnostics() {
    // Terminal control sequences in a string literal on the erroneous line.
    let text = "room r { on enter { print(\"\u{1b}[2J\u{1b}]0;title\u{7}\"); # } }\n";
    let stderr = check_errors("control_characters", text.as_bytes());
    assert!(!stderr.contains(['\u{1b}', '\u{7}']), "{stderr:?}");
    assert_eq!(
        stderr,
        "\
error: unexpected character `#`
 --> game.qv:1:46
  |
1 | room r { on enter { print(\"<U+001B>[2J<U+001B>]0;title<U+0007>\"); # } }
  |                                                                   ^
"
    );
}

/// Fills a directory with files standing in for an existing game and its
/// interpreter, returning their names and contents.
fn existing_game(dir: &std::path::Path) -> Vec<(&'static str, &'static str)> {
    let files = vec![
        ("LOGDIR", "original logdir"),
        ("vol.0", "original volume"),
        ("SIERRA.COM", "interpreter"),
        ("AGI", "interpreter"),
    ];
    std::fs::create_dir_all(dir).unwrap();
    for (name, contents) in &files {
        std::fs::write(dir.join(name), contents).unwrap();
    }
    files
}

#[test]
fn existing_game_files_are_not_overwritten() {
    let path = source("no_overwrite", "hello.qv", HELLO.as_bytes());
    let game = path.parent().unwrap().join("game");
    let _ = std::fs::remove_dir_all(&game);
    let existing = existing_game(&game);

    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["hello.qv", "-o", "game"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "error: `game` already contains files that would be replaced: `LOGDIR`, `vol.0`\n  \
         = note: nothing was written; use `--force` to replace them \
         (other files in `game` are kept)\n"
    );
    // Every existing file is unchanged, and nothing was added.
    for (name, contents) in &existing {
        assert_eq!(std::fs::read_to_string(game.join(name)).unwrap(), *contents);
    }
    assert_eq!(std::fs::read_dir(&game).unwrap().count(), existing.len());
}

#[test]
fn force_replaces_game_files_and_keeps_others() {
    force_replaces("--force");
}

#[test]
fn short_force_replaces_game_files() {
    force_replaces("-f");
}

fn force_replaces(flag: &str) {
    let path = source(&format!("force{flag}"), "hello.qv", HELLO.as_bytes());
    let game = path.parent().unwrap().join("game");
    let _ = std::fs::remove_dir_all(&game);
    existing_game(&game);

    let out = qvc(&[path.to_str().unwrap(), "-o", game.to_str().unwrap(), flag]);
    assert!(out.status.success(), "{}", stderr(&out));
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/hello");
    for name in AGI2_FILES {
        assert_eq!(
            std::fs::read(game.join(name)).unwrap(),
            std::fs::read(golden.join(name)).unwrap(),
            "{name}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(game.join("SIERRA.COM")).unwrap(),
        "interpreter"
    );
    assert_eq!(
        std::fs::read_to_string(game.join("AGI")).unwrap(),
        "interpreter"
    );
    // `vol.0` was replaced by `VOL.0`, not left beside it.
    assert_eq!(
        std::fs::read_dir(&game).unwrap().count(),
        AGI2_FILES.len() + 2
    );
}

#[test]
fn force_conflicts_with_check() {
    let cases: [&[&str]; 3] = [&["--check", "--force"], &["-c", "-f"], &["-cf"]];
    for flags in cases {
        let args = [flags, &["hello.qv"]].concat();
        let out = qvc(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            stderr(&out).contains("cannot be used with"),
            "{args:?}: {}",
            stderr(&out)
        );
    }
}

#[test]
fn force_without_output_is_an_error() {
    for flag in ["--force", "-f"] {
        let out = qvc(&[flag, "hello.qv"]);
        assert_eq!(out.status.code(), Some(2), "{flag}");
        assert!(
            stderr(&out).contains("--output <DIR>"),
            "{flag}: {}",
            stderr(&out)
        );
    }
}

const BEACH: &str = "\
object ego {
    location = beach;
}

picture beach_picture {
    file = \"../art/beach.agp\";
}

room beach {
    picture = beach_picture;
}
";

/// A small valid picture: a blue line across the top.
const LINE: &[u8] = &[0xF0, 1, 0xF6, 0, 0, 159, 0, 0xFF];

/// Writes `BEACH`-style source to `game/game.qv` and `picture` to
/// `art/beach.agp` in a per-test directory, returning the source's path.
fn picture_game(test: &str, text: &str, picture: &[u8]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::write(dir.join("art/beach.agp"), picture).unwrap();
    source(&format!("{test}/game"), "game.qv", text.as_bytes())
}

#[test]
fn pictures_are_read_relative_to_the_source_file() {
    let path = picture_game("pictures_relative", BEACH, LINE);
    let out_dir = path.parent().unwrap().join("out");
    // Run from elsewhere: the path is relative to the source file, not to
    // the working directory.
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .args([path.to_str().unwrap(), "-o", out_dir.to_str().unwrap()])
        .output()
        .expect("run qvc");
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stderr.is_empty());

    // The picture is packaged unchanged as picture 0, after the two logics.
    let volume = std::fs::read(out_dir.join("VOL.0")).unwrap();
    let picdir = std::fs::read(out_dir.join("PICDIR")).unwrap();
    assert_eq!(picdir.len(), 3);
    let offset = (usize::from(picdir[0] & 0x0F) << 16)
        | (usize::from(picdir[1]) << 8)
        | usize::from(picdir[2]);
    assert_eq!(&volume[offset..offset + 5], &[0x12, 0x34, 0, 8, 0]);
    assert_eq!(&volume[offset + 5..], LINE);
}

#[test]
fn invalid_pictures_are_reported_at_their_path() {
    let path = picture_game("invalid_picture", BEACH, &[0xF0, 1, 0xF6, 160, 0, 0xFF]);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: `../art/beach.agp` is not a valid AGI picture
 --> game.qv:6:12
  |
6 |     file = \"../art/beach.agp\";
  |            ^^^^^^^^^^^^^^^^^^
  = note: at byte offset 3 (0x3): x coordinate 160 is out of range (0 to 159)
"
    );
}

#[test]
fn missing_pictures_are_reported_at_their_path() {
    let text = BEACH.replace("beach.agp", "missing.agp");
    let path = picture_game("missing_picture", &text, LINE);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    assert!(
        stderr.starts_with("error: cannot read `../art/missing.agp`\n --> game.qv:6:12\n"),
        "{stderr}"
    );
}

#[test]
fn unused_pictures_are_checked_with_a_warning() {
    let text = BEACH.replace("    picture = beach_picture;\n", "");
    let path = picture_game("unused_picture", &text, LINE);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("warning: picture `beach_picture` is never used\n"),
        "{}",
        stderr(&out)
    );

    // It is still validated.
    let path = picture_game("unused_invalid_picture", &text, &[0xF0, 1]);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("error: `../art/beach.agp` is not a valid AGI picture"));
}

const EGO_VIEW: &str = "\
object ego {
    location = beach;
    view = ego_view;
    x = 80;
    y = 140;
}

view ego_view {
    file = \"art/ego.agv\";
}

room beach {}
";

/// A small valid view: one loop with one 1 × 1 cel of colour 4.
const DOT: &[u8] = &[1, 1, 1, 0, 0, 7, 0, 1, 3, 0, 1, 1, 0, 0x41, 0];

/// Writes `text` to `game.qv` and `view` to `art/ego.agv` in a per-test
/// directory, returning the source's path.
fn view_game(test: &str, text: &str, view: &[u8]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::write(dir.join("art/ego.agv"), view).unwrap();
    source(test, "game.qv", text.as_bytes())
}

#[test]
fn ego_view_is_packaged_unchanged() {
    let path = view_game("ego_view", EGO_VIEW, DOT);
    let out_dir = path.parent().unwrap().join("out");
    let out = qvc(&[path.to_str().unwrap(), "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stderr.is_empty(), "{}", stderr(&out));

    // The view is view 0, after the logics.
    let volume = std::fs::read(out_dir.join("VOL.0")).unwrap();
    let viewdir = std::fs::read(out_dir.join("VIEWDIR")).unwrap();
    assert_eq!(viewdir.len(), 3);
    let offset = (usize::from(viewdir[0] & 0x0F) << 16)
        | (usize::from(viewdir[1]) << 8)
        | usize::from(viewdir[2]);
    assert_eq!(&volume[offset..offset + 5], &[0x12, 0x34, 0, 15, 0]);
    assert_eq!(&volume[offset + 5..], DOT);
}

#[test]
fn invalid_views_are_reported_at_their_path() {
    let mut view = DOT.to_vec();
    view[10] = 161;
    let path = view_game("invalid_view", EGO_VIEW, &view);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: `art/ego.agv` is not a valid AGI view
 --> game.qv:9:12
  |
9 |     file = \"art/ego.agv\";
  |            ^^^^^^^^^^^^^
  = note: at byte offset 10 (0xA): cel 0 of loop 0 is 161 pixels wide; cels are 1 to 160 pixels wide
"
    );
}

#[test]
fn ego_position_is_checked_against_its_view() {
    let text = EGO_VIEW.replace("y = 140;", "y = 20;");
    let path = view_game("ego_position", &text, DOT);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: `y` is out of range for AGI
 --> game.qv:5:9
  |
5 |     y = 20;
  |         ^^ must be from 37 to 167
  = note: on AGI, `y` is the row of `ego`'s bottom edge, and the screen is 168 pixels high
  = note: `ego` is first drawn with cel 0 of loop 0 of its view, which is 1 by 1 pixels
  = note: the interpreter moves `ego` below the horizon, which is at row 36 when a room starts
"
    );
}

#[test]
fn oversized_coordinates_are_out_of_range_without_a_view() {
    let text = "object ego {\n    location = r;\n    x = 18446744073709551616;\n    y = 0;\n}\n\nroom r {}\n";
    let path = source("oversized_coordinate", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["--check", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: `x` is out of range for AGI
 --> game.qv:3:9
  |
3 |     x = 18446744073709551616;
  |         ^^^^^^^^^^^^^^^^^^^^ must be from 0 to 159
  = note: on AGI, `x` is the column of `ego`'s left edge, and the screen is 160 pixels wide
"
    );
}

#[test]
fn east_exits_warn_when_ego_cannot_reach_the_right_edge() {
    // Loop 0 has a 1 × 1 cel and a 2 × 1 cel.
    let view = [
        1, 1, 1, 0, 0, 7, 0, //
        2, 5, 0, 10, 0, //
        1, 1, 0, 0x41, 0, //
        2, 1, 0, 0x42, 0,
    ];
    let text = EGO_VIEW.replace("room beach {}", "room beach {\n    east = beach;\n}");
    let path = view_game("east_exit_widths", &text, &view);
    let out_dir = path.parent().unwrap().join("out");
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", out_dir.to_str().unwrap()])
        .output()
        .expect("run qvc");
    // Warnings: the game is still compiled. The first is about walking
    // with cels of different widths anywhere.
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out_dir.join("VOL.0").is_file());
    let warnings = stderr(&out);
    let (walking, east) = warnings.split_once("\n\n").unwrap();
    assert!(walking.starts_with("warning: `ego` walks with cels of different widths"));
    assert_eq!(
        east,
        "\
warning: `ego` may be unable to walk off the right edge of the screen on AGI
  --> game.qv:13:5
   |
13 |     east = beach;
   |     ^^^^ so this exit may never be taken
  = note: the cels of loop 0 of `ego`'s view, which the interpreter shows as `ego` walks right, are from 1 to 2 pixels wide
  = note: when a wider cel would cross the right edge, the interpreter moves `ego` back instead; whether `ego` still reaches the edge depends on the order of the cels
  = note: give every cel of loop 0 the same width
  = note: this applies to every `east` exit in the game
"
    );

    // Cels of one width are fine.
    let path = view_game("east_exit_one_width", &text, DOT);
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stderr.is_empty(), "{}", stderr(&out));
    // Without an `east` exit, only the warning about walking is given.
    let text = text.replace("east = beach", "west = beach");
    let path = view_game("west_exit_widths", &text, &view);
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stderr(&out).contains("right edge"), "{}", stderr(&out));
    assert!(stderr(&out).starts_with("warning: `ego` walks with cels of different widths"));
}

/// A view of `loops`, each a list of cel widths, every cel one pixel high
/// and filled with colour 4.
fn view_of(loops: &[&[u8]]) -> Vec<u8> {
    let mut out = vec![1, 1, loops.len() as u8, 0, 0];
    out.resize(5 + 2 * loops.len(), 0);
    for (lp, widths) in loops.iter().enumerate() {
        let start = out.len();
        out[5 + 2 * lp..][..2].copy_from_slice(&(start as u16).to_le_bytes());
        out.push(widths.len() as u8);
        out.resize(start + 1 + 2 * widths.len(), 0);
        for (cel, &width) in widths.iter().enumerate() {
            let offset = (out.len() - start) as u16;
            out[start + 1 + 2 * cel..][..2].copy_from_slice(&offset.to_le_bytes());
            out.extend([width, 1, 0, 0x40 | width, 0]);
        }
    }
    out
}

#[test]
fn walking_loops_of_different_widths_warn() {
    let warning = |test: &str, view: &[u8]| -> String {
        let path = view_game(test, EGO_VIEW, view);
        let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
            .current_dir(path.parent().unwrap())
            .args(["--check", "game.qv"])
            .output()
            .expect("run qvc");
        assert!(out.status.success(), "{}", stderr(&out));
        stderr(&out)
    };
    // One loop: `ego` walks with loop 0 whatever its direction.
    assert_eq!(
        warning("walking_one_loop", &view_of(&[&[7, 7, 8]])),
        "\
warning: `ego` walks with cels of different widths, which can stop it near obstacles on AGI
 --> game.qv:3:12
  |
3 |     view = ego_view;
  |            ^^^^^^^^
  = note: the cels of loop 0, shown as `ego` walks, are from 7 to 8 pixels wide
  = note: the interpreter tests the whole width of `ego`'s bottom row against block lines and the screen edges, using the cel shown, so how close `ego` can come to an obstacle on its right changes as the cels cycle
  = note: give every cel of a walking loop the same width
"
    );
    // Four loops are all walking loops, each with its direction.
    let found = warning(
        "walking_four_loops",
        &view_of(&[&[7, 7], &[7, 6], &[7, 7], &[5, 7, 9]]),
    );
    let notes: Vec<_> = found
        .lines()
        .filter(|l| l.contains("the cels of loop"))
        .collect();
    assert_eq!(
        notes,
        [
            "  = note: the cels of loop 1, shown as `ego` walks left, are from 6 to 7 pixels wide",
            "  = note: the cels of loop 3, shown as `ego` walks up, are from 5 to 9 pixels wide",
        ]
    );
    // With three loops, the third is not a walking loop, and may hold an
    // animation of any size; nor are loops of different widths from each
    // other a problem.
    assert_eq!(
        warning("walking_three_loops", &view_of(&[&[7, 7], &[9], &[3, 12]])),
        ""
    );
    // With five or more loops, the first four are, as if it had four, and
    // the others may hold animations of any size.
    assert_eq!(
        warning(
            "walking_five_loops",
            &view_of(&[&[7], &[5, 5], &[6], &[7], &[1, 2]])
        ),
        ""
    );
    let found = warning(
        "walking_six_loops",
        &view_of(&[&[7], &[7], &[7, 8], &[7], &[1, 2], &[3, 9]]),
    );
    let notes: Vec<_> = found
        .lines()
        .filter(|l| l.contains("the cels of loop"))
        .collect();
    assert_eq!(
        notes,
        ["  = note: the cels of loop 2, shown as `ego` walks down, are from 7 to 8 pixels wide"]
    );
    let found = warning("walking_two_loops", &view_of(&[&[7, 8], &[7]]));
    assert!(found.contains("loop 0, shown as `ego` walks right, are from 7 to 8"));
}

#[test]
fn unused_views_are_checked_with_a_warning() {
    let text = EGO_VIEW.replace("    view = ego_view;\n", "");
    let path = view_game("unused_view", &text, DOT);
    let out_dir = path.parent().unwrap().join("out");
    let out = qvc(&[path.to_str().unwrap(), "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).starts_with("warning: view `ego_view` is never used\n"),
        "{}",
        stderr(&out)
    );
    // It is not packaged.
    assert!(std::fs::read(out_dir.join("VIEWDIR")).unwrap().is_empty());

    // It is still validated.
    let path = view_game("unused_invalid_view", &text, &DOT[..14]);
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("error: `art/ego.agv` is not a valid AGI view"));
}

/// Writes the files of a program into a fresh per-test directory and
/// returns the directory.
fn program(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    for (name, contents) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }
    dir
}

const WORLD: &str = "\
var $visits = 0;

room hello {
    on enter {
        $visits += 1;
        print(\"Visit $visits.\");
        quit();
    }
}
";

#[test]
fn imported_files_are_compiled() {
    let main = "use world::island;\n\nobject ego {\n    location = hello;\n}\n";
    let dir = program(
        "imported_files_are_compiled",
        &[("game/main.qv", main), ("game/world/island.qv", WORLD)],
    );
    // From another directory, so that paths are relative to the main file.
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(&dir)
        .args(["--check", "game/main.qv"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

#[test]
fn errors_in_imported_files_name_them() {
    let world = WORLD.replace("$visits += 1;", "$visits += true;");
    let main = "use world::island;\nobject ego { location = hello; }\n";
    let dir = program(
        "errors_in_imported_files_name_them",
        &[("main.qv", main), ("world/island.qv", &world)],
    );
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(!out.status.success());
    let shown = stderr(&out);
    assert!(shown.contains(" --> world/island.qv:5:20\n"), "{shown}");
}

#[test]
fn missing_imports_are_source_located() {
    let main = "use world::nowhere;\nobject ego { location = r; }\nroom r {}\n";
    let dir = program("missing_imports_are_source_located", &[("main.qv", main)]);
    let path = dir.join("main.qv");
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert!(!out.status.success());
    let shown = stderr(&out);
    assert!(
        shown.starts_with("error: cannot read `world/nowhere.qv`\n"),
        "{shown}"
    );
    assert!(shown.contains("main.qv:1:1\n"), "{shown}");
}

/// A file reached through a symbolic link and through its own path is
/// one file, loaded once.
#[cfg(unix)]
#[test]
fn symbolic_links_to_one_file_load_it_once() {
    let main = "use world::island;\nuse alias;\nobject ego { location = hello; }\n";
    let dir = program(
        "symbolic_links_to_one_file_load_it_once",
        &[("main.qv", main), ("world/island.qv", WORLD)],
    );
    std::os::unix::fs::symlink("world/island.qv", dir.join("alias.qv")).unwrap();
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));

    // Through a linked main file, imports are relative to the directory of
    // the file it links to.
    let dir = program(
        "symbolic_links_to_one_file_load_it_once_main",
        &[
            ("real/main.qv", main),
            ("real/world/island.qv", WORLD),
            ("real/alias.qv", WORLD),
        ],
    );
    std::fs::remove_file(dir.join("real/alias.qv")).unwrap();
    std::os::unix::fs::symlink("world/island.qv", dir.join("real/alias.qv")).unwrap();
    std::os::unix::fs::symlink("real/main.qv", dir.join("main.qv")).unwrap();
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn circular_imports_are_reported() {
    let dir = program(
        "circular_imports_are_reported",
        &[
            (
                "main.qv",
                "use a;\nobject ego { location = r; }\nroom r {}\n",
            ),
            ("a.qv", "use main;\n"),
        ],
    );
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(!out.status.success());
    let shown = stderr(&out);
    assert!(shown.starts_with("error: circular import of `"), "{shown}");
    assert!(shown.contains(" --> a.qv:1:1\n"), "{shown}");
}

const ISLAND: &str = "\
picture beach_picture {
    file = \"art/beach.agp\";
}

room beach {
    picture = beach_picture;
}
";

/// An invalid picture, where a path resolved from the wrong directory
/// would find it.
const DECOY: &[u8] = &[0xF0, 1, 0xF6, 160, 0, 0xFF];

#[test]
fn resources_are_read_relative_to_the_file_declaring_them() {
    let main = "use world::island;\nobject ego { location = beach; }\n";
    let dir = program(
        "resources_relative_to_their_file",
        &[("main.qv", main), ("world/island.qv", ISLAND)],
    );
    std::fs::create_dir_all(dir.join("art")).unwrap();
    std::fs::create_dir_all(dir.join("world/art")).unwrap();
    std::fs::write(dir.join("art/beach.agp"), DECOY).unwrap();
    std::fs::write(dir.join("world/art/beach.agp"), LINE).unwrap();
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

/// A source file reached through a symbolic link reads resources from the
/// directory of the file it links to.
#[cfg(unix)]
#[test]
fn linked_files_read_resources_relative_to_their_targets() {
    let main = "use links::island;\nobject ego { location = beach; }\n";
    let dir = program(
        "linked_files_read_resources_relative_to_their_targets",
        &[("main.qv", main), ("world/island.qv", ISLAND)],
    );
    std::fs::create_dir_all(dir.join("links/art")).unwrap();
    std::fs::create_dir_all(dir.join("world/art")).unwrap();
    std::fs::write(dir.join("links/art/beach.agp"), DECOY).unwrap();
    std::fs::write(dir.join("world/art/beach.agp"), LINE).unwrap();
    std::os::unix::fs::symlink("../world/island.qv", dir.join("links/island.qv")).unwrap();
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
}

const SHORE: &str = "\
area shore {
    var $tide = 1;

    room beach {
        east = cove;
    }
}
";

const SHORE_MORE: &str = "\
area shore {
    room beach {
        on enter {
            $tide += 1;
        }
    }

    room cove {
        west = beach;
    }
}
";

#[test]
fn declarations_are_reopened_across_files() {
    let main = "use world::shore;\nuse puzzles::tide;\nobject ego { location = beach; }\n";
    let dir = program(
        "declarations_are_reopened_across_files",
        &[
            ("main.qv", main),
            ("world/shore.qv", SHORE),
            ("puzzles/tide.qv", SHORE_MORE),
        ],
    );
    let out = qvc(&[
        dir.join("main.qv").to_str().unwrap(),
        "-o",
        dir.join("game").to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(dir.join("game/LOGDIR").exists());

    // In the other order, the reopening file cannot see `$tide`.
    let main = "use puzzles::tide;\nuse world::shore;\nobject ego { location = beach; }\n";
    std::fs::write(dir.join("main.qv"), main).unwrap();
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(!out.status.success());
    let shown = stderr(&out);
    assert!(
        shown.starts_with("error: cannot find variable `$tide`\n --> puzzles/tide.qv:4:13\n"),
        "{shown}"
    );
    assert!(shown.contains(" --> world/shore.qv:2:9\n"), "{shown}");
}

#[test]
fn misplaced_fragments_point_to_the_first_declaration() {
    let main = "use world::shore;\nobject ego { location = cove; }\nroom cove {}\n";
    let dir = program(
        "misplaced_fragments_point_to_the_first_declaration",
        &[
            ("main.qv", main),
            (
                "world/shore.qv",
                &SHORE.replace("east", "west").replace("beach", "cove"),
            ),
        ],
    );
    let out = qvc(&["--check", dir.join("main.qv").to_str().unwrap()]);
    assert!(!out.status.success());
    let shown = stderr(&out);
    assert!(
        shown.starts_with("error: room `cove` is reopened at the top level\n"),
        "{shown}"
    );
    assert!(shown.contains("main.qv:3:6\n"), "{shown}");
    assert!(
        shown.contains("note: first declared in area `shore` here\n --> world/shore.qv:4:10\n"),
        "{shown}"
    );
}

/// The shore, written with one declaration of each area, room and object.
const SHORE_SINGLE: &str = "\
var $tide = 1;
view dot { file = \"dot.agv\"; }
picture beach_picture { file = \"beach.agp\"; }
object ego { location = beach; view = dot; x = 70; y = 100; }
unmanaged object crab { view = dot; }
area shore {
    var $waves = 0;
    on enter { $waves += 1; }
    on exit { print(\"Leaving the shore.\"); }
    room beach {
        picture = beach_picture;
        east = cove;
        west = inn;
        on enter { crab.show(10, 120); print(\"Beach $waves\"); }
    }
    room cove {
        west = beach;
        on enter { print(\"Cove $tide\"); }
    }
}
room inn {
    east = beach;
    var $guests = 2;
    on enter { print(\"Inn $guests\"); }
}
";

/// The same shore, with its area, rooms and objects reopened in one file,
/// and `inn` declared between the area's fragments.
const SHORE_REOPENED: &str = "\
var $tide = 1;
view dot { file = \"dot.agv\"; }
picture beach_picture { file = \"beach.agp\"; }
object ego { location = beach; }
unmanaged object crab {}
area shore {
    var $waves = 0;
    room beach { picture = beach_picture; }
}
room inn {
    east = beach;
    var $guests = 2;
    on enter { print(\"Inn $guests\"); }
}
area shore {
    on enter { $waves += 1; }
    on exit { print(\"Leaving the shore.\"); }
    room beach {
        east = cove;
        west = inn;
        on enter { crab.show(10, 120); print(\"Beach $waves\"); }
    }
    room cove {
        west = beach;
        on enter { print(\"Cove $tide\"); }
    }
}
object ego { view = dot; x = 70; y = 100; }
object crab { view = dot; }
";

/// The reopened shore's main file, when it is split across files.
const SHORE_MAIN: &str = "\
var $tide = 1;
view dot { file = \"dot.agv\"; }
object ego { location = beach; }
unmanaged object crab {}
use world::shore;
room inn {
    east = beach;
    var $guests = 2;
    on enter { print(\"Inn $guests\"); }
}
use puzzles::cove;
object ego { view = dot; x = 70; y = 100; }
object crab { view = dot; }
";

/// The shore's first fragment, with its picture, whose file is beside it.
const SHORE_WORLD: &str = "\
picture beach_picture { file = \"beach.agp\"; }
area shore {
    var $waves = 0;
    room beach { picture = beach_picture; }
}
";

/// The shore's second fragment.
const SHORE_COVE: &str = "\
area shore {
    on enter { $waves += 1; }
    on exit { print(\"Leaving the shore.\"); }
    room beach {
        east = cove;
        west = inn;
        on enter { crab.show(10, 120); print(\"Beach $waves\"); }
    }
    room cove {
        west = beach;
        on enter { print(\"Cove $tide\"); }
    }
}
";

/// Compiles the game in `dir`, and returns its files' names and contents.
fn compiled(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let out_dir = dir.join("game");
    let out = qvc(&[
        dir.join("main.qv").to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(&out_dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read(entry.path()).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

#[test]
fn reopened_declarations_compile_like_single_ones() {
    let single = program("shore_single", &[("main.qv", SHORE_SINGLE)]);
    let reopened = program("shore_reopened", &[("main.qv", SHORE_REOPENED)]);
    // The reopened shore split across files, in the same effective order.
    let imported = program(
        "shore_imported",
        &[
            ("main.qv", SHORE_MAIN),
            ("world/shore.qv", SHORE_WORLD),
            ("puzzles/cove.qv", SHORE_COVE),
        ],
    );
    for (dir, picture) in [
        (&single, "beach.agp"),
        (&reopened, "beach.agp"),
        (&imported, "world/beach.agp"),
    ] {
        std::fs::write(dir.join(picture), LINE).unwrap();
        std::fs::write(dir.join("dot.agv"), DOT).unwrap();
    }
    let expected = compiled(&single);
    assert_eq!(compiled(&reopened), expected);
    assert_eq!(compiled(&imported), expected);
}

#[test]
fn shared_words_are_reported_across_files() {
    // Each object gets its words in a reopened declaration, in another file
    // than the other's.
    let main = "use world::shore;\nuse world::rocks;\nobject ego { location = r; }\nroom r {}\n";
    let shore = "object shell {\n    words = \"shell\";\n}\n\nobject stone {}\n";
    let rocks =
        "object shell {\n    name = \"a shell\";\n}\n\nobject stone {\n    words = \"Shell\";\n}\n";
    let dir = program(
        "shared_words_are_reported_across_files",
        &[
            ("main.qv", main),
            ("world/shore.qv", shore),
            ("world/rocks.qv", rocks),
        ],
    );
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(&dir)
        .args(["--check", "main.qv"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let shown = stderr(&out);
    assert!(
        shown.starts_with(
            "error: word `shell` already names object `shell`\n --> world/rocks.qv:6:13\n"
        ),
        "{shown}"
    );
    assert!(
        shown.contains("note: given to `shell` here\n --> world/shore.qv:2:13\n"),
        "{shown}"
    );
}

#[test]
fn verb_handler_diagnostics_are_source_located() {
    let text = "object ego { location = r; }\n\
                object box { words = \"box\"; location = r; }\n\
                object box { on open {} on open(key) {} on open {} on opne {} on inventory {} }\n\
                object key { words = \"key\"; location = r; }\n\
                verb open { grammar = \"open <object> with <held>\"; default {} }\n\
                room r {}\n";
    let path = source("verb-handlers", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
warning: object `key` has no `name`, so this `on open(key)` never runs
 --> game.qv:3:25
  |
3 | object box { on open {} on open(key) {} on open {} on opne {} on inventory {} }
  |                         ^^^^^^^
  = note: only an object with a `name`, the name the inventory shows, can be carried

error: object `box` has more than one `on open` handler
 --> game.qv:3:41
  |
3 | object box { on open {} on open(key) {} on open {} on opne {} on inventory {} }
  |                                         ^^^^^^^
note: first handler is here
 --> game.qv:3:14
  |
3 | object box { on open {} on open(key) {} on open {} on opne {} on inventory {} }
  |              ^^^^^^^
  = note: an object can have one handler for each verb and second object in each of its fragments

error: unknown event or verb `opne`
 --> game.qv:3:55
  |
3 | object box { on open {} on open(key) {} on open {} on opne {} on inventory {} }
  |                                                       ^^^^
  = note: objects have `on take` and `on drop` handlers, and one for each verb

error: `inventory` is built in, and cannot be handled
 --> game.qv:3:63
  |
3 | object box { on open {} on open(key) {} on open {} on opne {} on inventory {} }
  |                                                               ^^^^^^^^^^^^
  = note: typing `inventory` or `i` always shows what the player carries
"
    );
}

#[test]
fn warnings_about_handlers_that_never_run_are_source_located() {
    let text = "object ego { location = r; }\n\
                object box { words = \"box\"; location = r; on examine {} }\n\
                verb examine { grammar = \"examine <object>\"; default {} }\n\
                verb look { grammar = \"look\"; default {} }\n\
                area a { on look {}\n\
                room r { on look {} on examine {} } }\n";
    let path = source("room-handlers", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["-c", "game.qv"])
        .output()
        .expect("run qvc");
    assert!(out.status.success());
    assert_eq!(
        stderr(&out),
        "\
warning: `on look` in area `a` never runs
 --> game.qv:5:10
  |
5 | area a { on look {}
  |          ^^^^^^^
  = note: every room in the area has a more specific `on look`, its own or that of an area nested in this one
note: such as this one
 --> game.qv:6:10
  |
6 | room r { on look {} on examine {} } }
  |          ^^^^^^^

warning: `on examine` in room `r` never runs
 --> game.qv:6:21
  |
6 | room r { on look {} on examine {} } }
  |                     ^^^^^^^^^^
  = note: every object it could be for has a handler of its own
"
    );
}

#[test]
fn errors_in_sentences_added_to_take_and_drop_are_source_located() {
    let text = "object ego { location = r; }\n\
                verb take { grammar = \"pick up <held>\"; }\n\
                verb drop { grammar = \"put down <held>\"; default {} }\n\
                verb inventory { grammar = \"pockets\"; }\n\
                room r {}\n";
    let path = source("added-sentences", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["-c", "game.qv"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: `inventory` is built in, and cannot be reopened
 --> game.qv:4:6
  |
4 | verb inventory { grammar = \"pockets\"; }
  |      ^^^^^^^^^
  = note: typing `inventory` or `i` always shows what the player carries

error: a sentence of `take` must name one `<object>`
 --> game.qv:2:23
  |
2 | verb take { grammar = \"pick up <held>\"; }
  |                       ^^^^^^^^^^^^^^^^ this names `<held>`
  = note: it means the same as `take <object>`, which is built in

error: `drop` cannot be given a `default` block
 --> game.qv:3:42
  |
3 | verb drop { grammar = \"put down <held>\"; default {} }
  |                                          ^^^^^^^
  = note: it is built in, with a `default` of its own
  = note: an object, a room or an area can have an `on drop` handler instead
"
    );
}

#[test]
fn verb_diagnostics_are_source_located() {
    let text = "object ego { location = r; }\n\
                object fair { words = \"around\"; location = r; }\n\
                verb look { grammar = \"look around\"; default {} }\n\
                verb examine { grammar = \"look <object>\", \"get <object>\"; default {} }\n\
                verb wait { grammar = \"wait\"; }\n\
                room r {}\n";
    let path = source("verbs", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: verb `wait` has no `default` block
 --> game.qv:5:6
  |
5 | verb wait { grammar = \"wait\"; }
  |      ^^^^
  = note: `default { ... }` is what the verb does when nothing else responds

error: `look <object>` can match the same line as `look around`
 --> game.qv:4:26
  |
4 | verb examine { grammar = \"look <object>\", \"get <object>\"; default {} }
  |                          ^^^^^^^^^^^^^^^
note: the first sentence is here
 --> game.qv:3:23
  |
3 | verb look { grammar = \"look around\"; default {} }
  |                       ^^^^^^^^^^^^^
note: `around` is a word of `fair`
 --> game.qv:2:23
  |
2 | object fair { words = \"around\"; location = r; }
  |                       ^^^^^^^^
  = note: a line the player types can mean only one thing

error: `get <object>` can match the same line as the built-in `get <object>`
 --> game.qv:4:43
  |
4 | verb examine { grammar = \"look <object>\", \"get <object>\"; default {} }
  |                                           ^^^^^^^^^^^^^^
  = note: a line the player types can mean only one thing
"
    );
}

#[test]
fn object_binding_diagnostics() {
    let text = "object ego { location = r; }\n\
                var $n = 1;\n\
                object lamp { var $lit = false; let $most = $n + 1; }\n\
                room r { on enter { lamp.$most = 1; lamp.$out = 2; print(\"$lit\"); } }\n";
    let path = source("object_bindings", "game.qv", text.as_bytes());
    let run = || {
        let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
            .current_dir(path.parent().unwrap())
            .args(["game.qv", "-o", "game"])
            .output()
            .expect("run qvc");
        assert_eq!(out.status.code(), Some(1));
        stderr(&out)
    };
    assert_eq!(
        run(),
        "\
error: cannot assign to `lamp.$most`
 --> game.qv:4:21
  |
4 | room r { on enter { lamp.$most = 1; lamp.$out = 2; print(\"$lit\"); } }
  |                     ^^^^^^^^^^
note: it is declared with `let`, so it is immutable
 --> game.qv:3:33
  |
3 | object lamp { var $lit = false; let $most = $n + 1; }
  |                                 ^^^
  = note: declare it with `var` to be able to assign to it

error: `lamp` has no variable `$out`
 --> game.qv:4:42
  |
4 | room r { on enter { lamp.$most = 1; lamp.$out = 2; print(\"$lit\"); } }
  |                                          ^^^^
note: `lamp` is declared here
 --> game.qv:3:8
  |
3 | object lamp { var $lit = false; let $most = $n + 1; }
  |        ^^^^

error: cannot find variable `$lit`
 --> game.qv:4:59
  |
4 | room r { on enter { lamp.$most = 1; lamp.$out = 2; print(\"$lit\"); } }
  |                                                           ^^^^
note: a variable `$lit` is declared in object `lamp`
 --> game.qv:3:19
  |
3 | object lamp { var $lit = false; let $most = $n + 1; }
  |                   ^^^^
  = note: outside the object, write `lamp.$lit`; to print it, copy it to a `let` first
"
    );
    std::fs::write(
        &path,
        text.replace(" lamp.$most = 1; lamp.$out = 2; print(\"$lit\");", ""),
    )
    .unwrap();
    assert_eq!(
        run(),
        "\
error: the first value of `$most` must be known when the game is compiled
 --> game.qv:3:45
  |
3 | object lamp { var $lit = false; let $most = $n + 1; }
  |                                             ^^^^^^
  = note: an object's variables are set before anything else runs; use literals, `let` bindings with known values, and operators on them
"
    );
}

#[test]
fn trait_diagnostics() {
    let text = "object ego { location = r; }\n\
                room r {}\n\
                trait A { location = r; }\n\
                trait B { location = ego; on take { self.move_to(ego); } }\n\
                object lamp : A, B { words = \"lamp\"; }\n";
    let path = source("traits", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: traits `A` and `B` of object `lamp` give `location` different values
 --> game.qv:5:8
  |
5 | object lamp : A, B { words = \"lamp\"; }
  |        ^^^^
note: in `A` here
 --> game.qv:3:11
  |
3 | trait A { location = r; }
  |           ^^^^^^^^
note: in `B` here
 --> game.qv:4:11
  |
4 | trait B { location = ego; on take { self.move_to(ego); } }
  |           ^^^^^^^^
  = note: give object `lamp` a `location` of its own, which replaces both

warning: object `lamp` has no `name`, so its `on take` never runs
 --> game.qv:4:27
  |
4 | trait B { location = ego; on take { self.move_to(ego); } }
  |                           ^^^^^^^
  = note: only an object with a `name` can be taken and dropped
note: this is for object `lamp`, which has trait `B`
 --> game.qv:5:8
  |
5 | object lamp : A, B { words = \"lamp\"; }
  |        ^^^^

error: object `lamp` cannot be carried, as it has no `name`
 --> game.qv:4:50
  |
4 | trait B { location = ego; on take { self.move_to(ego); } }
  |                                                  ^^^
note: declared here
 --> game.qv:5:8
  |
5 | object lamp : A, B { words = \"lamp\"; }
  |        ^^^^
  = note: only an object with a `name`, the name the inventory shows, can be carried
note: this is for object `lamp`, which has trait `B`
 --> game.qv:5:8
  |
5 | object lamp : A, B { words = \"lamp\"; }
  |        ^^^^
"
    );
}

#[test]
fn property_diagnostics() {
    let text = "object ego { location = r; }\n\
                room r {}\n\
                trait Lockable { property key : object; property text : string = \"Shut.\"; }\n\
                object chest : Lockable { text = 3; }\n";
    let path = source("properties", "game.qv", text.as_bytes());
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(path.parent().unwrap())
        .args(["game.qv", "-o", "game"])
        .output()
        .expect("run qvc");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "\
error: object `chest` has no value for `key`
 --> game.qv:4:8
  |
4 | object chest : Lockable { text = 3; }
  |        ^^^^^
note: trait `Lockable` declares it here, as an object
 --> game.qv:3:27
  |
3 | trait Lockable { property key : object; property text : string = \"Shut.\"; }
  |                           ^^^
  = note: give it one, as in `key = VALUE;`

error: `text` must be a string literal
 --> game.qv:4:34
  |
4 | object chest : Lockable { text = 3; }
  |                                  ^
"
    );
}

#[test]
fn a_trait_and_an_object_with_one_name() {
    // Each is an error at the second, and nothing else goes wrong.
    let world = "object ego { location = r; }\nroom r {}\n\
                 verb light { grammar = \"light <object>\"; default {} }\n";
    let with_trait = "trait Lamp { var $n = 1; on light { $n = 2; self.remove(); } }";
    for (index, object) in [
        "object Lamp { words = \"lamp\"; var $lit = false; on light { $lit = true; } }",
        "unmanaged object Lamp { view = v; var $lit = false; }",
    ]
    .iter()
    .enumerate()
    {
        for (order, decls) in [[with_trait, object], [object, with_trait]]
            .iter()
            .enumerate()
        {
            let text = format!(
                "{world}{}\n{}\nobject torch : Lamp {{ words = \"torch\"; $n = 3; }}\n\
                 view v {{ file = \"v.agv\"; }}\n",
                decls[0], decls[1]
            );
            let path = source(
                &format!("one_name_{index}{order}"),
                "game.qv",
                text.as_bytes(),
            );
            std::fs::write(path.with_file_name("v.agv"), DOT).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
                .current_dir(path.parent().unwrap())
                .args(["game.qv", "-o", "game"])
                .output()
                .expect("run qvc");
            assert_eq!(out.status.code(), Some(1), "{text}{}", stderr(&out));
            let errors = stderr(&out);
            assert!(
                errors.starts_with("error: `Lamp` is declared more than once\n --> game.qv:5:"),
                "{errors}"
            );
            assert_eq!(errors.matches("error").count(), 1, "{errors}");
        }
    }
}

/// A program with `use std::verbs::look;`, and a directory for a
/// library beside it, with the given modules.
fn library_game(test: &str, modules: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    let text = format!("use std::verbs::look;\n{HELLO}");
    let path = source(test, "game.qv", text.as_bytes());
    let library = path.with_file_name("lib");
    let _ = std::fs::remove_dir_all(&library);
    std::fs::create_dir_all(&library).unwrap();
    for (name, text) in modules {
        let module = library.join(name);
        std::fs::create_dir_all(module.parent().unwrap()).unwrap();
        std::fs::write(module, text).unwrap();
    }
    (path, library)
}

/// Compiles `input`, with more arguments, and returns the game's files.
fn library_build(input: &std::path::Path, out: &str, args: &[&str]) -> Vec<Vec<u8>> {
    let dir = input.with_file_name(out);
    let mut all = vec![input.to_str().unwrap(), "-f", "-o", dir.to_str().unwrap()];
    all.extend(args);
    let out = qvc(&all);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    [
        "LOGDIR",
        "PICDIR",
        "VIEWDIR",
        "SNDDIR",
        "VOL.0",
        "WORDS.TOK",
        "OBJECT",
    ]
    .map(|name| std::fs::read(dir.join(name)).unwrap())
    .into()
}

const LOOK: &str = include_str!("../std/verbs/look.qv");

#[test]
fn the_built_in_library_compiles_as_if_written_out() {
    let (path, library) = library_game("std_built_in", &[("verbs/look.qv", LOOK)]);
    let imported = library_build(&path, "imported", &[]);
    let text = format!("{LOOK}{HELLO}");
    let written = source("std_built_in", "written.qv", text.as_bytes());
    assert!(imported == library_build(&written, "written", &[]));
    // A copy of the library gives the same game.
    let args = ["--std-dir", library.to_str().unwrap()];
    assert!(imported == library_build(&path, "copied", &args));
}

#[test]
fn std_dir_replaces_the_library() {
    let quiet = LOOK.replace("You see nothing unusual.", "nothing much.");
    let (path, library) = library_game("std_dir", &[("verbs/look.qv", &quiet)]);
    let args = ["--std-dir", library.to_str().unwrap()];
    let game = library_build(&path, "game", &args);
    assert!(game != library_build(&path, "built_in", &[]));
    let written = source(
        "std_dir",
        "written.qv",
        format!("{quiet}{HELLO}").as_bytes(),
    );
    assert!(game == library_build(&written, "written", &[]));
}

#[test]
fn std_dir_never_falls_back_to_the_built_in_library() {
    let (path, library) = library_game("std_dir_missing", &[]);
    let args = [
        "--check",
        "--std-dir",
        library.to_str().unwrap(),
        path.to_str().unwrap(),
    ];
    let out = qvc(&args);
    assert_eq!(out.status.code(), Some(1));
    let module = library.join("verbs").join("look.qv");
    let stderr = stderr(&out);
    let expected = format!(
        "error: cannot read `{}`\n",
        questive::diagnostic::escape(&module.display().to_string())
    );
    assert!(stderr.starts_with(&expected), "{stderr}");
    assert!(stderr.contains("game.qv:1:1\n"), "{stderr}");
    assert!(
        stderr.contains(
            "= note: the library given with `--std-dir` replaces all of the built-in one"
        ),
        "{stderr}"
    );
}

#[test]
fn std_dir_must_be_a_directory() {
    // Even if the program imports nothing from it.
    let path = source("std_dir_none", "game.qv", HELLO.as_bytes());
    for dir in [path.with_file_name("none"), path.clone()] {
        let out = qvc(&[
            "-c",
            "--std-dir",
            dir.to_str().unwrap(),
            path.to_str().unwrap(),
        ]);
        assert_eq!(out.status.code(), Some(1));
        let stderr = stderr(&out);
        assert!(
            stderr.starts_with("error: cannot read the standard library in `"),
            "{stderr}"
        );
    }
}

#[test]
fn library_files_import_only_library_files() {
    let (path, library) = library_game(
        "std_dir_imports",
        &[
            ("verbs/look.qv", "use std::other;\nuse other;\nuse std;\n"),
            ("other.qv", LOOK),
        ],
    );
    // The project has files at those paths, which are not used.
    source("std_dir_imports", "other.qv", b"room other {}\n");
    source("std_dir_imports", "std.qv", b"room std {}\n");
    let args = [
        "--check",
        "--std-dir",
        library.to_str().unwrap(),
        path.to_str().unwrap(),
    ];
    let out = qvc(&args);
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    let error = "error: the standard library cannot import other files\n";
    assert_eq!(stderr.matches("error: ").count(), 2, "{stderr}");
    assert_eq!(stderr.matches(error).count(), 2, "{stderr}");
    assert!(stderr.contains("look.qv:2:1\n"), "{stderr}");
    assert!(stderr.contains("look.qv:3:1\n"), "{stderr}");
}

#[test]
fn diagnostics_name_built_in_files() {
    let text = format!("use std::verbs::look;\nverb look {{ default {{}} }}\n{HELLO}");
    let path = source("std_clash", "game.qv", text.as_bytes());
    let out = qvc(&["--check", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    assert!(stderr.contains("game.qv:2:13\n"), "{stderr}");
    assert!(stderr.contains("--> std/verbs/look.qv:5:5\n"), "{stderr}");
}

#[test]
fn the_library_is_listed_and_printed() {
    let out = qvc(&["--list-std"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let modules = String::from_utf8(out.stdout).unwrap();
    assert!(modules.lines().any(|module| module == "std::verbs::look"));
    assert!(modules.lines().is_sorted(), "{modules}");
    // Every module that is listed can be printed and imported.
    for module in modules.lines() {
        let out = qvc(&["--print-std", module]);
        assert!(out.status.success(), "{}", stderr(&out));
        let path = module.replace("::", "/");
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{path}.qv"));
        assert_eq!(out.stdout, std::fs::read(file).unwrap());
    }
}

#[test]
fn a_library_in_a_directory_is_listed_and_printed() {
    let modules = [
        ("verbs/look.qv", "// Another\n"),
        ("traits/deep/thing.qv", ""),
        ("top.qv", ""),
        // None of these can be imported.
        ("README.md", ""),
        ("my-notes.qv", ""),
        ("true.qv", ""),
        (".git/hidden.qv", ""),
        ("a-b/thing.qv", ""),
        ("folder.qv/inside.qv", ""),
    ];
    let (_, library) = library_game("std_list", &modules);
    #[cfg(unix)]
    {
        // A link back to a directory above, and one that leads nowhere.
        std::os::unix::fs::symlink(&library, library.join("traits/again")).unwrap();
        std::os::unix::fs::symlink("nowhere", library.join("broken.qv")).unwrap();
    }
    let library = library.to_str().unwrap();
    let out = qvc(&["--std-dir", library, "--list-std"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "std::top\nstd::traits::deep::thing\nstd::verbs::look\n"
    );
    let out = qvc(&["--std-dir", library, "--print-std", "std::verbs::look"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(out.stdout, b"// Another\n");
    // The built-in library is not used for what the directory does not have.
    let out = qvc(&["--std-dir", library, "--print-std", "std::verbs::examine"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).starts_with("error: cannot read `"));

    let missing = format!("{library}/none");
    let out = qvc(&["--std-dir", &missing, "--list-std"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    assert!(
        stderr.starts_with("error: cannot read the standard library in `"),
        "{stderr}"
    );
}

#[test]
fn only_modules_are_printed() {
    let (_, library) = library_game("std_print", &[("lib/look.qv", LOOK)]);
    std::fs::write(library.with_file_name("outside.qv"), "secret").unwrap();
    let library = library.to_str().unwrap();
    let names = [
        "",
        "std",
        "std::",
        "verbs::look",
        "std::verbs",
        "std::verbs/look",
        "std::..::outside",
        "std::../outside",
        "std::missing",
    ];
    for name in names {
        let out = qvc(&["--print-std", name]);
        assert_eq!(out.status.code(), Some(1), "{name}");
        assert!(out.stdout.is_empty(), "{name}");
        let expected = format!("error: the standard library has no module `{name}`\n");
        assert!(stderr(&out).starts_with(&expected), "{}", stderr(&out));
        let out = qvc(&["--std-dir", library, "--print-std", name]);
        assert_eq!(out.status.code(), Some(1), "{name}");
        assert!(out.stdout.is_empty(), "{name}");
    }
}

#[test]
fn an_exported_library_gives_the_same_game() {
    let (path, _) = library_game("std_export", &[]);
    let dir = path.with_file_name("exported");
    let _ = std::fs::remove_dir_all(&dir);
    let dir = dir.join("nested");
    let export = dir.to_str().unwrap();
    let out = qvc(&["--export-std", export]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    let listed = |args: &[&str]| qvc(args).stdout;
    assert_eq!(
        listed(&["--list-std"]),
        listed(&["--std-dir", export, "--list-std"])
    );
    let game = library_build(&path, "built_in", &[]);
    assert!(game == library_build(&path, "from_export", &["--std-dir", export]));

    // It does not replace files, and then writes nothing.
    let look = dir.join("verbs").join("look.qv");
    std::fs::write(&look, "mine").unwrap();
    std::fs::write(dir.join("extra.qv"), "also mine").unwrap();
    let out = qvc(&["--export-std", export]);
    assert_eq!(out.status.code(), Some(1));
    let message = stderr(&out);
    assert!(
        message.contains("already contains files that would be replaced: ")
            && message.contains("`verbs/look.qv`"),
        "{message}"
    );
    assert_eq!(std::fs::read(&look).unwrap(), b"mine");
    let out = qvc(&["--force", "--export-std", export]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(std::fs::read(&look).unwrap(), LOOK.as_bytes());
    assert_eq!(std::fs::read(dir.join("extra.qv")).unwrap(), b"also mine");

    // It never replaces a directory.
    std::fs::remove_file(&look).unwrap();
    std::fs::create_dir(&look).unwrap();
    let out = qvc(&["--force", "--export-std", export]);
    assert_eq!(out.status.code(), Some(1));
    let message = stderr(&out);
    assert!(
        message.contains("contains directories named like library files: `verbs/look.qv`"),
        "{message}"
    );
}

#[cfg(unix)]
#[test]
fn exporting_replaces_links_and_does_not_follow_them() {
    let (path, library) = library_game("std_export_link", &[("verbs/look.qv", "")]);
    let target = path.with_file_name("target.qv");
    std::fs::write(&target, "precious").unwrap();
    let look = library.join("verbs/look.qv");
    std::fs::remove_file(&look).unwrap();
    std::os::unix::fs::symlink(&target, &look).unwrap();
    let export = library.to_str().unwrap();
    assert_eq!(qvc(&["--export-std", export]).status.code(), Some(1));
    assert!(qvc(&["-f", "--export-std", export]).status.success());
    assert_eq!(std::fs::read(&target).unwrap(), b"precious");
    assert_eq!(std::fs::read(&look).unwrap(), LOOK.as_bytes());
}

#[test]
fn library_options_are_used_alone() {
    let wrong: &[&[&str]] = &[
        &["--list-std", "game.qv"],
        &["--list-std", "--check"],
        &["--list-std", "--force"],
        &["--list-std", "--windowed"],
        &["--list-std", "--print-std", "std::verbs::look"],
        &["--list-std", "--export-std", "lib"],
        &["--print-std", "std::verbs::look", "game.qv"],
        &["--print-std", "std::verbs::look", "-o", "out"],
        &["--print-std", "std::verbs::look", "--force"],
        &["--print-std", "std::verbs::look", "--export-std", "lib"],
        &["--export-std", "lib", "game.qv"],
        &["--export-std", "lib", "--run"],
        &["--export-std", "lib", "--std-dir", "other"],
        &["--print-std"],
        &["--export-std"],
    ];
    for args in wrong {
        let out = qvc(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
    }
}

#[test]
fn a_trait_that_no_object_has_needs_no_view_for_ego() {
    // Compiling checks values that the checker does not, such as positions
    // and the loops of `ego`'s views.
    let door = "\
trait Door {
    property leads_to : room;
    property arrive_x : integer;

    method traverse() {
        ego.move_to(self.leads_to, self.arrive_x, 150);
    }

    on take {
        ego.move_to(hello, 20, 150);

        with ego.suspend_control {
            ego.walk(east, 10);
        }

        if ego.has_loop(1) && ego.x() > 5 {
            ego.play(1);
        }
    }
}
";
    let plain = source("view_unused", "plain.qv", HELLO.as_bytes());
    let text = format!("{door}{HELLO}");
    let path = source("view_unused", "door.qv", text.as_bytes());
    assert!(library_build(&path, "door", &[]) == library_build(&plain, "plain", &[]));

    let object = r#"object gate : Door {
    name = "a gate";
    words = "gate";
    leads_to = hello;
    arrive_x = 20;
}"#;
    let text = format!("{door}{object}\n{HELLO}");
    let stderr = check_errors("view_used", text.as_bytes());
    let error = "error: `ego` has no `view`, so it cannot be given a position\n";
    assert_eq!(stderr.matches(error).count(), 2, "{stderr}");
    assert_eq!(
        stderr
            .matches("note: this is for object `gate`, which has trait `Door`\n")
            .count(),
        stderr.matches("error: ").count(),
        "{stderr}"
    );
}

/// A library of the author's own, with a trait that is not in the built-in
/// one.
const CREAKY: (&str, &str) = (
    "traits/creaky.qv",
    "trait Creaky {\n    method creak() {\n        print(\"Creak.\");\n    }\n}\n",
);

#[test]
fn a_trait_of_a_replacement_library_is_not_reopened() {
    let (path, library) = library_game("std_dir_reopened", &[CREAKY]);
    let text = format!("use std::traits::creaky;\n\ntrait Creaky {{}}\n{HELLO}");
    std::fs::write(&path, text).unwrap();
    let args = [
        "--check",
        "--std-dir",
        library.to_str().unwrap(),
        path.to_str().unwrap(),
    ];
    let out = qvc(&args);
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    let shown = |path: &std::path::Path| {
        questive::diagnostic::escape(&path.display().to_string()).to_string()
    };
    let error = format!(
        "error: the standard library already has a trait `Creaky`\n --> {}:3:7\n",
        shown(&path)
    );
    assert!(stderr.starts_with(&error), "{stderr}");
    assert_eq!(stderr.matches("error: ").count(), 1, "{stderr}");
    let module = library.join("traits").join("creaky.qv");
    let note = format!(
        "note: it is declared here, and cannot be reopened\n --> {}:1:7\n",
        shown(&module)
    );
    assert!(stderr.contains(&note), "{stderr}");
}

#[test]
fn a_trait_can_have_one_of_a_replacement_library() {
    let (path, library) = library_game("std_dir_composed", &[CREAKY]);
    // It can be reopened, as it is the game's own.
    let game = "\
trait MyCreaky : Creaky {
    method creak() {
        Creaky::creak();
        print(\"Groan.\");
    }
}
trait MyCreaky {}
object gate : MyCreaky {}
object ego { location = hello; }
room hello { on enter { gate.creak(); } }
";
    std::fs::write(&path, format!("use std::traits::creaky;\n{game}")).unwrap();
    let args = ["--std-dir", library.to_str().unwrap()];
    let imported = library_build(&path, "imported", &args);
    let text = format!("{}{game}", CREAKY.1);
    let written = source("std_dir_composed", "written.qv", text.as_bytes());
    assert!(imported == library_build(&written, "written", &[]));
}
