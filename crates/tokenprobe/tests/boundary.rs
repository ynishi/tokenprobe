//! The names the provider gives what a tool call made, and where, are written in its adapter alone.

use std::path::{Path, PathBuf};

const NAMES: [&str; 4] = [
    "gitOperation",
    "toolUseResult",
    "gitBranch",
    "attributionSkill",
];

fn sources(below: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(below).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn names_one(file: &Path) -> bool {
    let text = std::fs::read_to_string(file).unwrap();
    NAMES.iter().any(|name| text.contains(name))
}

#[test]
fn the_names_of_the_provider_are_in_its_adapter_alone() {
    let command = Path::new(env!("CARGO_MANIFEST_DIR"));
    let core = command.join("../tokenprobe-core");
    let adapter = command.join("src/reader/claude_code");
    let mut files = Vec::new();
    for below in [command.join("src"), core.join("src"), core.join("rsfx")] {
        sources(&below, &mut files);
    }
    let (inside, outside): (Vec<PathBuf>, Vec<PathBuf>) = files
        .into_iter()
        .partition(|file| file.starts_with(&adapter));
    let naming: Vec<&PathBuf> = outside.iter().filter(|file| names_one(file)).collect();
    assert!(naming.is_empty(), "{naming:?}");
    // The names looked for are the ones the adapter reads.
    assert!(inside.iter().any(|file| names_one(file)));
}
