//! Outcome evidence read with the real `git` from repositories made in a
//! temporary directory: merged, not merged, tagged, a branch deleted, a revert,
//! a ref that is not there and a commit that does not exist (#64).

use tokenprobe_core::app::ports::outcome::RepositoryEvidence;
use tokenprobe_core::domain::commit::{CommitHash, ObjectHash};
use tokenprobe_core::domain::link::evidence::Strength;
use tokenprobe_core::domain::outcome::{Answer, Presence, RefName, RefPrefix, RefTarget};
use tokenprobe_core::infra::git::GitEvidence;

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod common;
use common::Sandbox;

fn hash(name: &str) -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(name).expect("a full name"))
}

fn exact(name: &str) -> RefTarget {
    RefTarget::Exact(RefName::try_from(name).expect("a ref"))
}

fn main_ref() -> RefName {
    RefName::try_from("refs/heads/main").expect("a ref")
}

#[test]
fn a_commit_merged_into_main_is_reachable_and_one_on_a_branch_is_not() {
    let Some(sandbox) = Sandbox::new("outcome_reachable") else {
        return;
    };
    let repo = sandbox.repo("repo");
    sandbox.commit(&repo, "base");
    sandbox.git(&repo, &["switch", "-c", "work"]);
    sandbox.commit(&repo, "on the branch");
    let on_branch = sandbox.head(&repo);
    sandbox.git(&repo, &["switch", "main"]);
    sandbox.git(&repo, &["switch", "-c", "merged"]);
    sandbox.commit(&repo, "to be merged");
    let merged = sandbox.head(&repo);
    sandbox.git(&repo, &["switch", "main"]);
    sandbox.git(&repo, &["merge", "--no-ff", "-m", "merge", "merged"]);
    let evidence = GitEvidence::with_env("git", sandbox.env(), &repo);

    assert_eq!(evidence.presence(&hash(&merged)), Presence::Present);
    assert_eq!(
        evidence.reachable(&hash(&merged), &exact("refs/heads/main")),
        Answer::Holds(Strength::Record)
    );
    assert_eq!(
        evidence.reachable(&hash(&on_branch), &exact("refs/heads/main")),
        Answer::DoesNotHold
    );

    // The branch is deleted: its commit is still there, and still not on main.
    sandbox.git(&repo, &["branch", "-D", "work"]);
    assert_eq!(evidence.presence(&hash(&on_branch)), Presence::Present);
    assert_eq!(
        evidence.reachable(&hash(&on_branch), &exact("refs/heads/main")),
        Answer::DoesNotHold
    );
}

#[test]
fn a_tagged_commit_is_reachable_from_the_beginning_of_the_tags() {
    let Some(sandbox) = Sandbox::new("outcome_tag") else {
        return;
    };
    let repo = sandbox.repo("repo");
    sandbox.commit(&repo, "released");
    let released = sandbox.head(&repo);
    sandbox.git(&repo, &["tag", "v1.0.0"]);
    sandbox.commit(&repo, "after the release");
    let after = sandbox.head(&repo);
    let evidence = GitEvidence::with_env("git", sandbox.env(), &repo);
    let tags = RefTarget::Prefix(RefPrefix::try_from("refs/tags/").expect("a beginning"));
    assert_eq!(
        evidence.reachable(&hash(&released), &tags),
        Answer::Holds(Strength::Record)
    );
    assert_eq!(evidence.reachable(&hash(&after), &tags), Answer::DoesNotHold);
}

#[test]
fn a_revert_reachable_from_the_ref_is_an_estimate() {
    let Some(sandbox) = Sandbox::new("outcome_revert") else {
        return;
    };
    let repo = sandbox.repo("repo");
    sandbox.commit(&repo, "base");
    std::fs::write(repo.join("file"), "content\n").expect("written");
    sandbox.git(&repo, &["add", "file"]);
    sandbox.git(&repo, &["commit", "-m", "to be reverted"]);
    let reverted = sandbox.head(&repo);
    sandbox.commit(&repo, "kept");
    let kept = sandbox.head(&repo);
    sandbox.git(&repo, &["revert", "--no-edit", &reverted]);
    let evidence = GitEvidence::with_env("git", sandbox.env(), &repo);
    assert_eq!(
        evidence.reverted(&hash(&reverted), &main_ref()),
        Answer::Holds(Strength::Estimate)
    );
    assert_eq!(evidence.reverted(&hash(&kept), &main_ref()), Answer::DoesNotHold);
}

#[test]
fn a_ref_that_is_not_there_and_a_commit_that_does_not_exist_are_not_answers_of_absence() {
    let Some(sandbox) = Sandbox::new("outcome_missing") else {
        return;
    };
    let repo = sandbox.repo("repo");
    sandbox.commit(&repo, "base");
    let base = sandbox.head(&repo);
    let evidence = GitEvidence::with_env("git", sandbox.env(), &repo);
    let absent = "0123456789abcdef0123456789abcdef01234567";
    assert_eq!(evidence.presence(&hash(absent)), Presence::Missing);
    assert!(matches!(
        evidence.reachable(&hash(&base), &exact("refs/heads/trunk")),
        Answer::Unreadable(reason) if reason.contains("refs/heads/trunk")
    ));
    assert!(matches!(
        evidence.reverted(&hash(&base), &RefName::try_from("refs/heads/trunk").expect("a ref")),
        Answer::Unreadable(_)
    ));
}

#[test]
fn a_directory_that_is_not_a_repository_cannot_say() {
    let Some(sandbox) = Sandbox::new("outcome_not_a_repo") else {
        return;
    };
    let dir = sandbox.path("plain");
    std::fs::create_dir_all(&dir).expect("made");
    let evidence = GitEvidence::with_env("git", sandbox.env(), &dir);
    let absent = "0123456789abcdef0123456789abcdef01234567";
    assert!(matches!(
        evidence.presence(&hash(absent)),
        Presence::Unreadable(_)
    ));
}
