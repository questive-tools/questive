//! Builds the standalone examples in `docs/examples`, and checks that each
//! README shows its game's real source.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The example directories, in order.
fn examples() -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/examples");
    let mut examples: Vec<PathBuf> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    examples.sort();
    assert!(!examples.is_empty());
    examples
}

/// The Questive source files in an example.
fn sources(example: &Path) -> Vec<PathBuf> {
    let mut sources: Vec<PathBuf> = fs::read_dir(example)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "qv"))
        .collect();
    sources.sort();
    assert!(!sources.is_empty(), "{} has no .qv file", example.display());
    sources
}

/// Compiles an example's game into a fresh directory, which is returned.
/// Each test passes its own `test` name, so tests running at once never
/// share a directory.
fn compile(test: &str, example: &Path, source: &Path) -> PathBuf {
    let out_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("examples")
        .join(test)
        .join(format!(
            "{}-{}",
            example.file_name().unwrap().to_str().unwrap(),
            source.file_stem().unwrap().to_str().unwrap()
        ));
    let _ = fs::remove_dir_all(&out_dir);
    let out = Command::new(env!("CARGO_BIN_EXE_qvc"))
        .current_dir(example)
        .args([
            source.file_name().unwrap().to_str().unwrap(),
            "-o",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run qvc");
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "{}:\n{}",
        source.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    out_dir
}

#[test]
fn every_example_compiles_without_warnings() {
    for example in examples() {
        for source in sources(&example) {
            assert!(compile("all", &example, &source).join("VOL.0").exists());
        }
    }
}

#[test]
fn examples_show_their_source() {
    for example in examples() {
        let readme = fs::read_to_string(example.join("README.md"))
            .unwrap()
            .replace("\r\n", "\n");
        for source in sources(&example) {
            let text = fs::read_to_string(&source).unwrap().replace("\r\n", "\n");
            assert!(
                readme.contains(&format!("```text\n{text}```\n")),
                "{} does not show {} exactly",
                example.join("README.md").display(),
                source.display()
            );
        }
    }
}

/// A view's cels, by loop: each cel's rows of pixels, `None` where it is
/// transparent.
type Cels = Vec<Vec<Vec<Vec<Option<u8>>>>>;

/// Decodes an AGI view's cels, checking that none is stored mirrored.
fn cels(view: &[u8]) -> Cels {
    let word = |at: usize| usize::from(u16::from_le_bytes([view[at], view[at + 1]]));
    (0..usize::from(view[2]))
        .map(|lp| {
            let start = word(5 + 2 * lp);
            (0..usize::from(view[start]))
                .map(|cel| {
                    let mut at = start + word(start + 1 + 2 * cel);
                    let (width, height) = (usize::from(view[at]), usize::from(view[at + 1]));
                    assert_eq!(view[at + 2] & 0x80, 0, "loop {lp}, cel {cel} is mirrored");
                    let transparent = view[at + 2] & 0x0F;
                    at += 3;
                    (0..height)
                        .map(|_| {
                            let mut row = Vec::new();
                            while view[at] != 0 {
                                let (colour, len) = (view[at] >> 4, usize::from(view[at] & 0x0F));
                                row.extend(std::iter::repeat_n(
                                    (colour != transparent).then_some(colour),
                                    len,
                                ));
                                at += 1;
                            }
                            at += 1;
                            row.resize(width, None);
                            row
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// Compiles the game `source` of an example, and decodes its views.
fn views(test: &str, example: &str, source: &str) -> Vec<Cels> {
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("docs/examples")
        .join(example);
    let out_dir = compile(test, &example, &example.join(source));
    let volume = fs::read(out_dir.join("VOL.0")).unwrap();
    let viewdir = fs::read(out_dir.join("VIEWDIR")).unwrap();
    viewdir
        .chunks(3)
        .map(|entry| {
            let at = usize::from(entry[0] & 0x0F) << 16
                | usize::from(entry[1]) << 8
                | usize::from(entry[2]);
            let len = usize::from(u16::from_le_bytes([volume[at + 3], volume[at + 4]]));
            cels(&volume[at + 5..at + 5 + len])
        })
        .collect()
}

/// The width and height of each cel, by loop.
fn shape(cels: &Cels) -> Vec<Vec<(usize, usize)>> {
    cels.iter()
        .map(|lp| lp.iter().map(|cel| (cel[0].len(), cel.len())).collect())
        .collect()
}

/// The lighthouse keeper's views are built from its frames: the keeper's
/// four loops of four 7 × 16 cels, and the gull's one loop of four.
#[test]
fn the_lighthouse_keeper_is_built_from_its_frames() {
    let views = views("keeper", "lighthouse-keeper", "keeper.qv");
    let [keeper, gull] = &views[..] else {
        panic!("{} views", views.len())
    };
    assert_eq!(shape(keeper), vec![vec![(7, 16); 4]; 4]);
    assert_eq!(shape(gull), vec![vec![(8, 4); 4]]);

    // The lantern's yellow glass is in the keeper's right hand: in front of
    // him walking right, behind him walking left, on the picture's left
    // facing the player and on its right facing away.
    const YELLOW: u8 = 14;
    let lantern = |cel: &Vec<Vec<Option<u8>>>| -> Vec<usize> {
        let mut columns: Vec<usize> = cel
            .iter()
            .flat_map(|row| (0..row.len()).filter(|&x| row[x] == Some(YELLOW)))
            .collect();
        columns.sort();
        columns.dedup();
        columns
    };
    for (lp, columns) in [(0, [5, 6]), (1, [5, 6]), (2, [0, 1]), (3, [5, 6])] {
        for (c, cel) in keeper[lp].iter().enumerate() {
            assert_eq!(lantern(cel), columns, "loop {lp}, cel {c}");
        }
    }
    // The left loop is drawn, not the right loop mirrored.
    for (right, left) in keeper[0].iter().zip(&keeper[1]) {
        let mirrored: Vec<Vec<Option<u8>>> = right
            .iter()
            .map(|row| row.iter().rev().copied().collect())
            .collect();
        assert_ne!(*left, mirrored);
    }
    // Each walking loop steps through different poses.
    for (lp, cels) in keeper.iter().enumerate() {
        assert_ne!(cels[0], cels[1], "loop {lp}");
        assert_ne!(cels[1], cels[2], "loop {lp}");
    }

    // The gull beats its wings through three poses: up, level and down.
    let mut poses = gull[0].clone();
    poses.sort();
    poses.dedup();
    assert_eq!(poses.len(), 3);
}

/// The squall's sailor walks with the stowaway's four loops, and has two
/// more, mirrored, in which he is blown over. Their cels are as wide as his
/// steps, so a fall never pushes him away from an edge or into the rock.
#[test]
fn the_squall_adds_two_loops_to_the_stowaways_walk() {
    let squall = views("squall", "the-squall", "squall.qv");
    let stowaway = views("squall-walk", "the-stowaway", "stowaway.qv");
    let sailor = &squall[0];
    assert_eq!(sailor.len(), 6);
    assert_eq!(sailor[..4], stowaway[0][..]);
    assert_eq!(shape(sailor)[4], [(7, 13), (7, 11), (7, 9), (7, 11)]);
    assert_eq!(sailor[5], mirrored(&sailor[4]));
}

/// The squall's gull has a loop for each way it flies, one the mirror image
/// of the other. Its cels are of one size, so that it never moves by itself
/// as its wings beat.
#[test]
fn the_squalls_gull_flies_both_ways() {
    let gull = &views("squall-gull", "the-squall", "squall.qv")[1];
    assert_eq!(shape(gull), vec![vec![(10, 6); 4]; 2]);
    assert_eq!(gull[1], mirrored(&gull[0]));
    assert_eq!(gull[0][1], gull[0][3]);
    assert_ne!(gull[0][0], gull[0][1]);
    assert_ne!(gull[0][1], gull[0][2]);
}

/// The crab example's README and handler give the widths of the two, which
/// are the first cels', and the crab never changes its width.
#[test]
fn the_crab_and_the_sailor_are_as_wide_as_the_example_says() {
    let views = views("crab", "the-crab", "crab.qv");
    let [sailor, crab] = &views[..] else {
        panic!("{} views", views.len())
    };
    assert_eq!(sailor[0][0][0].len(), 7);
    assert_eq!(sailor.len(), 6);
    assert_eq!(shape(crab), vec![vec![(11, 8); 14]]);
}

/// A loop with each cel turned to face the other way.
fn mirrored(cels: &[Vec<Vec<Option<u8>>>]) -> Vec<Vec<Vec<Option<u8>>>> {
    cels.iter()
        .map(|cel| {
            cel.iter()
                .map(|row| row.iter().rev().copied().collect())
                .collect()
        })
        .collect()
}
