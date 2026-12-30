//! What a module of the domain names, it names in a `use`: `rsfx` reads the word after `super::`
//! and `crate::` there and in a body, and not in the type of an argument, so a path written there
//! would go past `#[deps]`.

use std::path::{Path, PathBuf};

fn modules() -> Vec<PathBuf> {
    let domain = Path::new(env!("CARGO_MANIFEST_DIR")).join("rsfx/domain");
    let files = std::fs::read_dir(domain).unwrap();
    let files = files.map(|entry| entry.unwrap().path());
    files.filter(|path| !path.ends_with("mod.rsfx")).collect()
}

/// The lines of a file that are neither a comment nor of a `use`, up to its tests.
fn code(text: &str) -> Vec<&str> {
    let mut in_use = false;
    let before_tests = text.split("\nmod tests").next().unwrap();
    let lines = before_tests.lines().filter(|line| {
        let line = line.trim_start();
        let begins = line.starts_with("use ") || line.starts_with("pub use ");
        let of_use = in_use || begins;
        in_use = of_use && !line.ends_with(';');
        !of_use && !line.starts_with("//")
    });
    lines.collect()
}

#[test]
fn a_module_of_the_domain_is_named_in_a_use_alone() {
    let modules = modules();
    assert!(!modules.is_empty());
    for module in modules {
        let text = std::fs::read_to_string(&module).unwrap();
        for line in code(&text) {
            assert!(
                !line.contains("super::") && !line.contains("crate::"),
                "{}: {line}",
                module.display()
            );
        }
    }
}
