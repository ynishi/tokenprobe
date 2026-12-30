//! What each crate may know: the names of the provider are in its adapter alone, and the crates
//! depend on one another in one direction.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const NAMES: [&str; 4] = [
    "gitOperation",
    "toolUseResult",
    "gitBranch",
    "attributionSkill",
];

/// Which crates of this repository each may depend on.
const MAY: [(&str, &[&str]); 4] = [
    ("tokenprobe-core", &[]),
    ("tokenprobe-store", &["tokenprobe-core"]),
    ("tokenprobe-claude", &["tokenprobe-core"]),
    (
        "tokenprobe",
        &["tokenprobe-claude", "tokenprobe-core", "tokenprobe-store"],
    ),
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
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let of = |all: &[&str]| {
        let mut files = Vec::new();
        for below in all {
            sources(&crates.join(below), &mut files);
        }
        files
    };
    let outside = of(&[
        "tokenprobe/src",
        "tokenprobe-core/src",
        "tokenprobe-core/rsfx",
        "tokenprobe-store/src",
        "tokenprobe-store/migrations",
    ]);
    let naming: Vec<&PathBuf> = outside.iter().filter(|file| names_one(file)).collect();
    assert!(naming.is_empty(), "{naming:?}");
    // The names looked for are the ones the adapter reads.
    assert!(
        of(&["tokenprobe-claude/src"])
            .iter()
            .any(|file| names_one(file))
    );
}

#[test]
fn the_crates_depend_on_one_another_in_one_direction() {
    let out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let metadata: Value = serde_json::from_slice(&out.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let name = |of: &Value| of["name"].as_str().unwrap().to_string();
    let own: BTreeSet<String> = packages.iter().map(name).collect();
    // Of every kind: a test of a crate knows no more than the crate.
    let depends = packages.iter().map(|package| {
        let on = package["dependencies"].as_array().unwrap().iter().map(name);
        (name(package), on.filter(|on| own.contains(on)).collect())
    });
    let depends: BTreeMap<String, BTreeSet<String>> = depends.collect();
    let may = MAY.map(|(name, on)| {
        let on = on.iter().map(|on| (*on).to_string());
        (name.to_string(), on.collect())
    });
    assert_eq!(depends, BTreeMap::from(may));
}
