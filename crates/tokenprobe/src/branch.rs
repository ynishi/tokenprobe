//! The branch checked out in a directory, as git says it. git is asked here and nowhere else, and for
//! nothing else: no commit, no remote and no history is read (ADR-180).
//!
//! ```text
//! git -C <directory> symbolic-ref --quiet HEAD, with no shell, within WAIT
//!   refs/heads/<name> ──────────────> the branch is <name>
//!   git says HEAD names no branch ──> no branch is checked out
//!   all else ───────────────────────> not said: no git, no repository, too late, a name that is no
//!                                     word
//! ```
//!
//! The variables that name a repository are not handed on, so the directory alone says which one is
//! asked.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tokenprobe_core::domain::seen::Say;
use tokenprobe_core::domain::words::BranchName;

/// The longest git is waited for; it is ended then.
pub const WAIT: Duration = Duration::from_secs(1);
/// How long after a look at git it is looked at again.
const LOOK: Duration = Duration::from_millis(1);
/// What of the environment would have git ask another repository than that of the directory.
const NAMING: [&str; 3] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR"];

/// The branch checked out in `directory`.
pub fn at(directory: &Path) -> Say<BranchName> {
    asked(Command::new("git"), directory)
}

/// Asks this program, which is git, of the branch checked out in `directory`.
fn asked(mut git: Command, directory: &Path) -> Say<BranchName> {
    git.arg("-C")
        .arg(directory)
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for name in NAMING {
        git.env_remove(name);
    }
    let Ok(mut child) = git.spawn() else {
        return Say::Unsaid;
    };
    let Some(status) = ended(&mut child) else {
        return Say::Unsaid;
    };
    match status.code() {
        Some(0) => named(&mut child).map_or(Say::Unsaid, Say::Is),
        Some(1) => Say::Isnt,
        _ => Say::Unsaid,
    }
}

/// How it ended; none when it did not within [`WAIT`], and was ended for that.
fn ended(child: &mut Child) -> Option<ExitStatus> {
    let since = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if since.elapsed() < WAIT => thread::sleep(LOOK),
            Ok(None) | Err(_) => {
                // Nothing more is done with it, whether or not these come about.
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// The name in what it wrote: a ref name is short enough to be held until it is read.
fn named(child: &mut Child) -> Option<BranchName> {
    let mut written = String::new();
    child.stdout.take()?.read_to_string(&mut written).ok()?;
    let name = written.trim_end_matches(['\n', '\r']);
    BranchName::new(name.strip_prefix("refs/heads/")?).ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// An empty directory of this test.
    fn directory(test: &str) -> PathBuf {
        let name = format!("tokenprobe_branch_{test}_{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a directory");
        directory
    }

    fn git(directory: &Path, words: &[&str]) {
        let mut git = Command::new("git");
        for name in NAMING {
            git.env_remove(name);
        }
        let run = git
            .arg("-C")
            .arg(directory)
            .args(["-c", "user.name=a", "-c", "user.email=a@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=none"])
            .args(words)
            .output()
            .expect("git");
        assert!(run.status.success(), "{words:?}: {run:?}");
    }

    fn is(name: &str) -> Say<BranchName> {
        Say::Is(BranchName::new(name).expect("a name"))
    }

    #[test]
    fn the_branch_is_that_of_the_directory_or_there_is_none() {
        let root = directory("of");
        let repository = root.join("repository");
        std::fs::create_dir_all(&repository).expect("a directory");
        git(&repository, &["init", "--quiet", "-b", "main"]);
        assert_eq!(at(&repository), is("main"), "with no commit");
        git(
            &repository,
            &["commit", "--quiet", "--allow-empty", "-m", "a"],
        );
        git(&repository, &["switch", "--quiet", "-c", "feat/x"]);
        assert_eq!(at(&repository), is("feat/x"));
        let worktree = root.join("worktree");
        let place = worktree.to_str().expect("a text");
        git(
            &repository,
            &["worktree", "add", "--quiet", "-b", "w", place],
        );
        assert_eq!(at(&worktree), is("w"));
        // A variable that names the repository does not take the place of the directory.
        let mut named = Command::new("git");
        named.env("GIT_DIR", repository.join(".git"));
        assert_eq!(asked(named, &worktree), is("w"));
        git(&repository, &["switch", "--quiet", "--detach"]);
        assert_eq!(at(&repository), Say::Isnt);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn what_git_cannot_be_asked_is_not_said() {
        let outside = directory("outside");
        assert_eq!(at(&outside.join("gone")), Say::Unsaid);
        // A directory of a repository that is no repository itself.
        std::fs::write(outside.join(".git"), "gitdir: gone").expect("written");
        assert_eq!(at(&outside), Say::Unsaid);
        let no_git = Command::new(outside.join("no such program"));
        assert_eq!(asked(no_git, &outside), Say::Unsaid);
        let _ = std::fs::remove_dir_all(outside);
    }

    #[cfg(unix)]
    #[test]
    fn a_git_that_does_not_end_is_ended_and_says_nothing() {
        let directory = directory("endless");
        // What is asked of git comes after the script, and is not read by it.
        let mut endless = Command::new("sh");
        endless.args(["-c", "exec sleep 60"]);
        let since = Instant::now();
        assert_eq!(asked(endless, &directory), Say::Unsaid);
        let took = since.elapsed();
        // Far below what it would have gone on for, also on a machine with much to do.
        assert!(took >= WAIT && took < WAIT * 20, "{took:?}");
        let _ = std::fs::remove_dir_all(directory);
    }
}
