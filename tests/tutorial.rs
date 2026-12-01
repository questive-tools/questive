//! Builds the tutorial games in `docs/tutorial`, and checks that the
//! chapters show their real source and diagnostics.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn tutorial_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/tutorial")
}

/// The chapter directories, in order.
fn chapters() -> Vec<PathBuf> {
    let mut chapters: Vec<PathBuf> = fs::read_dir(tutorial_dir())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    chapters.sort();
    assert!(!chapters.is_empty());
    chapters
}

/// The Questive source files in a chapter.
fn sources(chapter: &Path) -> Vec<PathBuf> {
    let mut sources: Vec<PathBuf> = fs::read_dir(chapter)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "qv"))
        .collect();
    sources.sort();
    sources
}

/// The contents of the chapter README's ```text code blocks.
fn text_blocks(chapter: &Path) -> Vec<String> {
    let readme = fs::read_to_string(chapter.join("README.md")).unwrap();
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in readme.lines() {
        match &mut current {
            None if line == "```text" => current = Some(String::new()),
            Some(block) if line == "```" => {
                blocks.push(std::mem::take(block));
                current = None;
            }
            Some(block) => {
                block.push_str(line);
                block.push('\n');
            }
            None => {}
        }
    }
    blocks
}

/// Runs `qvc` in `dir`.
fn qvc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run qvc")
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("tutorial")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn every_tutorial_game_compiles() {
    for chapter in chapters() {
        let sources = sources(&chapter);
        assert!(!sources.is_empty(), "{} has no .qv file", chapter.display());
        for source in sources {
            let name = format!(
                "{}-{}",
                chapter.file_name().unwrap().to_str().unwrap(),
                source.file_stem().unwrap().to_str().unwrap()
            );
            let out_dir = scratch(&name);
            let out = qvc(
                &chapter,
                &[
                    source.file_name().unwrap().to_str().unwrap(),
                    "-o",
                    out_dir.to_str().unwrap(),
                ],
            );
            assert!(
                out.status.success() && out.stderr.is_empty(),
                "{}:\n{}",
                source.display(),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(out_dir.join("VOL.0").exists());
        }
    }
}

/// Each chapter shows the complete source of its games.
#[test]
fn chapters_show_their_source() {
    for chapter in chapters() {
        let blocks = text_blocks(&chapter);
        for source in sources(&chapter) {
            // text_blocks yields LF lines; a Windows checkout may give the
            // source CRLF line endings.
            let text = fs::read_to_string(&source).unwrap().replace("\r\n", "\n");
            assert!(
                blocks.contains(&text),
                "{} does not show {} exactly",
                chapter.join("README.md").display(),
                source.display()
            );
        }
    }
}

/// Chapter 1's game is the Hello World verified on Sierra's interpreter
/// and ScummVM, so it must compile to the same files.
#[test]
fn hello_world_matches_the_verified_output() {
    let chapter = tutorial_dir().join("01-hello-world");
    let out_dir = scratch("hello-golden");
    let out = qvc(&chapter, &["hello.qv", "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success());
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/hello");
    for entry in fs::read_dir(&golden).unwrap() {
        let name = entry.unwrap().file_name();
        assert_eq!(
            fs::read(out_dir.join(&name)).unwrap(),
            fs::read(golden.join(&name)).unwrap(),
            "{name:?}"
        );
    }
}

/// The error shown in chapter 1's "Mistakes" section is what `qvc` reports.
#[test]
fn hello_world_mistake_matches_qvc() {
    let chapter = tutorial_dir().join("01-hello-world");
    let source = fs::read_to_string(chapter.join("hello.qv")).unwrap();
    let broken = source.replace("location = hello;", "location = helo;");
    assert_ne!(broken, source);
    let dir = scratch("hello-mistake");
    fs::write(dir.join("hello.qv"), broken).unwrap();
    let out = qvc(&dir, &["--check", "hello.qv"]);
    assert_eq!(out.status.code(), Some(1));

    let stderr = String::from_utf8(out.stderr).unwrap();
    let shown = text_blocks(&chapter)
        .into_iter()
        .find(|block| block.starts_with("error:"))
        .expect("an error example");
    assert_eq!(stderr, shown);
}
