//! What each part may know: the names of a provider are in its adapter alone, the store and each
//! adapter name the core and themselves, and the crates depend on one another in one direction.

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
const MAY: [(&str, &[&str]); 2] = [
    ("tokenprobe-core", &[]),
    ("tokenprobe", &["tokenprobe-core"]),
];

/// The parts of the program that know no other part of it, by their directories.
const ALONE: [&str; 2] = ["store", "adapters/claude_code"];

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
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for below in [
        "src",
        "migrations",
        "../tokenprobe-core/src",
        "../tokenprobe-core/rsfx",
    ] {
        sources(&own.join(below), &mut files);
    }
    let adapter = own.join("src/adapters/claude_code");
    let (inside, outside): (Vec<_>, Vec<_>) =
        files.iter().partition(|file| file.starts_with(&adapter));
    let naming: Vec<_> = outside.iter().filter(|file| names_one(file)).collect();
    assert!(naming.is_empty(), "{naming:?}");
    // The names looked for are the ones the adapter reads.
    assert!(inside.iter().any(|file| names_one(file)));
}

/// One is changed, or added beside the others, without a look at the rest of the program.
#[test]
fn the_store_and_each_adapter_name_no_other_part_of_the_program() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let adapters = std::fs::read_dir(src.join("adapters")).unwrap();
    let adapters = adapters.filter(|entry| entry.as_ref().unwrap().file_name() != "mod.rs");
    assert_eq!(adapters.count(), ALONE.len() - 1, "one is not in ALONE");
    for part in ALONE {
        let itself = format!("crate::{}", part.replace('/', "::"));
        let mut files = Vec::new();
        sources(&src.join(part), &mut files);
        assert!(!files.is_empty());
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            // A way up by two can lead out of the part, and is not told from one that does not.
            assert!(!text.contains("super::super"), "{}", file.display());
            for (at, _) in text.match_indices("crate::") {
                let named = &text[at..];
                let line = named.lines().next().unwrap();
                assert!(named.starts_with(&itself), "{}: {line}", file.display());
            }
        }
    }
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
