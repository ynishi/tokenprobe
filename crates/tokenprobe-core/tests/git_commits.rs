//! Whether a repository has a commit, asked of the real `git` in repositories
//! made in a temporary directory: there, on a branch since deleted, not there,
//! a directory that is not a repository, variables that point git elsewhere,
//! and a git that does not answer in time.

use tokenprobe_core::app::ports::repository::CommitLookup;
use tokenprobe_core::domain::commit::{CommitHash, ObjectHash, Presence};
use tokenprobe_core::infra::git::GitCommits;

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod common;
use common::Sandbox;

const ABSENT: &str = "0123456789abcdef0123456789abcdef01234567";

fn hash(name: &str) -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(name).expect("a full name"))
}

#[test]
fn a_commit_is_present_with_its_branch_deleted_and_one_never_made_is_missing() {
    let Some(sandbox) = Sandbox::new("git_commits_present") else {
        return;
    };
    let repo = sandbox.repo("repo");
    sandbox.commit(&repo, "base");
    sandbox.git(&repo, &["switch", "-c", "work"]);
    sandbox.commit(&repo, "on the branch");
    let on_branch = sandbox.head(&repo);
    sandbox.git(&repo, &["switch", "main"]);
    let commits = GitCommits::new(&repo);
    assert_eq!(commits.presence(&hash(&on_branch)), Presence::Present);
    sandbox.git(&repo, &["branch", "-D", "work"]);
    assert_eq!(commits.presence(&hash(&on_branch)), Presence::Present);
    assert_eq!(commits.presence(&hash(ABSENT)), Presence::Missing);
}

#[test]
fn variables_that_point_git_elsewhere_do_not_move_the_reader_from_its_directory() {
    let Some(sandbox) = Sandbox::new("git_commits_scrubbed") else {
        return;
    };
    let repo = sandbox.repo("repo");
    sandbox.commit(&repo, "in the repository read");
    let here = sandbox.head(&repo);
    let other = sandbox.repo("other");
    sandbox.commit(&other, "in another repository");
    let there = sandbox.head(&other);
    let mut env = sandbox.env_with("GIT_DIR", other.join(".git"));
    env.push(("GIT_INDEX_FILE".into(), other.join(".git/index").into()));
    env.push(("GIT_WORK_TREE".into(), other.clone().into()));
    let commits = GitCommits::with_env("git", env, &repo);
    assert_eq!(commits.presence(&hash(&here)), Presence::Present);
    assert_eq!(commits.presence(&hash(&there)), Presence::Missing);
}

#[cfg(unix)]
#[test]
fn a_git_that_does_not_answer_in_time_is_ended_and_cannot_say() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let Some(sandbox) = Sandbox::new("git_commits_slow") else {
        return;
    };
    let repo = sandbox.repo("repo");
    sandbox.commit(&repo, "base");
    let base = sandbox.head(&repo);
    // A stand-in for git that waits. A file just written cannot be run while
    // another thread's fork still holds it open ("Text file busy"), so it is run
    // once, to no effect, until that is over.
    let slow = sandbox.path("slow");
    std::fs::write(
        &slow,
        "#!/bin/sh\ncase \"$1\" in --stand-in-ready) exit 0 ;; esac\nexec sleep 30\n",
    )
    .expect("the script is written");
    std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755))
        .expect("the script can be run");
    let mut ready = false;
    for _ in 0..100 {
        match std::process::Command::new(&slow)
            .arg("--stand-in-ready")
            .status()
        {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(status) => {
                assert!(status.success(), "the script is run");
                ready = true;
                break;
            }
            Err(error) => panic!("the script is not run: {error}"),
        }
    }
    assert!(ready, "the script stayed busy");

    let commits =
        GitCommits::with_env(&slow, sandbox.env(), &repo).with_budget(Duration::from_millis(200));
    let started = Instant::now();
    assert!(matches!(
        commits.presence(&hash(&base)),
        Presence::Unreadable(reason) if reason.contains("did not answer within")
    ));
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_directory_that_is_not_a_repository_cannot_say() {
    let Some(sandbox) = Sandbox::new("git_commits_not_a_repository") else {
        return;
    };
    let dir = sandbox.path("plain");
    std::fs::create_dir_all(&dir).expect("made");
    // A `.git` that names no repository, so that git does not look for one in
    // the directories above.
    std::fs::write(dir.join(".git"), "not a repository\n").expect("written");
    assert!(matches!(
        GitCommits::new(&dir).presence(&hash(ABSENT)),
        Presence::Unreadable(_)
    ));
}
