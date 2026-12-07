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

/// Checks that the error example in a chapter's "Mistakes" section is what
/// `qvc` reports after replacing `from` with `to` in the chapter's game.
/// The chapter's `art` directory, if any, is copied along with the source.
fn mistake_matches_qvc(chapter: &str, source: &str, from: &str, to: &str) {
    let chapter = tutorial_dir().join(chapter);
    let text = fs::read_to_string(chapter.join(source))
        .unwrap()
        .replace("\r\n", "\n");
    let broken = text.replace(from, to);
    assert_ne!(broken, text);
    let dir = scratch(&format!(
        "mistake-{}-{source}",
        chapter.file_name().unwrap().to_str().unwrap()
    ));
    fs::write(dir.join(source), broken).unwrap();
    let art = chapter.join("art");
    if art.is_dir() {
        fs::create_dir(dir.join("art")).unwrap();
        for entry in fs::read_dir(&art).unwrap() {
            let path = entry.unwrap().path();
            fs::copy(&path, dir.join("art").join(path.file_name().unwrap())).unwrap();
        }
    }
    let out = qvc(&dir, &["--check", source]);
    assert_eq!(out.status.code(), Some(1));

    let stderr = String::from_utf8(out.stderr).unwrap();
    let shown = text_blocks(&chapter)
        .into_iter()
        .find(|block| block.starts_with("error:"))
        .expect("an error example");
    assert_eq!(stderr, shown);
}

/// The error shown in chapter 1's "Mistakes" section is what `qvc` reports.
#[test]
fn hello_world_mistake_matches_qvc() {
    mistake_matches_qvc(
        "01-hello-world",
        "hello.qv",
        "location = hello;",
        "location = helo;",
    );
}

/// The error shown in chapter 2's "Mistakes" section is what `qvc` reports.
#[test]
fn island_picture_mistake_matches_qvc() {
    mistake_matches_qvc(
        "02-a-room-of-your-own",
        "island.qv",
        "picture = beach_picture;",
        "picture = beach;",
    );
}

/// Chapter 2's picture was verified on Sierra's interpreter and ScummVM, so
/// it must be packaged unchanged.
#[test]
fn island_picture_is_packaged_unchanged() {
    let chapter = tutorial_dir().join("02-a-room-of-your-own");
    let out_dir = scratch("island-picture");
    let out = qvc(&chapter, &["island.qv", "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success());
    let picture = fs::read(chapter.join("art/beach.agp")).unwrap();
    let volume = fs::read(out_dir.join("VOL.0")).unwrap();
    assert!(volume.ends_with(&picture));
    assert_eq!(fs::read(out_dir.join("PICDIR")).unwrap().len(), 3);
}

/// The error shown in chapter 3's "Mistakes" section is what `qvc` reports.
#[test]
fn ego_position_mistake_matches_qvc() {
    mistake_matches_qvc("03-meet-ego", "island.qv", "y = 140;", "y = 30;");
}

/// Chapter 3's picture and view were verified on Sierra's interpreter and
/// ScummVM, so they must be packaged unchanged: logics, then the picture,
/// then the view.
#[test]
fn ego_view_and_picture_are_packaged_unchanged() {
    let chapter = tutorial_dir().join("03-meet-ego");
    let out_dir = scratch("ego-view");
    let out = qvc(&chapter, &["island.qv", "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success());
    let picture = fs::read(chapter.join("art/beach.agp")).unwrap();
    let view = fs::read(chapter.join("art/ego.agv")).unwrap();
    let mut tail = picture.clone();
    tail.extend([0x12, 0x34, 0]);
    tail.extend(u16::try_from(view.len()).unwrap().to_le_bytes());
    tail.extend(&view);
    let volume = fs::read(out_dir.join("VOL.0")).unwrap();
    assert!(volume.ends_with(&tail));
    assert_eq!(fs::read(out_dir.join("VIEWDIR")).unwrap().len(), 3);
}

/// The error shown in chapter 4's "Mistakes" section is what `qvc` reports.
#[test]
fn room_exit_mistake_matches_qvc() {
    mistake_matches_qvc(
        "04-a-world-to-explore",
        "island.qv",
        "    east = cove;",
        "    east = cove_picture;",
    );
}

/// Chapter 4's pictures were verified on Sierra's interpreter and ScummVM,
/// so they must be packaged unchanged, in declaration order, and with no
/// black picture, as both rooms have one.
#[test]
fn room_pictures_are_packaged_unchanged() {
    let chapter = tutorial_dir().join("04-a-world-to-explore");
    let out_dir = scratch("room-pictures");
    let out = qvc(&chapter, &["island.qv", "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success());
    let beach = fs::read(chapter.join("art/beach.agp")).unwrap();
    let cove = fs::read(chapter.join("art/cove.agp")).unwrap();
    let mut pictures = beach;
    pictures.extend([0x12, 0x34, 0]);
    pictures.extend(u16::try_from(cove.len()).unwrap().to_le_bytes());
    pictures.extend(&cove);
    let volume = fs::read(out_dir.join("VOL.0")).unwrap();
    let start = volume
        .windows(pictures.len())
        .position(|window| window == pictures.as_slice());
    assert!(start.is_some());
    assert_eq!(fs::read(out_dir.join("PICDIR")).unwrap().len(), 6);
    assert_eq!(fs::read(out_dir.join("LOGDIR")).unwrap().len(), 9);
}

/// The error shown in chapter 5's "Mistakes" section is what `qvc` reports.
#[test]
fn immutable_binding_mistake_matches_qvc() {
    mistake_matches_qvc(
        "05-the-turning-tide",
        "island.qv",
        "var $tide = 0;",
        "let $tide = 0;",
    );
}

/// Checks that `chapter`'s views, the files in `views`, are packaged
/// unchanged at the end of the volume, in that order.
fn views_are_packaged_unchanged(chapter: &str, views: &[&str]) {
    let chapter_dir = tutorial_dir().join(chapter);
    let out_dir = scratch(&format!("views-{chapter}"));
    let out = qvc(
        &chapter_dir,
        &["island.qv", "-o", out_dir.to_str().unwrap()],
    );
    assert!(out.status.success());
    let mut packaged = Vec::new();
    for (i, view) in views.iter().enumerate() {
        let data = fs::read(chapter_dir.join("art").join(view)).unwrap();
        if i > 0 {
            packaged.extend([0x12, 0x34, 0]);
            packaged.extend(u16::try_from(data.len()).unwrap().to_le_bytes());
        }
        packaged.extend(data);
    }
    let volume = fs::read(out_dir.join("VOL.0")).unwrap();
    assert!(volume.ends_with(&packaged), "{chapter}");
    assert_eq!(
        fs::read(out_dir.join("VIEWDIR")).unwrap().len(),
        3 * views.len()
    );
}

/// Chapter 5's views, `ego`'s and then the crab's, are packaged unchanged
/// at the end of the volume, in declaration order.
#[test]
fn crab_view_is_packaged_unchanged() {
    views_are_packaged_unchanged("05-the-turning-tide", &["ego.agv", "crab.agv"]);
}

/// Chapter 6's views, `ego`'s, the crab's and the gulls', which all six
/// gulls share, are packaged unchanged, in declaration order.
#[test]
fn gull_view_is_packaged_unchanged() {
    views_are_packaged_unchanged("06-out-of-sight", &["ego.agv", "crab.agv", "gull.agv"]);
}

/// The error shown in chapter 6's "Mistakes" section is what `qvc` reports.
#[test]
fn block_scope_mistake_matches_qvc() {
    mistake_matches_qvc(
        "06-out-of-sight",
        "island.qv",
        "                $gulls += $returning;\n            }\n        }",
        "            }\n        }\n        $gulls += $returning;",
    );
}

/// The error shown in chapter 7's "Mistakes" section is what `qvc` reports.
#[test]
fn area_scope_mistake_matches_qvc() {
    mistake_matches_qvc(
        "07-into-the-caves",
        "island.qv",
        "        $tide = ($tide + 1) % $stages;\n",
        "        $tide = ($tide + 1) % $stages;\n        $candle = 3;\n",
    );
}

/// Chapter 7's views are chapter 6's, packaged unchanged.
#[test]
fn chapter_7_views_are_packaged_unchanged() {
    views_are_packaged_unchanged("07-into-the-caves", &["ego.agv", "crab.agv", "gull.agv"]);
}

/// The tutorial's generated art matches the scripts that generate it.
#[test]
fn generated_art_is_up_to_date() {
    let python = ["python3", "python"].into_iter().find(|python| {
        // On Windows, `python3` may be a placeholder that fails.
        Command::new(python)
            .arg("--version")
            .output()
            .is_ok_and(|out| out.status.success())
    });
    let Some(python) = python else {
        eprintln!("skipping: no Python");
        return;
    };
    for chapter in chapters() {
        let art = chapter.join("art");
        if !art.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&art).unwrap() {
            let script = entry.unwrap().path();
            if script.extension().is_none_or(|ext| ext != "py") {
                continue;
            }
            // Each script writes its output next to itself; run a copy in a
            // scratch directory and compare.
            let name = script.file_stem().unwrap().to_str().unwrap();
            let dir = scratch(&format!(
                "art-{}-{name}",
                chapter.file_name().unwrap().to_str().unwrap()
            ));
            let copy = dir.join(script.file_name().unwrap());
            fs::copy(&script, &copy).unwrap();
            let status = Command::new(python).arg("-I").arg(&copy).status().unwrap();
            assert!(status.success(), "{}", script.display());
            for output in fs::read_dir(&dir).unwrap() {
                let output = output.unwrap().path();
                if output == copy {
                    continue;
                }
                let committed = art.join(output.file_name().unwrap());
                assert_eq!(
                    fs::read(&output).unwrap(),
                    fs::read(&committed).unwrap(),
                    "{} is not what {} generates",
                    committed.display(),
                    script.display()
                );
            }
        }
    }
}
