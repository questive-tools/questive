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

/// The lighthouse keeper's views are built from its frames: the keeper's
/// four loops of four 7 × 16 cels, and the gull's one loop of four.
#[test]
fn the_lighthouse_keeper_is_built_from_its_frames() {
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/examples/lighthouse-keeper");
    let out_dir = compile("keeper", &example, &example.join("keeper.qv"));
    let volume = fs::read(out_dir.join("VOL.0")).unwrap();
    let viewdir = fs::read(out_dir.join("VIEWDIR")).unwrap();
    let views: Vec<&[u8]> = viewdir
        .chunks(3)
        .map(|entry| {
            let at = usize::from(entry[0] & 0x0F) << 16
                | usize::from(entry[1]) << 8
                | usize::from(entry[2]);
            let len = usize::from(u16::from_le_bytes([volume[at + 3], volume[at + 4]]));
            &volume[at + 5..at + 5 + len]
        })
        .collect();
    assert_eq!(views.len(), 2);
    let shape = |view: &[u8]| -> Vec<Vec<(u8, u8)>> {
        let word = |at: usize| usize::from(u16::from_le_bytes([view[at], view[at + 1]]));
        (0..usize::from(view[2]))
            .map(|lp| {
                let start = word(5 + 2 * lp);
                (0..usize::from(view[start]))
                    .map(|cel| {
                        let at = start + word(start + 1 + 2 * cel);
                        (view[at], view[at + 1])
                    })
                    .collect()
            })
            .collect()
    };
    assert_eq!(shape(views[0]), vec![vec![(7, 16); 4]; 4]);
    assert_eq!(shape(views[1]), vec![vec![(8, 4); 4]]);
}
