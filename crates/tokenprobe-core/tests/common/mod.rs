//! What the tests that make repositories with the real `git` share: a directory
//! of their own under the target directory, an environment that isolates git
//! from the user's settings, and the commands that make a repository.
//!
//! Every git it runs, and every git the adapter under test runs (`Sandbox::env`),
//! has no global or system settings, a fixed author and date, and a ceiling above
//! which no repository is searched for, so that a directory made here is in no
//! repository of the tree it is made in.
//!
//! The `mod common;` of each test target that includes this module carries
//! `#[allow(dead_code, reason = …)]`, because the part of it a target uses differs
//! from target to target and an `expect` would fail whenever a target came to use
//! all of it, and `allow` is used for nothing else: every other lint is silenced
//! with `expect`.
//!
//! The directory of a test is named for the test target that includes this
//! module (`CARGO_CRATE_NAME`), because the target directory is one for the
//! whole workspace and two targets that use one test name must not remove each
//! other's directory.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tokenprobe_core::app::ports::hook::{Opened, Repositories, Repository, WorkingDir};
use tokenprobe_core::infra::git::GitRepositories;

/// A fresh directory for one test, and the git that works in it.
pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    /// A fresh, empty directory for the test `name`, under the target directory.
    /// None when the git that is run is older than the adapter's least version,
    /// 2.36 (`git worktree list -z`): see [`has_git`].
    pub fn new(name: &str) -> Option<Self> {
        if !has_git(2, 36, "the adapter (git worktree list -z)") {
            return None;
        }
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(env!("CARGO_CRATE_NAME"))
            .join(name);
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("the old directory is removed");
        }
        fs::create_dir_all(&dir).expect("the directory is created");
        Some(Self {
            root: fs::canonicalize(&dir).expect("the directory has a path"),
        })
    }

    /// The directory, as git prints paths in it.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The path `name` in the directory.
    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// The environment that isolates git: no settings of the user's or the
    /// system's, and no search for a repository above the directory.
    pub fn env(&self) -> Vec<(OsString, OsString)> {
        vec![
            ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("LC_ALL".into(), "C".into()),
            ("GIT_CEILING_DIRECTORIES".into(), self.root.clone().into()),
        ]
    }

    /// The same environment with `name` set to `value`.
    pub fn env_with(&self, name: &str, value: impl Into<OsString>) -> Vec<(OsString, OsString)> {
        let mut env = self.env();
        env.retain(|(set, _)| set.to_str() != Some(name));
        env.push((name.into(), value.into()));
        env
    }

    /// The adapter under test, with the isolating environment.
    pub fn adapter(&self) -> GitRepositories {
        GitRepositories::with_env("git", self.env())
    }

    /// The repository of `dir`, opened by the adapter under test.
    pub fn open(&self, dir: &Path) -> Box<dyn Repository> {
        open_with(&self.adapter(), dir)
    }

    fn command(&self, dir: &Path) -> Command {
        let mut command = Command::new("git");
        // What a test run inherits from a git hook must not move these.
        for (name, _) in std::env::vars_os() {
            if name.to_str().is_some_and(|name| name.starts_with("GIT_")) {
                command.env_remove(name);
            }
        }
        command.current_dir(dir).envs(self.env());
        for (name, value) in [
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
            ("GIT_AUTHOR_DATE", "2026-12-12T00:00:00+0000"),
            ("GIT_COMMITTER_DATE", "2026-12-12T00:00:00+0000"),
        ] {
            command.env(name, value);
        }
        command
    }

    /// What `git args` printed in `dir`, whether or not it succeeded.
    pub fn git_output(&self, dir: &Path, args: &[&str]) -> Output {
        self.command(dir)
            .args(args)
            .output()
            .expect("git is started")
    }

    /// What `git args` wrote to standard output in `dir`; the test fails when git
    /// fails.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        let output = self.git_output(dir, args);
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("git printed UTF-8")
    }

    /// The same, with `input` written to git's standard input.
    pub fn git_input(&self, dir: &Path, args: &[&str], input: &[u8]) -> String {
        let mut child = self
            .command(dir)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("git is started");
        child
            .stdin
            .take()
            .expect("git has a standard input")
            .write_all(input)
            .expect("the input is written");
        let output = child.wait_with_output().expect("git ends");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("git printed UTF-8")
    }

    /// A new repository, with the branch `main`, in the directory `name`.
    pub fn repo(&self, name: &str) -> PathBuf {
        let dir = self.path(name);
        self.git(&self.root, &["init", "-b", "main", text(&dir)]);
        dir
    }

    /// An empty commit with `message`; what git printed.
    pub fn commit(&self, dir: &Path, message: &str) -> String {
        self.git(dir, &["commit", "--allow-empty", "-m", message])
    }

    /// An empty commit with `message`, whose author and committer are `name` and
    /// `email`; what git printed.
    pub fn commit_as(&self, dir: &Path, message: &str, name: &str, email: &str) -> String {
        let mut command = self.command(dir);
        command
            .args(["commit", "--allow-empty", "-m", message])
            .env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", email)
            .env("GIT_COMMITTER_NAME", name)
            .env("GIT_COMMITTER_EMAIL", email);
        let output = command.output().expect("git is started");
        assert!(
            output.status.success(),
            "git commit failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("git printed UTF-8")
    }

    /// The commit `HEAD` is.
    pub fn head(&self, dir: &Path) -> String {
        self.git(dir, &["rev-parse", "HEAD"]).trim().to_owned()
    }
}

/// The repository of `dir`, opened by `adapter`.
pub fn open_with(adapter: &GitRepositories, dir: &Path) -> Box<dyn Repository> {
    match adapter
        .open(&WorkingDir::new(dir.to_path_buf()))
        .expect("the directory opens")
    {
        Opened::Repository(repository) => repository,
        Opened::NotARepository => panic!("the directory is in no repository"),
        Opened::OtherObjectNames => panic!("the repository names its objects otherwise"),
    }
}

/// A path as the text git is given.
pub fn text(path: &Path) -> &str {
    path.to_str().expect("a path of UTF-8")
}

/// The version of the git that is run, as its major and minor number.
fn git_version() -> (u32, u32) {
    let output = Command::new("git")
        .arg("--version")
        .output()
        .expect("git is started");
    let said = String::from_utf8(output.stdout).expect("git printed UTF-8");
    let version = said
        .split_whitespace()
        .nth(2)
        .expect("git prints its version");
    let mut numbers = version.split('.').map(str::parse::<u32>);
    match (numbers.next(), numbers.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor),
        _ => panic!("the version of git is not understood: {said}"),
    }
}

/// Whether the git that is run is at least `major.minor`, which `what` needs.
/// When it is not, the test stops there with the reason printed, except where
/// `CI` is set: a run that checks nothing must not pass there.
pub fn has_git(major: u32, minor: u32, what: &str) -> bool {
    let (found_major, found_minor) = git_version();
    if (found_major, found_minor) >= (major, minor) {
        return true;
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "{what} needs git {major}.{minor}, and this has {found_major}.{found_minor}"
    );
    eprintln!(
        "not checked: {what} needs git {major}.{minor}, and this has {found_major}.{found_minor}"
    );
    false
}
