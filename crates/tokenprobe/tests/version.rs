//! Which version a build says it is.

use std::process::Command;

#[allow(dead_code)]
#[path = "../build.rs"]
mod build;

use build::{Commit, Origin, version};

fn at(is_changed: bool) -> Origin {
    let hash = "a1b2c3d".to_string();
    Origin::Checkout(Some(Commit { hash, is_changed }))
}

#[test]
fn a_release_and_its_package_have_the_number_alone() {
    let release = Origin::Release("1.2.3".to_string());
    assert_eq!(version("1.2.3", release), "1.2.3");
    assert_eq!(version("1.2.3", Origin::Package), "1.2.3");
}

#[test]
#[should_panic(expected = "not the version of the crate")]
fn a_release_of_another_number_is_not_built() {
    version("1.2.3", Origin::Release("1.2.4".to_string()));
}

#[test]
fn a_build_of_a_checkout_names_its_commit_and_whether_files_were_changed() {
    assert_eq!(version("1.2.3", at(false)), "1.2.3+dev.a1b2c3d");
    assert_eq!(version("1.2.3", at(true)), "1.2.3+dev.a1b2c3d.changed");
    assert_eq!(version("1.2.3", Origin::Checkout(None)), "1.2.3+dev");
}

#[test]
fn the_program_says_the_version_it_was_built_as() {
    let program = env!("CARGO_BIN_EXE_tokenprobe");
    let out = Command::new(program).arg("--version").output().unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        said.trim(),
        format!("tokenprobe {}", env!("TOKENPROBE_VERSION"))
    );
}
