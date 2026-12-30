//! Tells the program which version it is, in `TOKENPROBE_VERSION`, and where what it was built from came
//! from, in `TOKENPROBE_ORIGIN`: `release`, `package` or `checkout`.
//!
//! ```text
//! built by release.yml (TOKENPROBE_RELEASE) ─> 1.2.3
//! from the package of a registry ───────────> 1.2.3
//! from a checkout ──────────────────────────> 1.2.3+dev.<commit>, and .changed when files were changed
//! from files with no commit ────────────────> 1.2.3+dev
//! ```
//!
//! A build between two releases is later than the first of them and has no number of its own, so what
//! tells it stands behind a `+`: with a `-` it would count as earlier than that release.

use std::path::Path;
use std::process::Command;

/// What the program is made of: a change of anything else changes no build.
const SOURCES: [&str; 4] = [
    "..",
    "../../Cargo.toml",
    "../../Cargo.lock",
    "../../scripts/install.sh",
];

/// Where the files that are built came from.
pub enum Origin {
    /// The workflow of a release, for this version.
    Release(String),
    /// The package of a registry.
    Package,
    /// A checkout, at the commit where that is known.
    Checkout(Option<Commit>),
}

pub struct Commit {
    pub hash: String,
    /// Whether files were changed since.
    pub is_changed: bool,
}

fn main() {
    println!("cargo::rerun-if-env-changed=TOKENPROBE_RELEASE");
    let origin = match std::env::var("TOKENPROBE_RELEASE") {
        Ok(release) => Origin::Release(release),
        // Cargo puts this file into a package, and nowhere else.
        Err(_) if Path::new(".cargo_vcs_info.json").exists() => Origin::Package,
        Err(_) => Origin::Checkout(commit()),
    };
    let name = match origin {
        Origin::Release(_) => "release",
        Origin::Package => "package",
        Origin::Checkout(_) => "checkout",
    };
    println!("cargo::rustc-env=TOKENPROBE_ORIGIN={name}");
    let version = version(env!("CARGO_PKG_VERSION"), origin);
    println!("cargo::rustc-env=TOKENPROBE_VERSION={version}");
}

/// The version as it is told, of a crate with this number.
pub fn version(number: &str, origin: Origin) -> String {
    match origin {
        Origin::Release(release) => {
            assert_eq!(
                release, number,
                "the release is not the version of the crate"
            );
            release
        }
        Origin::Package => number.to_string(),
        Origin::Checkout(None) => format!("{number}+dev"),
        Origin::Checkout(Some(Commit { hash, is_changed })) => {
            let changed = if is_changed { ".changed" } else { "" };
            format!("{number}+dev.{hash}{changed}")
        }
    }
}

/// The commit this is built from.
fn commit() -> Option<Commit> {
    // The files can lie in the repository of another project, whose commit says nothing of them.
    git(&["ls-files", "--error-unmatch", "build.rs"])?;
    let hash = git(&["rev-parse", "--short=7", "HEAD"])?;
    let mut status = vec!["status", "--porcelain", "--untracked-files=no", "--"];
    status.extend(SOURCES);
    let is_changed = !git(&status)?.is_empty();
    // It is told anew after a commit, and after a change of what is built.
    if let Some(moved) = git(&["rev-parse", "--git-path", "logs/HEAD"])
        && Path::new(&moved).exists()
    {
        println!("cargo::rerun-if-changed={moved}");
    }
    for source in SOURCES {
        println!("cargo::rerun-if-changed={source}");
    }
    Some(Commit { hash, is_changed })
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let said = String::from_utf8(out.stdout).ok()?;
    out.status.success().then(|| said.trim().to_string())
}
