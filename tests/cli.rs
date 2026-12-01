use std::process::{Command, Output};

fn qvc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qvc"))
        .args(args)
        .output()
        .expect("run qvc")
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
    for flag in ["--help", "-h"] {
        let out = qvc(&[flag]);
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("Usage: qvc"));
    }
}

#[test]
fn no_arguments_is_an_error() {
    let out = qvc(&[]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("not implemented yet"), "{stderr}");
    assert!(stderr.contains("Usage: qvc"), "{stderr}");
}

#[test]
fn unrecognized_arguments_are_an_error() {
    let out = qvc(&["hello.qv"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("unrecognized arguments: hello.qv"),
        "{stderr}"
    );
}
