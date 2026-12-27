//! Checks that the script that packages Gull Island refuses anything but the
//! files it expects, so that no interpreter's files can be distributed.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// Runs the script with a compiler that also runs `extra`, a shell command,
/// in the game's directory. Checks that the script fails with `message`, and
/// makes no archive.
#[track_caller]
fn refuses(extra: &str, message: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::tempdir().unwrap();
    let qvc = dir.path().join("qvc");
    let real = env!("CARGO_BIN_EXE_qvc");
    // The script gives the source, -o and the directory.
    let script = format!(
        "#!/bin/sh\nset -e\n'{real}' \"$@\"\nif [ \"$1\" != --version ]; then\n    cd \"$3\"\n    {extra}\nfi\n"
    );
    std::fs::write(&qvc, script).unwrap();
    std::fs::set_permissions(&qvc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = dir.path().join("out");
    let output = Command::new(root.join("packaging/gull-island/build.sh"))
        .args([&qvc, &out])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{extra}");
    assert!(stderr.contains(message), "{extra}: {stderr}");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0, "{extra}");
}

#[test]
fn gull_island_refuses_other_files() {
    refuses("touch AGIDATA.OVL", "unexpected files in the game:");
    refuses("touch .hidden", "unexpected files in the game:");
    refuses("rm SNDDIR", "unexpected files in the game:");
}

#[test]
fn gull_island_refuses_what_is_not_a_file() {
    refuses(
        "rm LOGDIR; mkdir LOGDIR; touch LOGDIR/AGIDATA.OVL",
        "LOGDIR is not a regular file",
    );
    refuses(
        "mv VOL.0 ../volume; ln -s ../volume VOL.0",
        "VOL.0 is not a regular file",
    );
}
