//! Tests `qvc --run` with a mock runner in place of ScummVM and DOSBox-X.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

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

/// A runner that records its arguments and the game's files, one to a line,
/// in the file `MOCK_LOG`, and leaves files where ScummVM would. Told to mount
/// `game`, it does the same with that directory, as DOSBox-X would. It ends
/// with the status `MOCK_STATUS`, or first waits a minute if there is
/// `MOCK_WAIT`.
const MOCK: &str = r#"
use std::io::Write;
/// Leaves in `game` what agi16's batch file would.
fn agi16_result(game: &std::path::Path) {
    if let Ok(result) = std::env::var("MOCK_AGI16") {
        std::fs::write(game.join("AGI16.OUT"), "agi16: a command is missing\r\n").unwrap();
        std::fs::write(game.join("AGI16.RES"), format!("{result} \r\n")).unwrap();
    }
}
fn main() {
    let mut log = String::new();
    for argument in std::env::args().skip(1) {
        log += &format!("{argument}\n");
        if let Some(saves) = argument.strip_prefix("--savepath=") {
            std::fs::write(std::path::Path::new(saves).join("a save"), "x").unwrap();
        }
        if let Some(config) = argument.strip_prefix("--config=") {
            std::fs::write(config, "x").unwrap();
        }
        if let Some(game) = argument.strip_prefix("--path=") {
            for entry in std::fs::read_dir(game).unwrap() {
                log += &format!("file {}\n", entry.unwrap().file_name().to_str().unwrap());
            }
            agi16_result(game.as_ref());
        }
    }
    if std::env::args().any(|argument| argument == "mount c game") {
        log += &format!("in {}\n", std::env::current_dir().unwrap().display());
        for entry in std::fs::read_dir("game").unwrap() {
            log += &format!("file {}\n", entry.unwrap().file_name().to_str().unwrap());
        }
        std::fs::write("game/SAVE.1", "x").unwrap();
        println!("the mock's output");
        agi16_result(std::path::Path::new("game"));
        // Only what the tests need to know: the environment can hold secrets,
        // so no other name, and no value, goes in the log.
        for (name, _) in std::env::vars_os() {
            let name = name.to_string_lossy();
            if name.to_ascii_uppercase().starts_with("DOSBOX_") {
                log += &format!("setting {name}\n");
            }
        }
        for name in ["DOSBOX", "MY_DOSBOX_NOTE"] {
            if std::env::var_os(name).is_some_and(|value| value == "kept") {
                log += &format!("kept {name}\n");
            }
        }
    }
    log += "end\n";
    let mut file = std::fs::File::create(std::env::var_os("MOCK_LOG").unwrap()).unwrap();
    file.write_all(log.as_bytes()).unwrap();
    drop(file);
    if std::env::var_os("MOCK_WAIT").is_some() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
    let status = std::env::var("MOCK_STATUS").map_or(0, |status| status.parse().unwrap());
    std::process::exit(status);
}
"#;

/// The mock runner, compiled once, in a directory with a space in its name.
/// It is called `scummvm`, to be found on the `PATH`, and has a copy called
/// `dosbox-x`.
fn mock() -> &'static Path {
    static MOCK_PATH: OnceLock<PathBuf> = OnceLock::new();
    MOCK_PATH.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mock runner");
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("mock.rs");
        std::fs::write(&source, MOCK).unwrap();
        let program = dir.join(format!("scummvm{}", std::env::consts::EXE_SUFFIX));
        let status = Command::new("rustc")
            .args(["--edition", "2024", "-o"])
            .args([&program, &source])
            .status()
            .expect("run rustc");
        assert!(status.success());
        let dosbox = dir.join(format!("dosbox-x{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(&program, dosbox).unwrap();
        program
    })
}

/// A test's own directories: one with a game, and one for temporary files.
struct Test {
    dir: PathBuf,
    game: PathBuf,
    temporary: PathBuf,
}

impl Test {
    fn new(name: &str, source: &str) -> Test {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("run {name}"));
        let _ = std::fs::remove_dir_all(&dir);
        let temporary = dir.join("temporary files");
        std::fs::create_dir_all(&temporary).unwrap();
        std::fs::create_dir(dir.join("source")).unwrap();
        let game = dir.join("source").join("my game.qv");
        std::fs::write(&game, source).unwrap();
        // The project's settings, none, so that none are looked for further up.
        std::fs::write(dir.join("qv.toml"), "").unwrap();
        Test {
            dir,
            game,
            temporary,
        }
    }

    /// `qvc --run` on the game, with temporary files in this test's
    /// directory.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.qvc(&["--run"]);
        command.args(args);
        command
    }

    /// `qvc` on the game with `args`, using only this test's directories.
    fn qvc(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_qvc"));
        command
            .args(args)
            .arg(&self.game)
            .env("MOCK_LOG", self.dir.join("log"))
            // An empty directory, so that no test can start a real emulator.
            .env("PATH", &self.temporary)
            // Not the settings of whoever runs the tests.
            .env("HOME", self.home())
            .env("USERPROFILE", self.home())
            .env("APPDATA", self.home().join("settings"))
            .env("XDG_CONFIG_HOME", self.home().join("settings"));
        for variable in ["TMPDIR", "TMP", "TEMP"] {
            command.env(variable, &self.temporary);
        }
        command
    }

    /// The user's home directory, which need not exist.
    fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    /// Writes the project's `qv.toml`.
    fn project_settings(&self, text: &str) {
        std::fs::write(self.dir.join("qv.toml"), text).unwrap();
    }

    /// Writes the user's own `qv.toml`, and returns its path.
    fn user_settings(&self, text: &str) -> PathBuf {
        let settings = if cfg!(target_os = "macos") {
            self.home().join("Library/Application Support")
        } else {
            self.home().join("settings")
        };
        let dir = settings.join("questive");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("qv.toml"), text).unwrap();
        dir.join("qv.toml")
    }

    /// The same, with the mock runner given by its path.
    fn mocked(&self, args: &[&str]) -> Command {
        let mut command = self.command(args);
        command.arg("--runner-path").arg(mock());
        command
    }

    /// The lines the mock runner recorded, or `None` if it has not finished
    /// recording, or did not run.
    fn log(&self) -> Option<Vec<String>> {
        let log = std::fs::read_to_string(self.dir.join("log")).ok()?;
        let lines: Vec<String> = log.lines().map(str::to_string).collect();
        (lines.last()? == "end").then_some(lines)
    }

    /// Checks that no temporary file is left and the source directory has
    /// only the source.
    fn assert_clean(&self) {
        assert_eq!(std::fs::read_dir(&self.temporary).unwrap().count(), 0);
        let source = self.game.parent().unwrap();
        assert_eq!(std::fs::read_dir(source).unwrap().count(), 1);
    }
}

/// Makes a directory with the files `names`, each holding its own name.
fn directory(dir: PathBuf, names: &[&str]) -> PathBuf {
    std::fs::create_dir_all(&dir).unwrap();
    for name in names {
        std::fs::write(dir.join(name), name).unwrap();
    }
    dir
}

/// The names and contents of the files in `dir`.
fn contents(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            (name, std::fs::read(entry.path()).unwrap())
        })
        .collect();
    files.sort();
    files
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn plays_the_game_from_a_temporary_directory() {
    let test = Test::new("plays", HELLO);
    let out = test.mocked(&[]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stderr.is_empty(), "{}", stderr(&out));
    let log = test.log().unwrap();
    let value = |option: &str| {
        let value = log.iter().find_map(|line| line.strip_prefix(option));
        PathBuf::from(value.unwrap_or_else(|| panic!("no {option} in {log:?}")))
    };
    // Everything is in one directory, in the one for temporary files.
    let game = value("--path=");
    let dir = game.parent().unwrap();
    assert_eq!(dir.parent().unwrap(), test.temporary);
    for option in ["--config=", "--logfile=", "--savepath="] {
        assert_eq!(value(option).parent().unwrap(), dir, "{option}");
    }
    assert_eq!(value("--screenshotpath="), dir);
    assert!(log.contains(&"--fullscreen".to_string()));
    assert!(log.contains(&"--auto-detect".to_string()));
    let files = log.iter().filter(|line| line.starts_with("file ")).count();
    assert_eq!(files, 7, "{log:?}");
    assert!(log.contains(&"file VOL.0".to_string()));
    test.assert_clean();
}

#[test]
fn windowed_and_short_option() {
    let test = Test::new("windowed", HELLO);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .args(["-r", "--windowed", "--runner-path"])
        .args([mock(), &test.game])
        .env("MOCK_LOG", test.dir.join("log"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let log = test.log().unwrap();
    assert!(log.contains(&"--no-fullscreen".to_string()));
    assert!(!log.contains(&"--fullscreen".to_string()));
}

#[test]
fn scummvm_is_found_on_the_path() {
    let test = Test::new("path", HELLO);
    let out = test
        .command(&[])
        .env("PATH", mock().parent().unwrap())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(test.log().is_some());
    test.assert_clean();
}

#[test]
fn a_missing_runner_is_reported() {
    let test = Test::new("missing", HELLO);
    let out = test
        .command(&["--runner-path", "no such runner"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    assert!(stderr.contains("cannot find `no such runner`"), "{stderr}");
    assert!(stderr.contains("--runner-path"), "{stderr}");
    test.assert_clean();
}

#[test]
fn a_failing_runner_gives_its_status() {
    let test = Test::new("failing", HELLO);
    let out = test.mocked(&[]).env("MOCK_STATUS", "7").output().unwrap();
    assert_eq!(out.status.code(), Some(7));
    assert!(stderr(&out).contains("failed"), "{}", stderr(&out));
    test.assert_clean();
}

#[test]
fn a_game_with_errors_is_not_played() {
    let test = Test::new("errors", "room hello {");
    let out = test.mocked(&[]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("my game.qv:1:"), "{}", stderr(&out));
    assert!(test.log().is_none());
    test.assert_clean();
}

#[test]
fn other_modes_are_rejected() {
    let test = Test::new("modes", HELLO);
    for args in [
        &["--check"][..],
        &["--force"],
        &["--output", "out"],
        &["--output", "out", "--force"],
    ] {
        let out = test.mocked(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(stderr(&out).contains("cannot be used with"), "{args:?}");
    }
    // The runner's options are only for `--run`.
    for option in [
        &["--windowed"][..],
        &["--fullscreen"],
        &["--runner-path", "scummvm"],
        &["--runner", "scummvm"],
        &["--interpreter", "sq2"],
    ] {
        for mode in [&["--check"][..], &["--output", "out"], &[]] {
            let out = test.qvc(mode).args(option).output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{mode:?} {option:?}");
            assert!(stderr(&out).contains(option[0]) || mode.is_empty());
        }
    }
    assert!(test.log().is_none());
}

#[test]
fn sierras_interpreter_runs_in_dosbox() {
    let test = Test::new("sierra", HELLO);
    // A whole game, with names in either case, of which only the interpreter
    // is used.
    let interpreter = directory(
        test.dir.join("an interpreter"),
        &[
            "sierra.com",
            "AGI",
            "agidata.ovl",
            "EGA_GRAF.OVL",
            "HGC_FONT",
            "LOGDIR",
            "VOL.0",
            "VOL.1",
            "SQ2SG.1",
            "SIERRA.INF",
        ],
    );
    let before = contents(&interpreter);
    for (windowed, on_path) in [(false, true), (true, false)] {
        let mut command = test.command(&["--runner", "sierra"]);
        command.arg("--interpreter").arg(&interpreter);
        if windowed {
            command.arg("--windowed");
        }
        if on_path {
            command.env("PATH", mock().parent().unwrap());
        } else {
            command.arg("--runner-path").arg(mock());
        }
        let out = command.output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        // What DOSBox-X prints is not shown when all is well.
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
        let log = test.log().unwrap();
        assert_eq!(log.contains(&"-fullscreen".to_string()), !windowed);
        let commands: Vec<_> = log
            .windows(2)
            .filter(|lines| lines[0] == "-c")
            .map(|lines| lines[1].as_str())
            .collect();
        assert_eq!(commands, ["mount c game", "c:", "SIERRA", "exit"]);
        let mut files: Vec<_> = log
            .iter()
            .filter_map(|line| line.strip_prefix("file "))
            .collect();
        files.sort();
        let expected = [
            "AGI",
            "AGIDATA.OVL",
            "EGA_GRAF.OVL",
            "HGC_FONT",
            "LOGDIR",
            "OBJECT",
            "PICDIR",
            "SIERRA.COM",
            "SNDDIR",
            "VIEWDIR",
            "VOL.0",
            "WORDS.TOK",
        ];
        assert_eq!(files, expected);
        test.assert_clean();
        std::fs::remove_file(test.dir.join("log")).unwrap();
    }
    assert_eq!(contents(&interpreter), before);
}

#[test]
fn a_failing_dosbox_shows_what_it_printed() {
    let test = Test::new("sierra failing", HELLO);
    let files = ["SIERRA.COM", "AGI", "AGIDATA.OVL"];
    let interpreter = directory(test.dir.join("interpreter"), &files);
    let mut command = test.command(&["--runner", "sierra"]);
    command.arg("--interpreter").arg(&interpreter);
    command.arg("--runner-path").arg(mock());
    let out = command.env("MOCK_STATUS", "4").output().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert!(
        stderr(&out).contains("the mock's output"),
        "{}",
        stderr(&out)
    );
    test.assert_clean();
}

#[test]
fn a_directory_without_an_interpreter_is_reported() {
    let test = Test::new("sierra missing", HELLO);
    let some = directory(test.dir.join("some"), &["AGI", "VOL.0"]);
    let none = test.dir.join("none");
    for (path, expected) in [
        (
            &some,
            "no AGI 2 interpreter: `SIERRA.COM`, `AGIDATA.OVL` not found",
        ),
        (&none, "cannot read `"),
    ] {
        let mut command = test.mocked(&["--runner", "sierra"]);
        let out = command.arg("--interpreter").arg(path).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr(&out).contains(expected), "{}", stderr(&out));
    }
    assert!(test.log().is_none());
    test.assert_clean();
}

/// A DOS program that only ends, with room after its header for another one.
fn dos_program() -> Vec<u8> {
    let code = [0xb8, 0x00, 0x4c, 0xcd, 0x21];
    let mut program = vec![0; 128];
    program.extend(code);
    let mut set = |at: usize, word: u16| {
        program[at..at + 2].copy_from_slice(&word.to_le_bytes());
    };
    set(0, u16::from_le_bytes(*b"MZ"));
    set(2, 128 + 5); // bytes in the last page
    set(4, 1); // pages
    set(8, 128 / 16); // the header's size
    set(12, 0xffff); // the most memory wanted
    set(16, 0x100); // the stack
    set(24, 64); // the relocations, of which there are none
    program
}

/// `qvc` with the mock as DOSBox-X, and a made-up agi16 that ends with
/// `result`, or leaves none.
fn agi16(test: &Test, result: Option<&str>) -> Command {
    let program = test.dir.join("my agi16.exe");
    std::fs::write(&program, dos_program()).unwrap();
    let mut command = test.mocked(&["--runner", "agi16"]);
    command.arg("--interpreter").arg(program);
    if let Some(result) = result {
        command.env("MOCK_AGI16", result);
    }
    command
}

#[test]
fn agi16_runs_in_dosbox() {
    let test = Test::new("agi16", HELLO);
    let out = agi16(&test, Some("0")).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    let log = test.log().unwrap();
    assert!(log.contains(&"call PLAY.BAT".to_string()), "{log:?}");
    for file in ["AGI16.EXE", "PLAY.BAT", "VOL.0"] {
        assert!(log.contains(&format!("file {file}")), "{log:?}");
    }
    let program = std::fs::read(test.dir.join("my agi16.exe")).unwrap();
    assert_eq!(program, dos_program());
    test.assert_clean();
}

/// DOSBox-X succeeds, but agi16 in it did not.
#[test]
fn an_agi16_that_fails_is_reported() {
    let test = Test::new("agi16 failing", HELLO);
    let out = agi16(&test, Some("2")).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = stderr(&out);
    assert!(stderr.contains("agi16: a command is missing"), "{stderr}");
    assert!(
        stderr.contains("`agi16` failed: exit status: 2"),
        "{stderr}"
    );
    assert!(!stderr.contains("the mock's output"), "{stderr}");
    test.assert_clean();
}

/// The window was closed while agi16 ran.
#[test]
fn closing_the_window_of_agi16_is_not_a_failure() {
    let test = Test::new("agi16 closed", HELLO);
    let out = agi16(&test, Some("running")).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stderr.is_empty(), "{}", stderr(&out));
    test.assert_clean();
}

#[test]
fn an_agi16_without_a_result_is_reported() {
    let test = Test::new("agi16 result", HELLO);
    for (result, expected) in [
        (None, "`agi16` failed: DOSBox-X ended without starting it"),
        (Some(""), "not an exit status it has: \"\""),
        (Some("5"), "not an exit status it has: \"5\""),
        (Some("two"), "not an exit status it has: \"two\""),
    ] {
        let out = agi16(&test, result).output().unwrap();
        let stderr = stderr(&out);
        assert_eq!(out.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains(expected), "{stderr}");
        // What there is to go by.
        let shown = if result.is_none() {
            "the mock's output"
        } else {
            "agi16: a command is missing"
        };
        assert!(stderr.contains(shown), "{stderr}");
        test.assert_clean();
    }
}

/// A file with the name of agi16's result means nothing from another runner.
#[test]
fn only_agi16_has_a_result() {
    let test = Test::new("agi16 others", HELLO);
    let mut in_dosbox = sierra(&test);
    in_dosbox.arg("--runner-path").arg(mock());
    for (mut command, argument) in [(test.mocked(&[]), "--auto-detect"), (in_dosbox, "SIERRA")] {
        let out = command.env("MOCK_AGI16", "2").output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(out.stderr.is_empty(), "{}", stderr(&out));
        let log = test.log().unwrap();
        assert!(log.contains(&argument.to_string()), "{log:?}");
        test.assert_clean();
    }
}

#[test]
fn a_damaged_or_windows_agi16_is_refused() {
    let test = Test::new("agi16 damaged", HELLO);
    let program = dos_program();
    let with = |at: usize, bytes: &[u8]| {
        let mut program = program.clone();
        program[at..at + bytes.len()].copy_from_slice(bytes);
        program
    };
    let windows = |signature: &[u8]| {
        let mut program = with(60, &[80]);
        program[80..80 + signature.len()].copy_from_slice(signature);
        program
    };
    let damaged = "is a damaged or incomplete DOS program";
    for (data, expected) in [
        (b"MZ".to_vec(), damaged),
        (program[..27].to_vec(), damaged),
        (program[..program.len() - 1].to_vec(), damaged),
        (with(4, &[0]), damaged),    // no pages
        (with(2, &[0, 2]), damaged), // too much in the last page
        (with(8, &[0]), damaged),    // no header
        (with(8, &[9]), damaged),    // nothing but a header
        (with(6, &[17]), damaged),   // relocations past the header
        (windows(b"PE\0\0"), "is a Windows program"),
        (windows(b"NE"), "is a Windows program"),
    ] {
        let path = test.dir.join("wrong.exe");
        std::fs::write(&path, &data).unwrap();
        let mut command = test.mocked(&["--runner", "agi16"]);
        let out = command.arg("--interpreter").arg(path).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{data:?}");
        assert!(
            stderr(&out).contains(expected),
            "{data:?}: {}",
            stderr(&out)
        );
    }
    assert!(test.log().is_none());
    test.assert_clean();
}

#[test]
fn an_agi16_that_is_not_a_program_is_reported() {
    let test = Test::new("agi16 wrong", HELLO);
    for (path, expected) in [
        (test.game.clone(), "is not a DOS program"),
        (test.dir.join("none"), "cannot read `"),
        (test.dir.clone(), "cannot read `"),
    ] {
        let mut command = test.mocked(&["--runner", "agi16"]);
        let out = command.arg("--interpreter").arg(path).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr(&out).contains(expected), "{}", stderr(&out));
    }
    assert!(test.log().is_none());
    test.assert_clean();
}

/// `qvc` with the mock as DOSBox-X, and made-up interpreter files.
fn sierra(test: &Test) -> Command {
    let files = ["SIERRA.COM", "AGI", "AGIDATA.OVL"];
    let interpreter = directory(test.dir.join("interpreter"), &files);
    let mut command = test.command(&["--runner", "sierra"]);
    command.arg("--interpreter").arg(interpreter);
    command
}

#[test]
fn dosbox_settings_are_not_inherited() {
    let test = Test::new("sierra settings", HELLO);
    let out = sierra(&test)
        .arg("--runner-path")
        .arg(mock())
        .env("DOSBOX_DOSBOX_CAPTURES", &test.dir)
        .env("dosbox_dosbox_machine", "hercules")
        .env("DOSBOX", "kept")
        .env("MY_DOSBOX_NOTE", "kept")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let log = test.log().unwrap();
    let settings: Vec<_> = log
        .iter()
        .filter(|line| line.starts_with("setting "))
        .collect();
    assert!(settings.is_empty(), "{settings:?}");
    // Others are left alone.
    assert!(log.contains(&"kept DOSBOX".to_string()));
    assert!(log.contains(&"kept MY_DOSBOX_NOTE".to_string()));
    // Save states go in the temporary directory.
    let saves = log.iter().skip_while(|line| *line != "-savedir").nth(1);
    let saves = Path::new(saves.expect("a directory for save states"));
    assert!(saves.starts_with(&test.temporary), "{saves:?}");
    test.assert_clean();
}

/// DOSBox-X runs in the temporary directory, but is looked for from the one
/// `qvc` runs in.
#[test]
fn dosbox_is_found_from_the_current_directory() {
    let mock_dir = mock().parent().unwrap();
    let parent = mock_dir.parent().unwrap();
    let name = mock_dir.file_name().unwrap();
    let program = format!("dosbox-x{}", std::env::consts::EXE_SUFFIX);
    // A relative directory on the `PATH`.
    let test = Test::new("sierra relative path", HELLO);
    let mut command = sierra(&test);
    let out = command.current_dir(parent).env("PATH", name).output();
    let out = out.unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(test.log().is_some());
    // A relative path to the program.
    let test = Test::new("sierra relative program", HELLO);
    let mut command = sierra(&test);
    command
        .arg("--runner-path")
        .arg(Path::new(name).join(program));
    let out = command.current_dir(parent).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(test.log().is_some());
    // An empty entry, which is the current directory on Unix.
    if cfg!(unix) {
        let test = Test::new("sierra empty path", HELLO);
        let mut command = sierra(&test);
        command.current_dir(mock_dir).env("PATH", ":/nowhere");
        let out = command.output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(test.log().is_some());
    }
    // Nowhere.
    let test = Test::new("sierra no dosbox", HELLO);
    let mut command = sierra(&test);
    let out = command.env("PATH", &test.temporary).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    assert!(stderr.contains("cannot find `dosbox-x`"), "{stderr}");
    assert!(stderr.contains("install DOSBox-X"), "{stderr}");
    test.assert_clean();
}

/// A program on the `PATH` that this user may not run is passed over for a
/// later one, although others may run it.
#[cfg(unix)]
#[test]
fn a_dosbox_that_cannot_be_run_is_passed_over() {
    use std::os::unix::fs::PermissionsExt;
    let test = Test::new("sierra unsuitable", HELLO);
    let mut command = sierra(&test);
    let unsuitable = directory(test.dir.join("unsuitable"), &["dosbox-x"]);
    let program = unsuitable.join("dosbox-x");
    // Its owner may not run it, and everyone else may.
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o611)).unwrap();
    let error = Command::new(&program).spawn().map(|_| ()).unwrap_err();
    if error.kind() != std::io::ErrorKind::PermissionDenied {
        eprintln!("skipped: this user can run anything");
        return;
    }
    let mock_dir = mock().parent().unwrap();
    let path = std::env::join_paths([Path::new("unsuitable"), mock_dir]).unwrap();
    let out = command.current_dir(&test.dir).env("PATH", path).output();
    let out = out.unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(test.log().is_some());
    test.assert_clean();
}

#[test]
fn interpreter_files_that_differ_only_in_case_are_rejected() {
    let test = Test::new("sierra ambiguous", HELLO);
    let files = ["SIERRA.COM", "AGI", "agi", "AGIDATA.OVL"];
    let interpreter = directory(test.dir.join("interpreter"), &files);
    if contents(&interpreter).len() < files.len() {
        eprintln!("skipped: names that differ only in case are one file here");
        return;
    }
    let mut command = test.mocked(&["--runner", "sierra"]);
    let out = command.arg("--interpreter").arg(&interpreter).output();
    let out = out.unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    assert!(
        stderr.contains("differ only in case: `AGI`, `agi`"),
        "{stderr}"
    );
    assert!(test.log().is_none());
    test.assert_clean();
}

#[test]
fn an_interpreter_is_for_the_dos_runners() {
    let test = Test::new("sierra options", HELLO);
    for (args, expected) in [
        (&["--runner", "sierra"][..], "--interpreter <PATH>"),
        (&["--runner", "agi16"], "--interpreter <PATH>"),
        (&["--interpreter", "sq2"], "only for `--runner sierra`"),
        (&["--runner", "scumm"], "invalid value 'scumm'"),
    ] {
        let out = test.mocked(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(stderr(&out).contains(expected), "{}", stderr(&out));
    }
    assert!(test.log().is_none());
}

/// Whichever signal stops `qvc`, it stops the runner, which here does not end
/// by itself, and deletes the directory.
#[cfg(unix)]
#[test]
fn an_interruption_stops_the_runner_and_cleans_up() {
    std::thread::scope(|scope| {
        for signal in ["INT", "TERM", "HUP"] {
            scope.spawn(move || interrupt(signal));
        }
    });
}

#[cfg(unix)]
fn interrupt(signal: &str) {
    use std::time::{Duration, Instant};
    let test = Test::new(&format!("interrupted {signal}"), HELLO);
    let mut child = test.mocked(&[]).env("MOCK_WAIT", "1").spawn().unwrap();
    let start = Instant::now();
    while test.log().is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(std::fs::read_dir(&test.temporary).unwrap().count(), 1);
    let sent = Command::new("kill")
        .args([format!("-{signal}"), child.id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(130), "{signal}");
    assert!(start.elapsed() < Duration::from_secs(40), "{signal}");
    test.assert_clean();
}

/// A wrapper that becomes the runner with `exec`, as the README asks, is
/// stopped like the runner itself.
#[cfg(unix)]
#[test]
fn an_interruption_stops_a_wrapped_runner() {
    use std::os::unix::fs::PermissionsExt;
    let test = Test::new("wrapped", HELLO);
    let wrapper = test.dir.join("wrapper");
    let pid = test.dir.join("pid");
    let script = format!(
        "#!/bin/sh\necho $$ > '{}'\nexec '{}' \"$@\"\n",
        pid.display(),
        mock().display()
    );
    std::fs::write(&wrapper, script).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = test.command(&[]);
    command.arg("--runner-path").arg(&wrapper);
    let mut child = command.env("MOCK_WAIT", "1").spawn().unwrap();
    let start = std::time::Instant::now();
    while test.log().is_none() {
        assert!(start.elapsed().as_secs() < 20, "did not start");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let runs = |pid: &str| {
        let out = Command::new("kill").args(["-0", pid]).output().unwrap();
        out.status.success()
    };
    let pid = std::fs::read_to_string(&pid).unwrap();
    assert!(runs(pid.trim()));
    let sent = Command::new("kill").arg(child.id().to_string()).status();
    assert!(sent.unwrap().success());
    assert_eq!(child.wait().unwrap().code(), Some(130));
    assert!(!runs(pid.trim()));
    test.assert_clean();
}

/// Only the player's own account can read the game while it runs.
#[cfg(unix)]
#[test]
fn the_temporary_directory_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let test = Test::new("private", HELLO);
    let mut child = test.mocked(&[]).env("MOCK_WAIT", "1").spawn().unwrap();
    let start = std::time::Instant::now();
    while test.log().is_none() && start.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let entry = std::fs::read_dir(&test.temporary).unwrap().next();
    let mode = entry.map(|entry| entry.unwrap().metadata().unwrap().permissions().mode());
    let sent = Command::new("kill").arg(child.id().to_string()).status();
    assert!(sent.unwrap().success());
    child.wait().unwrap();
    assert_eq!(mode.map(|mode| mode & 0o777), Some(0o700));
}

/// User settings with the mock for ScummVM and DOSBox-X, and interpreters in
/// the home directory.
fn whole_user_settings(test: &Test) -> String {
    directory(
        test.home().join("sq2"),
        &["SIERRA.COM", "AGI", "AGIDATA.OVL"],
    );
    std::fs::write(test.home().join("agi16.exe"), dos_program()).unwrap();
    let mock = mock().display();
    format!(
        "[run.scummvm]\nrunner_path = '{mock}'\n\
         [run.sierra]\ninterpreter = '~/sq2'\nrunner_path = '{mock}'\n\
         [run.agi16]\ninterpreter = '~/agi16.exe'\nrunner_path = '{mock}'\n"
    )
}

/// The command line wins over the project, which wins over the user.
#[test]
fn settings_have_an_order() {
    let test = Test::new("settings", HELLO);
    let paths = whole_user_settings(&test);
    let (scummvm, sierra, agi16) = ("--auto-detect", "SIERRA", "call PLAY.BAT");
    let user_agi16 = "[run]\nrunner = 'agi16'\nwindowed = true\n";
    for (user, project, args, start, full) in [
        ("", "", &[][..], scummvm, true),
        (user_agi16, "", &[], agi16, false),
        (user_agi16, "[fmt]\nmax_width = 7", &[], agi16, false),
        (user_agi16, "[run]\nrunner = 'sierra'", &[], sierra, false),
        (user_agi16, "[run]\nwindowed = false", &[], agi16, true),
        (
            "",
            "[run]\nrunner = 'sierra'\nwindowed = true",
            &[],
            sierra,
            false,
        ),
        (
            user_agi16,
            "",
            &["--runner", "sierra", "--fullscreen"],
            sierra,
            true,
        ),
        (
            "",
            "[run]\nrunner = 'agi16'",
            &["--runner", "scummvm", "--windowed"],
            scummvm,
            false,
        ),
    ] {
        test.user_settings(&format!("{user}{paths}"));
        test.project_settings(project);
        let out = test.command(args).env("MOCK_AGI16", "0").output().unwrap();
        let case = format!("{user:?} {project:?} {args:?}");
        assert!(out.status.success(), "{case}: {}", stderr(&out));
        let log = test.log().unwrap();
        assert!(log.contains(&start.to_string()), "{case}: {log:?}");
        let is_full = ["-fullscreen", "--fullscreen"]
            .iter()
            .any(|option| log.contains(&option.to_string()));
        assert_eq!(is_full, full, "{case}");
        test.assert_clean();
        std::fs::remove_file(test.dir.join("log")).unwrap();
    }
}

/// Paths on the command line win over the user's, which here lead nowhere.
#[test]
fn paths_can_be_given_instead_of_the_users() {
    let test = Test::new("settings paths", HELLO);
    let nowhere = "interpreter = '~/none'\nrunner_path = '~/none'\n";
    test.user_settings(&format!("[run.sierra]\n{nowhere}"));
    let mut command = sierra(&test);
    let out = command.arg("--runner-path").arg(mock()).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(test.log().is_some());
    // Without them, the user's are used.
    let out = test.command(&["--runner", "sierra"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("none"), "{}", stderr(&out));
}

/// A project can be someone else's, and must not choose what is run.
#[test]
fn a_project_cannot_choose_the_program() {
    let test = Test::new("settings project", HELLO);
    let own = test.user_settings("");
    test.project_settings(&whole_user_settings(&test));
    let out = test.command(&[]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = stderr(&out);
    assert!(stderr.contains("cannot set `scummvm`"), "{stderr}");
    assert!(stderr.contains(&*own.to_string_lossy()), "{stderr}");
    assert!(test.log().is_none());
    test.assert_clean();
}

#[test]
fn settings_with_errors_are_reported() {
    let test = Test::new("settings errors", HELLO);
    test.user_settings("[run]\nwindowed = 1");
    test.project_settings("[run]\nrunner = 'x'");
    let out = test.mocked(&[]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    // Those of both files.
    let shown = stderr(&out);
    assert!(shown.contains("`windowed` must be"), "{shown}");
    assert!(shown.contains("`runner` must be"), "{shown}");
    assert!(test.log().is_none());

    // Where a runner without an interpreter was set.
    test.user_settings("");
    test.project_settings("[run]\nrunner = 'sierra'");
    let out = test.mocked(&[]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let shown = stderr(&out);
    assert!(shown.contains("the runner `sierra`, set in `"), "{shown}");
    assert!(shown.contains("--interpreter <PATH>"), "{shown}");
    assert!(test.log().is_none());
}

/// Compiling reads neither file, whichever has errors.
#[test]
fn settings_are_only_for_run() {
    let test = Test::new("settings unused", HELLO);
    let output = test.dir.join("output");
    let output = output.to_str().unwrap();
    let (valid, invalid) = ("[run]\nwindowed = true", "[run]\nwindowed = 1");
    for (user, project) in [(invalid, valid), (valid, invalid)] {
        test.user_settings(user);
        test.project_settings(project);
        for mode in [&["--check"][..], &["--force", "--output", output]] {
            let out = test.qvc(mode).output().unwrap();
            assert!(out.status.success(), "{mode:?}: {}", stderr(&out));
            assert!(out.stderr.is_empty(), "{mode:?}: {}", stderr(&out));
        }
        // They are where `--run` finds them.
        let out = test.mocked(&[]).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr(&out).contains("`windowed` must be"));
    }
    assert!(test.log().is_none());
}

/// On macOS, a home directory that is not absolute has no settings to read.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_relative_home_directory_is_not_used() {
    let test = Test::new("settings relative", HELLO);
    test.user_settings("[run.scummvm]\nrunner_path = '~/scummvm'");
    // What would be found from the current directory.
    let program = test.home().join("scummvm");
    std::fs::copy(mock(), program).unwrap();
    let mut command = test.command(&[]);
    command.current_dir(&test.dir);
    let out = command
        .env("HOME", "home")
        .env("USERPROFILE", "home")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let shown = stderr(&out);
    assert!(shown.contains("home directory is not known"), "{shown}");
    assert!(test.log().is_none());
}

/// The nearest `qv.toml` can be the user's own, which may give paths.
#[test]
fn a_game_beside_the_users_settings_can_be_played() {
    let test = Test::new("settings beside", HELLO);
    let settings = test.user_settings(&whole_user_settings(&test));
    let game = settings.with_file_name("game.qv");
    std::fs::copy(&test.game, &game).unwrap();
    let test = Test { game, ..test };
    let out = test.command(&[]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(test.log().is_some());
}
