//! Checks the README's links, which must work where release packages put
//! it: they ship the README with only a few other files, not `docs/`.

use std::path::Path;

/// The files the release workflow ships beside the README, from its
/// `extra-files`.
fn packaged() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workflow = std::fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
    let line = workflow
        .lines()
        .find_map(|line| line.trim().strip_prefix("extra-files:"))
        .expect("the release workflow's extra-files");
    line.trim()
        .trim_matches('"')
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// The target of each inline Markdown link in `text`.
fn links(text: &str) -> Vec<&str> {
    text.match_indices("](")
        .filter_map(|(at, _)| {
            let rest = &text[at + 2..];
            rest.find(')').map(|end| &rest[..end])
        })
        .collect()
}

#[test]
fn readme_links_work_in_release_packages() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = std::fs::read_to_string(root.join("README.md")).unwrap();
    let packaged = packaged();
    assert!(
        packaged.iter().any(|file| file == "README.md"),
        "{packaged:?}"
    );
    let found = links(&readme);
    assert!(found.len() > 5, "found only {found:?}");
    for link in found {
        let web = link.starts_with("https://") || link.starts_with("http://");
        assert!(
            web || packaged.iter().any(|file| file == link),
            "the README links to `{link}`, which release packages do not include; \
             link it on GitHub, as https://github.com/questive-tools/questive/blob/main/{link}"
        );
    }
}
