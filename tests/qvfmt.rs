//! Runs `qvfmt` on files in temporary directories and on standard input.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

const MESSY: &str = "room r{on enter{print(\"Hi\");}}\n";
const TIDY: &str = "room r {\n    on enter {\n        print(\"Hi\");\n    }\n}\n";

fn qvfmt(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qvfmt"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run qvfmt")
}

/// Runs `qvfmt` with `input` on standard input.
fn qvfmt_stdin(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_qvfmt"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run qvfmt");
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

/// A fresh, empty directory for a test.
fn test_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("qvfmt")
        .join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `contents` to `name` in `dir`, dated an hour ago, so that a
/// rewrite would change its modification time.
fn write(dir: &Path, name: &str, contents: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, contents).unwrap();
    let old = SystemTime::now() - Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    path
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The names in a directory, sorted, to show no temporary file is left.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn version_and_help() {
    let dir = test_dir("version");
    let out = qvfmt(&dir, &["--version"]);
    assert!(out.status.success());
    let expected = format!("qvfmt {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    let out = qvfmt(&dir, &["--help"]);
    let help = String::from_utf8_lossy(&out.stdout);
    assert!(help.contains("Usage: qvfmt [OPTIONS] [FILES]..."), "{help}");
    assert!(help.contains("--check"), "{help}");
    assert!(help.contains("--stdin-path <PATH>"), "{help}");
}

#[test]
fn formats_files_in_place() {
    let dir = test_dir("in-place");
    let messy = write(&dir, "messy.qv", MESSY);
    let tidy = write(&dir, "tidy.qv", TIDY);
    let before = modified(&tidy);
    let out = qvfmt(&dir, &["messy.qv", "tidy.qv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    assert_eq!(read(&messy), TIDY);
    // A file already formatted is not written.
    assert_eq!(read(&tidy), TIDY);
    assert_eq!(modified(&tidy), before);
    assert_eq!(names(&dir), ["messy.qv", "tidy.qv"]);
}

#[test]
fn byte_order_marks_and_line_endings_are_dropped() {
    let dir = test_dir("bom");
    let path = dir.join("bom.qv");
    fs::write(&path, "\u{feff}room r {}\r\n").unwrap();
    let out = qvfmt(&dir, &["bom.qv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&path), "room r {}\n");
}

#[test]
fn check_reports_without_writing() {
    let dir = test_dir("check");
    let messy = write(&dir, "messy.qv", MESSY);
    write(&dir, "tidy.qv", TIDY);
    let before = modified(&messy);
    let out = qvfmt(&dir, &["--check", "messy.qv", "tidy.qv"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(stderr(&out), "`messy.qv` is not formatted\n");
    assert_eq!(read(&messy), MESSY);
    assert_eq!(modified(&messy), before);

    let out = qvfmt(&dir, &["--check", "tidy.qv"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty());

    // After formatting, the check passes.
    assert_eq!(qvfmt(&dir, &["messy.qv"]).status.code(), Some(0));
    assert_eq!(
        qvfmt(&dir, &["--check", "messy.qv", "tidy.qv"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn tabs_in_strings_are_kept_and_fail_the_check() {
    let dir = test_dir("tabs");
    let path = write(&dir, "tab.qv", "picture p {\tfile = \"a\tb.agp\"; }\n");
    let out = qvfmt(&dir, &["tab.qv"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(stderr(&out).contains("warning: tab in a string literal"));
    assert!(stderr(&out).contains("tab.qv:1:22"), "{}", stderr(&out));
    assert_eq!(read(&path), "picture p {\n    file = \"a\tb.agp\";\n}\n");
    // The file is formatted as far as it can be, but is not canonical.
    let out = qvfmt(&dir, &["--check", "tab.qv"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("`tab.qv` is not formatted"));
}

#[test]
fn errors_leave_files_unchanged_and_others_formatted() {
    let dir = test_dir("errors");
    let bad = write(&dir, "bad.qv", "room r {{\n");
    let messy = write(&dir, "messy.qv", MESSY);
    let out = qvfmt(&dir, &["bad.qv", "missing.qv", "messy.qv"]);
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("bad.qv:1:9"), "{err}");
    assert!(err.contains("error: cannot read `missing.qv`"), "{err}");
    assert_eq!(read(&bad), "room r {{\n");
    assert_eq!(read(&messy), TIDY);
    // An error outranks a file that is not formatted.
    write(&dir, "messy.qv", MESSY);
    let out = qvfmt(&dir, &["--check", "messy.qv", "bad.qv"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn standard_input_to_standard_output() {
    let out = qvfmt_stdin(&[], MESSY.as_bytes());
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), TIDY);
    assert!(out.stderr.is_empty());

    // With `--check`, nothing is written to standard output.
    let out = qvfmt_stdin(&["--check"], MESSY.as_bytes());
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(stderr(&out), "`<stdin>` is not formatted\n");
    let out = qvfmt_stdin(&["--check"], TIDY.as_bytes());
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());

    // An error writes nothing to standard output, and `--stdin-path` names
    // the input, which need not exist.
    let out = qvfmt_stdin(&["--stdin-path", "world/caves.qv"], b"room r {");
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(
        stderr(&out).contains("world/caves.qv:1:9"),
        "{}",
        stderr(&out)
    );

    // `--stdin-path` is only for standard input.
    let out = qvfmt_stdin(&["--stdin-path", "a.qv", "b.qv"], b"");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn the_same_file_twice_is_formatted_once() {
    let dir = test_dir("twice");
    write(&dir, "messy.qv", MESSY);
    let out = qvfmt(&dir, &["--check", "messy.qv", "./messy.qv", "messy.qv"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stderr(&out), "`messy.qv` is not formatted\n");
}

#[cfg(unix)]
#[test]
fn permissions_are_kept() {
    use std::os::unix::fs::PermissionsExt;
    let dir = test_dir("permissions");
    let path = write(&dir, "messy.qv", MESSY);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(qvfmt(&dir, &["messy.qv"]).status.code(), Some(0));
    assert_eq!(read(&path), TIDY);
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}

#[cfg(unix)]
#[test]
fn private_files_stay_private_under_a_permissive_umask() {
    use std::os::unix::fs::PermissionsExt;
    let dir = test_dir("umask");
    let path = write(&dir, "secret.qv", MESSY);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    // With no umask, a new file would be readable by everyone unless qvfmt
    // creates it privately.
    let out = Command::new("sh")
        .current_dir(&dir)
        .args(["-c", "umask 000 && exec \"$0\" \"$@\""])
        .arg(env!("CARGO_BIN_EXE_qvfmt"))
        .arg("secret.qv")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&path), TIDY);
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(names(&dir), ["secret.qv"]);
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_kept_and_their_targets_formatted() {
    use std::os::unix::fs::symlink;
    let dir = test_dir("links");
    fs::create_dir(dir.join("real")).unwrap();
    let target = write(&dir.join("real"), "game.qv", MESSY);
    // A link to the file, and a link to its directory.
    symlink("real/game.qv", dir.join("link.qv")).unwrap();
    symlink("real", dir.join("linked")).unwrap();

    let out = qvfmt(&dir, &["--check", "link.qv", "linked/game.qv"]);
    assert_eq!(out.status.code(), Some(1));
    // Both names reach one file, which is reported once, by the name given.
    assert_eq!(stderr(&out), "`link.qv` is not formatted\n");

    let out = qvfmt(&dir, &["link.qv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&target), TIDY);
    let link = fs::symlink_metadata(dir.join("link.qv")).unwrap();
    assert!(link.file_type().is_symlink());
    assert_eq!(
        fs::read_link(dir.join("link.qv")).unwrap(),
        Path::new("real/game.qv")
    );
    assert_eq!(names(&dir.join("real")), ["game.qv"]);

    write(&dir.join("real"), "game.qv", MESSY);
    let out = qvfmt(&dir, &["linked/game.qv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&target), TIDY);
    assert!(
        fs::symlink_metadata(dir.join("linked"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn hard_linked_files_are_not_rewritten() {
    let dir = test_dir("hard-links");
    let path = write(&dir, "game.qv", MESSY);
    fs::hard_link(&path, dir.join("other.qv")).unwrap();
    let out = qvfmt(&dir, &["game.qv"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("error: cannot rewrite `game.qv`, which has 2 hard links"),
        "{}",
        stderr(&out)
    );
    assert_eq!(read(&path), MESSY);
    assert_eq!(read(&dir.join("other.qv")), MESSY);
    // It can still be checked.
    assert_eq!(qvfmt(&dir, &["--check", "game.qv"]).status.code(), Some(1));
    // A hard-linked file that is already formatted is no error.
    fs::write(&path, TIDY).unwrap();
    assert_eq!(qvfmt(&dir, &["game.qv"]).status.code(), Some(0));
}

/// A statement 48 columns wide in its handler, wrapped at 40 but not at
/// the default width.
const LONG: &str =
    "room r {\n    on enter {\n        ego.move_to(underground_pool, 110, 150);\n    }\n}\n";
const LONG_AT_40: &str = "room r {\n    on enter {\n        ego.move_to(\n            \
                          underground_pool,\n            110,\n            150\n        );\n    \
                          }\n}\n";

#[test]
fn the_nearest_qv_toml_sets_the_width() {
    let dir = test_dir("config");
    fs::create_dir_all(dir.join("game/world")).unwrap();
    fs::create_dir_all(dir.join("other")).unwrap();
    write(
        &dir.join("game"),
        "qv.toml",
        "[fmt]\nmax_width = 40\n\n[lint]\nanything = 1\n",
    );
    // A `qv.toml` without `[fmt]` gives the default, not its parent's.
    write(&dir.join("other"), "qv.toml", "[build]\nx = 1\n");
    let top = write(&dir.join("game"), "top.qv", LONG);
    let nested = write(&dir.join("game/world"), "nested.qv", LONG);
    let other = write(&dir.join("other"), "other.qv", LONG);
    let out = qvfmt(
        &dir,
        &["game/top.qv", "game/world/nested.qv", "other/other.qv"],
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&top), LONG_AT_40);
    assert_eq!(read(&nested), LONG_AT_40);
    assert_eq!(read(&other), LONG);
    // `--check` uses the same widths.
    assert_eq!(
        qvfmt(&dir, &["--check", "game/top.qv", "other/other.qv"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn max_width_wins_over_qv_toml() {
    let dir = test_dir("max-width");
    write(&dir, "qv.toml", "[fmt]\nmax_width = 120\n");
    let path = write(&dir, "game.qv", LONG);
    let out = qvfmt(&dir, &["--max-width", "40", "game.qv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&path), LONG_AT_40);
    // With `--max-width`, `qv.toml` is not read, even if it has errors.
    write(&dir, "qv.toml", "[fmt]\nmax_width = 7\n");
    write(&dir, "game.qv", LONG);
    let out = qvfmt(&dir, &["--max-width", "40", "game.qv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // The width given must be from 40 to 1000.
    for width in ["39", "1001", "wide"] {
        let out = qvfmt(&dir, &["--max-width", width, "game.qv"]);
        assert_eq!(out.status.code(), Some(2), "{width}");
    }
    assert_eq!(
        qvfmt(&dir, &["--max-width", "1000", "game.qv"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn errors_in_qv_toml_leave_files_unchanged() {
    let dir = test_dir("bad-config");
    fs::create_dir(dir.join("bad")).unwrap();
    write(
        &dir.join("bad"),
        "qv.toml",
        "[fmt]\nmax_width = 7\nindent = 2\n",
    );
    let one = write(&dir.join("bad"), "one.qv", MESSY);
    let two = write(&dir.join("bad"), "two.qv", MESSY);
    let fine = write(&dir, "fine.qv", MESSY);
    let out = qvfmt(&dir, &["bad/one.qv", "bad/two.qv", "fine.qv"]);
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    // The file's errors are reported once, at their places, and each file
    // that would use it is named.
    assert_eq!(
        err.matches("`max_width` must be from 40 to 1000").count(),
        1,
        "{err}"
    );
    // The file is shown by its path from the current directory, with the
    // platform's separator.
    let config = Path::new("bad").join("qv.toml").display().to_string();
    assert!(err.contains(&format!("{config}:2:13")), "{err}");
    assert!(err.contains("unknown setting `indent` in `[fmt]`"), "{err}");
    assert!(err.contains(&format!("{config}:3:1")), "{err}");
    assert!(
        err.contains(&format!(
            "error: `bad/one.qv` is left unchanged, as `{config}` has errors"
        )),
        "{err}"
    );
    assert!(err.contains("`bad/two.qv` is left unchanged"), "{err}");
    assert_eq!(read(&one), MESSY);
    assert_eq!(read(&two), MESSY);
    assert_eq!(read(&fine), TIDY);
    // Invalid TOML.
    write(&dir.join("bad"), "qv.toml", "[fmt\n");
    let out = qvfmt(&dir, &["--check", "bad/one.qv"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("is not valid TOML"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn standard_input_finds_qv_toml_from_its_path() {
    let dir = test_dir("stdin-config");
    fs::create_dir(dir.join("game")).unwrap();
    write(&dir.join("game"), "qv.toml", "[fmt]\nmax_width = 40\n");
    let run = |cwd: &Path, args: &[&str]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_qvfmt"))
            .current_dir(cwd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(LONG.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
        String::from_utf8(out.stdout).unwrap()
    };
    // Without `--stdin-path`, from the current directory.
    assert_eq!(run(&dir, &[]), LONG);
    assert_eq!(run(&dir.join("game"), &[]), LONG_AT_40);
    // With it, from its directory, whether or not the file exists.
    assert_eq!(run(&dir, &["--stdin-path", "game/new.qv"]), LONG_AT_40);
    assert_eq!(run(&dir.join("game"), &["--stdin-path", "../new.qv"]), LONG);
    // A file in directories not yet made finds its project's `qv.toml`,
    // wherever it is run from.
    fs::create_dir_all(dir.join("elsewhere")).unwrap();
    let new = dir.join("game/new/rooms/beach.qv");
    let new = new.to_str().unwrap();
    assert_eq!(run(&dir, &["--stdin-path", new]), LONG_AT_40);
    assert_eq!(
        run(&dir.join("elsewhere"), &["--stdin-path", new]),
        LONG_AT_40
    );
    assert_eq!(
        run(&dir, &["--stdin-path", "game/new/rooms/beach.qv"]),
        LONG_AT_40
    );
}

#[cfg(unix)]
#[test]
fn a_qv_toml_that_cannot_be_read_is_an_error() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = test_dir("unreadable-config");
    fs::create_dir_all(dir.join("game/locked")).unwrap();
    write(&dir, "qv.toml", "[fmt]\nmax_width = 120\n");
    write(
        &dir.join("game/locked"),
        "real.toml",
        "[fmt]\nmax_width = 40\n",
    );
    symlink("locked/real.toml", dir.join("game/qv.toml")).unwrap();
    let one = write(&dir.join("game"), "one.qv", MESSY);
    let two = write(&dir.join("game"), "two.qv", MESSY);
    let locked = dir.join("game/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // Someone who can read anything, such as root, is not stopped.
    let reachable = fs::metadata(dir.join("game/qv.toml")).is_ok();
    let out = qvfmt(&dir, &["game/one.qv", "game/two.qv"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if reachable {
        return;
    }
    // Not passed over for the `qv.toml` above it: an error, reported once,
    // and the files under it are left unchanged.
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert_eq!(
        err.matches("cannot read `game/qv.toml`").count(),
        1,
        "{err}"
    );
    assert!(err.contains("`game/one.qv` is left unchanged"), "{err}");
    assert!(err.contains("`game/two.qv` is left unchanged"), "{err}");
    assert_eq!(read(&one), MESSY);
    assert_eq!(read(&two), MESSY);

    // A broken link is an error too.
    fs::remove_file(dir.join("game/qv.toml")).unwrap();
    symlink("nowhere.toml", dir.join("game/qv.toml")).unwrap();
    let out = qvfmt(&dir, &["--check", "game/one.qv"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("cannot read `game/qv.toml`"),
        "{}",
        stderr(&out)
    );
}

#[cfg(unix)]
#[test]
fn a_stdin_path_that_cannot_be_looked_at_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let dir = test_dir("stdin-unreadable");
    fs::create_dir_all(dir.join("locked")).unwrap();
    write(&dir, "qv.toml", "[fmt]\nmax_width = 40\n");
    fs::set_permissions(dir.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    let reachable = fs::read_dir(dir.join("locked")).is_ok();
    let out = Command::new(env!("CARGO_BIN_EXE_qvfmt"))
        .current_dir(&dir)
        .args(["--stdin-path", "locked/new/beach.qv"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    fs::set_permissions(dir.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    if reachable {
        return;
    }
    // Not the current directory's `qv.toml` in its place.
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("cannot look for `qv.toml` from"),
        "{}",
        stderr(&out)
    );
}

#[cfg(unix)]
#[test]
fn a_linked_file_uses_its_targets_qv_toml() {
    use std::os::unix::fs::symlink;
    let dir = test_dir("link-config");
    fs::create_dir(dir.join("real")).unwrap();
    write(&dir.join("real"), "qv.toml", "[fmt]\nmax_width = 40\n");
    let target = write(&dir.join("real"), "game.qv", LONG);
    write(&dir, "qv.toml", "[fmt]\nmax_width = 120\n");
    symlink("real/game.qv", dir.join("link.qv")).unwrap();
    let out = qvfmt(&dir, &["link.qv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&target), LONG_AT_40);
}

/// Runs `qvfmt` in `dir` with a home directory of its own, `dir/home`, so
/// that the user's global git excludes do not apply.
fn qvfmt_home(dir: &Path, args: &[&str]) -> Output {
    qvfmt_home_at(dir, &dir.join("home"), args)
}

/// Runs `qvfmt` in `dir` with the home directory `home`.
fn qvfmt_home_at(dir: &Path, home: &Path, args: &[&str]) -> Output {
    fs::create_dir_all(home.join("git")).unwrap();
    Command::new(env!("CARGO_BIN_EXE_qvfmt"))
        .current_dir(dir)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home)
        .args(args)
        .output()
        .expect("run qvfmt")
}

/// A fresh directory for a test that is a git repository of its own, as
/// far as `qvfmt` can tell.
fn repository(test: &str) -> PathBuf {
    let dir = test_dir(test);
    fs::create_dir_all(dir.join(".git/info")).unwrap();
    dir
}

/// The files `--check` names as not formatted, in order.
fn unformatted(out: &Output) -> Vec<String> {
    stderr(out)
        .lines()
        .filter_map(|line| line.strip_suffix("` is not formatted"))
        .map(|line| line.trim_start_matches('`').replace('\\', "/"))
        .collect()
}

#[test]
fn directories_are_searched() {
    let dir = repository("search");
    for sub in ["game/world/deep", "game/art", "empty"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    write(&dir.join("game"), "main.qv", MESSY);
    write(&dir.join("game"), "b.qv", MESSY);
    write(&dir.join("game/world"), "a.qv", MESSY);
    write(&dir.join("game/world/deep"), "z.qv", MESSY);
    let tidy = write(&dir.join("game/world"), "tidy.qv", TIDY);
    // Only `.qv` files are source.
    write(&dir.join("game/art"), "notes.txt", MESSY);
    write(&dir.join("game/art"), "picture.qv.bak", MESSY);
    write(&dir.join("game/art"), "UPPER.QV", MESSY);

    let out = qvfmt_home(&dir, &["--check", "game"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    // In order of names, with each directory where its name falls.
    assert_eq!(
        unformatted(&out),
        [
            "game/b.qv",
            "game/main.qv",
            "game/world/a.qv",
            "game/world/deep/z.qv"
        ]
    );

    let before = modified(&tidy);
    let out = qvfmt_home(&dir, &["game", "empty"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&dir.join("game/world/deep/z.qv")), TIDY);
    assert_eq!(read(&dir.join("game/art/notes.txt")), MESSY);
    assert_eq!(read(&dir.join("game/art/UPPER.QV")), MESSY);
    assert_eq!(modified(&tidy), before);
    let out = qvfmt_home(&dir, &["--check", "."]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    // `.` names its files without `./`.
    write(&dir.join("game"), "main.qv", MESSY);
    assert_eq!(
        unformatted(&qvfmt_home(&dir, &["--check", "."])),
        ["game/main.qv"]
    );
}

#[test]
fn overlapping_inputs_are_handled_once() {
    let dir = repository("overlap");
    fs::create_dir_all(dir.join("game/world")).unwrap();
    write(&dir.join("game"), "main.qv", MESSY);
    write(&dir.join("game/world"), "caves.qv", MESSY);
    let out = qvfmt_home(
        &dir,
        &[
            "--check",
            "game/world/caves.qv",
            "game",
            "game/world",
            "./game",
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    // Each file once, at its first appearance.
    assert_eq!(unformatted(&out), ["game/world/caves.qv", "game/main.qv"]);
}

#[test]
fn what_git_ignores_is_skipped() {
    let dir = repository("ignored");
    for sub in ["build", "game/generated", "game/scratch", "home/git"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    write(&dir, ".gitignore", "/build/\n*.gen.qv\n");
    write(&dir.join("game"), ".gitignore", "generated/\n");
    write(&dir.join(".git/info"), "exclude", "scratch/\n");
    write(&dir.join("home/git"), "ignore", "*.mine.qv\n");
    write(&dir, "main.qv", MESSY);
    for path in [
        "build/out.qv",
        "game/tables.gen.qv",
        "game/generated/x.qv",
        "game/scratch/y.qv",
        "game/notes.mine.qv",
    ] {
        write(&dir, path, MESSY);
    }
    let out = qvfmt_home(&dir, &["--check", "."]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(unformatted(&out), ["main.qv"]);
    // Starting below the top of the repository, its `.gitignore` still
    // applies.
    let out = qvfmt_home_at(&dir.join("game"), &dir.join("home"), &["--check", "."]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));

    // A file or directory named on the command line is used, even if it is
    // ignored, and so is what is in a named directory.
    let out = qvfmt_home(
        &dir,
        &["--check", "game/tables.gen.qv", "build", "game/generated"],
    );
    assert_eq!(
        unformatted(&out),
        ["game/tables.gen.qv", "build/out.qv", "game/generated/x.qv"]
    );
}

#[test]
fn ignore_files_apply_only_in_a_git_repository() {
    // Outside the project's own repository, in the system's directory for
    // temporary files.
    let dir = std::env::temp_dir().join(format!("qvfmt-no-git-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("build")).unwrap();
    write(&dir, ".gitignore", "build/\n");
    write(&dir.join("build"), "out.qv", MESSY);
    let out = qvfmt_home(&dir, &["--check", "."]);
    let found = unformatted(&out);
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found, ["build/out.qv"]);
}

#[test]
fn hidden_entries_are_skipped_unless_named() {
    let dir = repository("hidden");
    fs::create_dir_all(dir.join(".backup")).unwrap();
    write(&dir.join(".backup"), "old.qv", MESSY);
    write(&dir, ".draft.qv", MESSY);
    write(&dir, "main.qv", MESSY);
    let out = qvfmt_home(&dir, &["--check", "."]);
    assert_eq!(unformatted(&out), ["main.qv"]);
    let out = qvfmt_home(&dir, &["--check", ".backup", ".draft.qv"]);
    assert_eq!(unformatted(&out), [".backup/old.qv", ".draft.qv"]);
}

#[test]
fn each_file_found_uses_its_own_qv_toml() {
    let dir = repository("found-config");
    fs::create_dir_all(dir.join("narrow")).unwrap();
    write(&dir.join("narrow"), "qv.toml", "[fmt]\nmax_width = 40\n");
    let narrow = write(&dir.join("narrow"), "game.qv", LONG);
    let wide = write(&dir, "game.qv", LONG);
    let out = qvfmt_home(&dir, &["."]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(read(&narrow), LONG_AT_40);
    assert_eq!(read(&wide), LONG);
}

#[test]
fn a_misformatted_file_deep_in_a_tree_fails_the_check() {
    let dir = repository("deep-check");
    fs::create_dir_all(dir.join("a/b/c/d")).unwrap();
    write(&dir.join("a"), "top.qv", TIDY);
    let deep = write(&dir.join("a/b/c/d"), "deep.qv", MESSY);
    let before = modified(&deep);
    let out = qvfmt_home(&dir, &["--check", "."]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(unformatted(&out), ["a/b/c/d/deep.qv"]);
    assert_eq!(read(&deep), MESSY);
    assert_eq!(modified(&deep), before);
    assert_eq!(qvfmt_home(&dir, &["."]).status.code(), Some(0));
    assert_eq!(qvfmt_home(&dir, &["--check", "."]).status.code(), Some(0));
}

#[cfg(unix)]
#[test]
fn symbolic_links_found_are_skipped() {
    use std::os::unix::fs::symlink;
    let dir = repository("found-links");
    fs::create_dir_all(dir.join("game")).unwrap();
    fs::create_dir_all(dir.join("outside")).unwrap();
    write(&dir.join("game"), "main.qv", MESSY);
    write(&dir.join("outside"), "far.qv", MESSY);
    // Links to a file in the tree, a file and a directory outside it, and
    // a parent directory, which would loop if it were followed.
    symlink("main.qv", dir.join("game/again.qv")).unwrap();
    symlink("../outside/far.qv", dir.join("game/far.qv")).unwrap();
    symlink("../outside", dir.join("game/away")).unwrap();
    symlink("..", dir.join("game/up")).unwrap();
    let out = qvfmt_home(&dir, &["--check", "game"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert_eq!(unformatted(&out), ["game/main.qv"]);
    // A link named on the command line, to a directory, is followed.
    symlink("outside", dir.join("linked")).unwrap();
    let out = qvfmt_home(&dir, &["--check", "linked"]);
    assert_eq!(unformatted(&out), ["linked/far.qv"]);
}

#[cfg(unix)]
#[test]
fn unreadable_directories_are_errors() {
    use std::os::unix::fs::PermissionsExt;
    let dir = repository("unreadable");
    fs::create_dir_all(dir.join("locked")).unwrap();
    write(&dir.join("locked"), "secret.qv", MESSY);
    let open = write(&dir, "open.qv", MESSY);
    fs::set_permissions(dir.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    // Someone who can read anything, such as root, is not stopped.
    let readable = fs::read_dir(dir.join("locked")).is_ok();
    let out = qvfmt_home(&dir, &["."]);
    fs::set_permissions(dir.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    if readable {
        return;
    }
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("locked"), "{}", stderr(&out));
    // The search goes on past it.
    assert_eq!(read(&open), TIDY);
}
