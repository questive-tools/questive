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

/// Every Questive source file in a chapter, including the files its games
/// import, from subdirectories.
fn all_sources(dir: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources.extend(all_sources(&path));
        } else if path.extension().is_some_and(|ext| ext == "qv") {
            sources.push(path);
        }
    }
    sources.sort();
    sources
}

/// Copies the files in `from`, and in its subdirectories, to `to`, except
/// the chapter's README.
fn copy_tree(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy_tree(&path, &target);
        } else if path.file_name().unwrap() != "README.md" {
            fs::copy(&path, &target).unwrap();
        }
    }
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

/// Each chapter shows the complete source of its games, and of the files
/// they import.
#[test]
fn chapters_show_their_source() {
    for chapter in chapters() {
        let blocks = text_blocks(&chapter);
        for source in all_sources(&chapter) {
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

/// Checks that one of the error examples in a chapter's "Mistakes" section
/// is what `qvc` reports after replacing `from` with `to` in `source`, a
/// source file of the chapter's game, which is the main file.
/// The chapter's other files, including its `art` directory and the files
/// its game imports, are copied along with the source.
fn mistake_matches_qvc(chapter: &str, source: &str, from: &str, to: &str) {
    mistake_in_file_matches_qvc(chapter, source, source, from, to);
}

/// The same, for a mistake made in `file`, which the game whose main file
/// is `source` imports.
fn mistake_in_file_matches_qvc(chapter: &str, source: &str, file: &str, from: &str, to: &str) {
    let chapter = tutorial_dir().join(chapter);
    let text = fs::read_to_string(chapter.join(file))
        .unwrap()
        .replace("\r\n", "\n");
    let broken = text.replace(from, to);
    assert_ne!(broken, text);
    // A chapter may have several mistakes, each checked in its own
    // directory.
    let edit = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (from, to).hash(&mut hasher);
        hasher.finish()
    };
    let dir = scratch(&format!(
        "mistake-{}-{source}-{edit:016x}",
        chapter.file_name().unwrap().to_str().unwrap()
    ));
    copy_tree(&chapter, &dir);
    fs::write(dir.join(file), broken).unwrap();
    let out = qvc(&dir, &["--check", source]);
    assert_eq!(out.status.code(), Some(1));

    let stderr = String::from_utf8(out.stderr).unwrap();
    let shown: Vec<String> = text_blocks(&chapter)
        .into_iter()
        .filter(|block| block.starts_with("error:"))
        .collect();
    assert!(
        shown.contains(&stderr),
        "{} does not show this error:\n{stderr}",
        chapter.join("README.md").display()
    );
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

/// The bare `$` shown in chapter 5's "Mistakes" section is what `qvc`
/// reports.
#[test]
fn bare_dollar_mistake_matches_qvc() {
    mistake_matches_qvc(
        "05-the-turning-tide",
        "island.qv",
        "stands on its headland.\");",
        "stands on its headland. A sign says: boat trips $2.\");",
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

/// The error shown in chapter 8's "Mistakes" section is what `qvc` reports:
/// `$stages` declared after the file that uses it is imported.
#[test]
fn import_order_mistake_matches_qvc() {
    mistake_matches_qvc(
        "08-charting-the-island",
        "island.qv",
        "let $stages = 4;\n\n// The island, with the beach and the cove, and then the caves.\n\
         use world::island;\nuse world::caves;\n",
        "// The island, with the beach and the cove, and then the caves.\n\
         use world::island;\nuse world::caves;\n\nlet $stages = 4;\n",
    );
}

/// Chapter 8's game is chapter 7's, split across files, and a chart. Without
/// the chart, it compiles to chapter 7's files, byte for byte.
#[test]
fn chapter_8_without_its_chart_is_chapter_7() {
    let chapter = tutorial_dir().join("08-charting-the-island");
    let dir = scratch("chapter-8-without-chart");
    copy_tree(&chapter, &dir);
    let main = fs::read_to_string(dir.join("island.qv"))
        .unwrap()
        .replace("\r\n", "\n");
    let without = main.replace("use world::chart;\n", "");
    assert_ne!(without, main);
    fs::write(dir.join("island.qv"), without).unwrap();
    let out = qvc(&dir, &["island.qv", "-o", "game"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let chapter_7 = tutorial_dir().join("07-into-the-caves");
    let out_dir = scratch("chapter-7-for-chapter-8");
    let out = qvc(&chapter_7, &["island.qv", "-o", out_dir.to_str().unwrap()]);
    assert!(out.status.success());
    let mut names: Vec<_> = fs::read_dir(&out_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    assert!(!names.is_empty());
    for name in names {
        assert_eq!(
            fs::read(dir.join("game").join(&name)).unwrap(),
            fs::read(out_dir.join(&name)).unwrap(),
            "{name:?}"
        );
    }
}

/// Chapter 8's views are chapter 7's, packaged unchanged.
#[test]
fn chapter_8_views_are_packaged_unchanged() {
    views_are_packaged_unchanged(
        "08-charting-the-island",
        &["ego.agv", "crab.agv", "gull.agv"],
    );
}

/// The error shown in chapter 9's "Mistakes" section is what `qvc` reports:
/// words for an unmanaged object.
#[test]
fn unmanaged_words_mistake_matches_qvc() {
    mistake_in_file_matches_qvc(
        "09-a-light-to-carry",
        "island.qv",
        "world/island.qv",
        "unmanaged object crab {\n    view = crab_view;\n}",
        "unmanaged object crab {\n    view = crab_view;\n    words = \"crab\";\n}",
    );
}

/// Chapter 9's views are chapter 8's, packaged unchanged, then the shell's
/// and the candle's.
#[test]
fn chapter_9_views_are_packaged_unchanged() {
    views_are_packaged_unchanged(
        "09-a-light-to-carry",
        &["ego.agv", "crab.agv", "gull.agv", "shell.agv", "candle.agv"],
    );
}

/// The error shown in chapter 10's "Mistakes" section is what `qvc` reports:
/// a sentence that another verb has too.
#[test]
fn ambiguous_sentence_mistake_matches_qvc() {
    mistake_in_file_matches_qvc(
        "10-the-keepers-logbook",
        "island.qv",
        "world/verbs.qv",
        "grammar = \"read <held>\";",
        "grammar = \"read <held>\", \"look at <held>\";",
    );
}

/// Chapter 10's views are chapter 9's, packaged unchanged, then the key's,
/// the chest's and the logbook's.
#[test]
fn chapter_10_views_are_packaged_unchanged() {
    views_are_packaged_unchanged(
        "10-the-keepers-logbook",
        &[
            "ego.agv",
            "crab.agv",
            "gull.agv",
            "shell.agv",
            "candle.agv",
            "key.agv",
            "shut_chest.agv",
            "open_chest.agv",
            "logbook.agv",
        ],
    );
}

/// The error shown in chapter 11's "Mistakes" section is what `qvc` reports:
/// an object that gives no value to a property of its trait.
#[test]
fn missing_property_mistake_matches_qvc() {
    mistake_in_file_matches_qvc(
        "11-under-lock-and-key",
        "island.qv",
        "world/lighthouse.qv",
        "    opened_by = latchkey;\n",
        "",
    );
}

/// Chapter 11's views are chapter 10's, packaged unchanged, then the
/// latchkey's.
#[test]
fn chapter_11_views_are_packaged_unchanged() {
    views_are_packaged_unchanged(
        "11-under-lock-and-key",
        &[
            "ego.agv",
            "crab.agv",
            "gull.agv",
            "shell.agv",
            "candle.agv",
            "key.agv",
            "shut_chest.agv",
            "open_chest.agv",
            "logbook.agv",
            "latchkey.agv",
        ],
    );
}

/// The error shown in chapter 12's "Mistakes" section is what `qvc` reports:
/// a second `default` for a verb of the library.
#[test]
fn second_default_mistake_matches_qvc() {
    let grammar = "    grammar = \"climb <object>\", \"go up <object>\", \"go down <object>\";\n";
    let default = "\n    default {\n        print(\"You can't climb that.\");\n    }\n";
    mistake_in_file_matches_qvc(
        "12-off-the-shelf",
        "island.qv",
        "world/verbs.qv",
        grammar,
        &format!("{grammar}{default}"),
    );
}

/// Chapter 12's views are chapter 11's, packaged unchanged.
#[test]
fn chapter_12_views_are_packaged_unchanged() {
    views_are_packaged_unchanged(
        "12-off-the-shelf",
        &[
            "ego.agv",
            "crab.agv",
            "gull.agv",
            "shell.agv",
            "candle.agv",
            "key.agv",
            "shut_chest.agv",
            "open_chest.agv",
            "logbook.agv",
            "latchkey.agv",
        ],
    );
}

/// The library's source in chapter 12's text is what the library has.
#[test]
fn chapter_12_shows_the_librarys_source() {
    let library = include_str!("../std/traits/openable.qv").replace("\r\n", "\n");
    let shown = text_blocks(&tutorial_dir().join("12-off-the-shelf"))
        .into_iter()
        .filter(|block| block.starts_with("    //"));
    let mut blocks = 0;
    for block in shown {
        assert!(library.contains(&block), "{block}");
        blocks += 1;
    }
    assert_eq!(blocks, 2);
}

/// The error shown in chapter 13's "Mistakes" section is what `qvc` reports:
/// a managed object cannot walk.
#[test]
fn managed_walk_mistake_matches_qvc() {
    mistake_in_file_matches_qvc(
        "13-a-word-with-the-locals",
        "island.qv",
        "world/crab.qv",
        "drawn_crab.walk_to(132, 158);\n                if",
        "crab.walk_to(132, 158);\n                if",
    );
}

/// Chapter 13's views are chapter 12's, packaged unchanged, then the
/// oilcan's.
#[test]
fn chapter_13_views_are_packaged_unchanged() {
    views_are_packaged_unchanged(
        "13-a-word-with-the-locals",
        &[
            "ego.agv",
            "crab.agv",
            "gull.agv",
            "shell.agv",
            "candle.agv",
            "key.agv",
            "shut_chest.agv",
            "open_chest.agv",
            "logbook.agv",
            "latchkey.agv",
            "oilcan.agv",
        ],
    );
}

/// The error shown in chapter 14's "Mistakes" section is what `qvc` reports:
/// a verb whose sentences name different objects.
#[test]
fn shorter_sentence_mistake_matches_qvc() {
    mistake_in_file_matches_qvc(
        "14-a-light-in-the-dark",
        "island.qv",
        "world/verbs.qv",
        "grammar = \"light <object> with <held>\";",
        "grammar = \"light <object> with <held>\", \"light <object>\";",
    );
}

/// Chapter 14's views are chapter 13's, packaged unchanged.
#[test]
fn chapter_14_views_are_packaged_unchanged() {
    views_are_packaged_unchanged(
        "14-a-light-in-the-dark",
        &[
            "ego.agv",
            "crab.agv",
            "gull.agv",
            "shell.agv",
            "candle.agv",
            "key.agv",
            "shut_chest.agv",
            "open_chest.agv",
            "logbook.agv",
            "latchkey.agv",
            "oilcan.agv",
        ],
    );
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

/// The visual and priority screens an AGI picture draws, for the commands
/// the tutorial's pictures use: colours (`F0` to `F3`), absolute lines
/// (`F6`) and fills (`F8`), with a solid pen. It follows the interpreter's
/// rules: lines are drawn on whichever screens are enabled, and a fill
/// floods the white area of the visual screen if it is enabled, or the
/// empty area (priority 4) of the priority screen if only that is.
fn screens(data: &[u8]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    const WHITE: u8 = 15;
    const EMPTY: u8 = 4;
    let mut visual = vec![vec![WHITE; 160]; 168];
    let mut priority = vec![vec![EMPTY; 160]; 168];
    let (mut colour, mut pri): (Option<u8>, Option<u8>) = (None, None);
    let plot = |visual: &mut Vec<Vec<u8>>,
                priority: &mut Vec<Vec<u8>>,
                colour: Option<u8>,
                pri: Option<u8>,
                x: usize,
                y: usize| {
        if let Some(c) = colour {
            visual[y][x] = c;
        }
        if let Some(p) = pri {
            priority[y][x] = p;
        }
    };
    let mut i = 0;
    while data[i] != 0xFF {
        let command = data[i];
        let mut j = i + 1;
        while data[j] < 0xF0 {
            j += 1;
        }
        let args = &data[i + 1..j];
        let points: Vec<(usize, usize)> = args
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| (usize::from(x), usize::from(y)))
            .collect();
        match command {
            0xF0 => colour = Some(args[0]),
            0xF1 => colour = None,
            0xF2 => pri = Some(args[0]),
            0xF3 => pri = None,
            0xF6 => {
                if let [only] = points[..] {
                    plot(&mut visual, &mut priority, colour, pri, only.0, only.1);
                }
                for pair in points.windows(2) {
                    let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
                    let (dx, dy) = (x1.abs_diff(x2), y1.abs_diff(y2));
                    let count = dx.max(dy);
                    let (mut ex, mut ey) = if dx > dy {
                        (0, count / 2)
                    } else {
                        (count / 2, 0)
                    };
                    let (mut x, mut y) = (x1, y1);
                    plot(&mut visual, &mut priority, colour, pri, x, y);
                    for _ in 0..count {
                        ey += dy;
                        if ey >= count {
                            ey -= count;
                            y = if y2 >= y1 { y + 1 } else { y - 1 };
                        }
                        ex += dx;
                        if ex >= count {
                            ex -= count;
                            x = if x2 >= x1 { x + 1 } else { x - 1 };
                        }
                        plot(&mut visual, &mut priority, colour, pri, x, y);
                    }
                }
            }
            0xF8 => {
                for &(x, y) in &points {
                    let on_visual = colour.is_some();
                    if colour == Some(WHITE) || (!on_visual && pri.is_none_or(|p| p == EMPTY)) {
                        continue;
                    }
                    let empty =
                        |visual: &Vec<Vec<u8>>, priority: &Vec<Vec<u8>>, x: usize, y: usize| {
                            if on_visual {
                                visual[y][x] == WHITE
                            } else {
                                priority[y][x] == EMPTY
                            }
                        };
                    let mut stack = vec![(x, y)];
                    while let Some((x, y)) = stack.pop() {
                        if x >= 160 || y >= 168 || !empty(&visual, &priority, x, y) {
                            continue;
                        }
                        plot(&mut visual, &mut priority, colour, pri, x, y);
                        stack.extend([
                            (x + 1, y),
                            (x.wrapping_sub(1), y),
                            (x, y + 1),
                            (x, y.wrapping_sub(1)),
                        ]);
                    }
                }
            }
            other => panic!("unsupported picture command {other:02X}"),
        }
        i = j;
    }
    (visual, priority)
}

fn chapter_7_priority(picture: &str) -> Vec<Vec<u8>> {
    let path = tutorial_dir().join("07-into-the-caves/art").join(picture);
    screens(&fs::read(path).unwrap()).1
}

/// Each lit picture in chapter 7 and its dark version have the same
/// priority and control screen, so `ego` can walk in the same places in
/// both, and stands in the same place when one replaces the other.
#[test]
fn chapter_7_dark_pictures_have_the_same_geometry() {
    for (lit, dark) in [
        ("cave_mouth.agp", "dark_cave_mouth.agp"),
        ("underground_pool.agp", "dark_underground_pool.agp"),
    ] {
        assert!(
            chapter_7_priority(lit) == chapter_7_priority(dark),
            "{lit} and {dark} have different priority screens"
        );
    }
}

/// The places `ego`'s feet can reach on a priority screen from `seeds`:
/// below the horizon, at row 36, and not on a block line (priority 0).
/// `ego` is treated as a single pixel, which is enough to find a block line
/// in the way.
fn reachable(priority: &[Vec<u8>], seeds: &[(usize, usize)]) -> Vec<Vec<bool>> {
    let walkable = |x: usize, y: usize| x < 160 && (37..168).contains(&y) && priority[y][x] != 0;
    let mut seen = vec![vec![false; 160]; 168];
    let mut stack = seeds.to_vec();
    while let Some((x, y)) = stack.pop() {
        if !walkable(x, y) || seen[y][x] {
            continue;
        }
        seen[y][x] = true;
        stack.extend([(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y - 1)]);
    }
    seen
}

/// The rows reached in column `x`.
fn rows_at(seen: &[Vec<bool>], x: usize) -> Vec<usize> {
    (0..168).filter(|&y| seen[y][x]).collect()
}

/// `ego` keeps its row when it walks off the left or right edge of a room
/// into the next. Following it from its starting place on the beach,
/// through the cove and the cave mouth to the pool, and back, every row it
/// can arrive at in the cave mouth must lead on to the passage, and every
/// row it can come out at in the cove must lead back towards the beach.
/// The floors of the cove and the cave mouth must also meet at the same
/// height, with the rows just below clear straight across: on #87, the
/// block line along the foot of the cliff in the cove sloped down, and
/// stopped `ego` walking straight out of the cave.
#[test]
fn chapter_7_cove_and_cave_mouth_meet() {
    let seeds = |x: usize, rows: &[usize]| -> Vec<(usize, usize)> {
        rows.iter().map(|&y| (x, y)).collect()
    };
    let beach = chapter_7_priority("beach.agp");
    let cove = chapter_7_priority("cove.agp");
    let pool = chapter_7_priority("underground_pool.agp");
    let from_beach = rows_at(&reachable(&beach, &[(80, 140)]), 159);
    let into_cave = rows_at(&reachable(&cove, &seeds(0, &from_beach)), 159);
    assert!(
        !into_cave.is_empty(),
        "ego cannot reach the cave from the beach"
    );
    // The top of the floor at the cove's right edge: the row below the
    // lowest block line there.
    let floor_top = |priority: &[Vec<u8>], x: usize| {
        (0..168)
            .rev()
            .find(|&y| priority[y][x] == 0)
            .expect("a block line")
            + 1
    };
    // Whether `ego` can walk straight along row `y` from one column to
    // another without meeting a block line.
    let clear = |priority: &[Vec<u8>], y: usize, from: usize, to: usize| {
        (from.min(to)..=from.max(to)).all(|x| priority[y][x] != 0)
    };
    let top = floor_top(&cove, 159);
    for mouth in ["cave_mouth.agp", "dark_cave_mouth.agp"] {
        let mouth_priority = chapter_7_priority(mouth);
        // The two rooms' floors meet at the same height, and the rows just
        // below it, where `ego` usually crosses, are clear straight across
        // both: out of the cave to the far side of the cove, and in to the
        // passage.
        assert_eq!(
            floor_top(&mouth_priority, 0),
            top,
            "{mouth} and the cove's floors do not meet"
        );
        for y in top..top + 8 {
            assert!(
                clear(&cove, y, 159, 0),
                "row {y} of the cove is blocked from the cave"
            );
            assert!(
                clear(&mouth_priority, y, 0, 159),
                "row {y} of {mouth} is blocked"
            );
        }
        for &y in &into_cave {
            let on = rows_at(&reachable(&mouth_priority, &[(0, y)]), 159);
            assert!(
                !on.is_empty(),
                "arriving at row {y} of {mouth}, ego cannot reach the passage"
            );
        }
        let into_pool = rows_at(&reachable(&mouth_priority, &seeds(0, &into_cave)), 159);
        let back = rows_at(&reachable(&pool, &seeds(0, &into_pool)), 0);
        let out_of_cave = rows_at(&reachable(&mouth_priority, &seeds(159, &back)), 0);
        assert!(
            !out_of_cave.is_empty(),
            "ego cannot leave {mouth} for the cove"
        );
        for &y in &out_of_cave {
            let on = rows_at(&reachable(&cove, &[(159, y)]), 0);
            assert!(
                !on.is_empty(),
                "leaving {mouth} at row {y}, ego cannot walk back to the beach"
            );
        }
    }
}

/// The FNV-1a hash of every file of a compiled game, with its name, in
/// name order.
fn game_hash(dir: &Path) -> u64 {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for name in names {
        let data = fs::read(dir.join(&name)).unwrap();
        for byte in name.to_str().unwrap().bytes().chain([0]).chain(data) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// The games of the chapters written before M8, whose files M8 must not
/// change, by chapter and source file. A game that changes on purpose
/// needs the change documented, and its hash updated.
const UNCHANGED: &[(&str, &str, u64)] = &[
    ("01-hello-world", "hello.qv", 0x11da_2ae9_9f6b_d6b7),
    ("02-a-room-of-your-own", "island.qv", 0x591b_adc8_5490_7c5d),
    ("03-meet-ego", "island.qv", 0xe19a_121d_2985_2638),
    ("04-a-world-to-explore", "island.qv", 0x2397_b1e8_fcc0_0de4),
    ("05-the-turning-tide", "island.qv", 0xc772_8986_8183_f256),
    ("06-out-of-sight", "island.qv", 0xb658_4f93_08c9_6b82),
    ("07-into-the-caves", "island.qv", 0xbc32_857b_f3b4_fd6d),
    ("08-charting-the-island", "island.qv", 0x379d_9ff9_6029_59b4),
];

#[test]
fn tutorial_games_build_deterministically_and_unchanged() {
    let mut hashes = Vec::new();
    for chapter in chapters() {
        let chapter_name = chapter.file_name().unwrap().to_str().unwrap().to_string();
        for source in sources(&chapter) {
            let file = source.file_name().unwrap().to_str().unwrap().to_string();
            let mut built = Vec::new();
            for run in 0..2 {
                let out_dir = scratch(&format!("{chapter_name}-{file}-{run}"));
                let out = qvc(&chapter, &[&file, "-o", out_dir.to_str().unwrap()]);
                assert!(out.status.success(), "{chapter_name}/{file}");
                built.push(game_hash(&out_dir));
            }
            assert_eq!(
                built[0], built[1],
                "{chapter_name}/{file} differs between builds"
            );
            hashes.push((chapter_name.clone(), file, built[0]));
        }
    }
    for &(chapter, file, expected) in UNCHANGED {
        let found = hashes
            .iter()
            .find(|(c, f, _)| c == chapter && f == file)
            .unwrap_or_else(|| panic!("{chapter}/{file} is not built"));
        assert_eq!(
            found.2, expected,
            "the files of {chapter}/{file} changed: document why, and update its hash"
        );
    }
}
