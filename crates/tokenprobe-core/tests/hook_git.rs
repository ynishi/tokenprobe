//! The repository of a hook, read with the real `git` in repositories made in a
//! temporary directory: the journals of `HEAD` before and after a call, the
//! objects a short hash may name, the repositories that cannot be opened, and
//! the failures of git, made with stand-ins for the program.
//!
//! Only the public entrance is used: [`GitRepositories`], `Repositories` and
//! `Repository`. What is private (the parsers of a line, of a summary and of a
//! list of worktrees) is tested beside it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use tokenprobe_core::app::ports::hook::{
    Opened, Repositories, RepositoryError, RepositoryStep, WorkingDir,
};
use tokenprobe_core::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, Resolved, ShortHash,
    UnresolvedReason,
};
use tokenprobe_core::domain::journal::{
    HeadMarks, JournalId, JournalMark, JournalSpans, KeptOutcome, MarkOrigin, MarkedOutcome,
    NoPositionAtMark, NotRead, NowState,
};
use tokenprobe_core::infra::git::GitRepositories;

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod common;
use common::{Sandbox, has_git, open_with, text};

// ---- helpers --------------------------------------------------------------------

fn hash(name: &str) -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(name).expect("a full name"))
}

fn short(name: &str) -> ShortHash {
    ShortHash::try_from(name).expect("a short hash")
}

/// The id of the journal of the worktree at `dir`: the SHA-256 of its path.
fn id_of(dir: &Path) -> JournalId {
    let digest: [u8; 32] = Sha256::digest(text(dir).as_bytes()).into();
    JournalId::from_sha256(&digest)
}

/// What an entry that is none of an amend and a move of HEAD is, after `old`.
fn made_after(old: &str) -> EntryKind {
    EntryKind::Other {
        old: Some(hash(old)),
    }
}

/// What a hook before a call keeps of the repository of `dir`, and what a hook
/// after it reads, with what `act` does in between.
fn spans(sb: &Sandbox, dir: &Path, act: impl FnOnce()) -> JournalSpans {
    let marks = sb.open(dir).marks().expect("the marks are taken");
    act();
    let after = sb.open(dir);
    let now = after.now().expect("the journals are listed");
    marks.since(now.journals(), |question| after.tail(question))
}

/// The kind of each entry read as added, oldest first.
fn kinds(seen: &JournalSpans) -> Vec<&'static str> {
    seen.added()
        .iter()
        .map(|placed| match placed.entry().kind() {
            EntryKind::Amend { .. } => "amend",
            EntryKind::Moved { .. } => "moved",
            EntryKind::Other { .. } => "other",
        })
        .collect()
}

/// The marks of the repository of `dir`.
fn marks_of(sb: &Sandbox, dir: &Path) -> HeadMarks {
    sb.open(dir).marks().expect("the marks are taken")
}

/// The mark of the journal of the worktree at `dir`.
fn mark_of(marks: &HeadMarks, dir: &Path) -> JournalMark {
    marks.marks()[&id_of(dir)].clone()
}

/// What opening `dir` with `adapter` failed with.
fn open_error(adapter: &GitRepositories, dir: &Path) -> RepositoryError {
    match adapter.open(&WorkingDir::new(dir.to_path_buf())) {
        Ok(_) => panic!("the directory was opened"),
        Err(error) => error,
    }
}

// ---- a commit, a quiet commit, an amend -----------------------------------------

#[test]
fn a_commit_is_added_and_the_short_hash_it_prints_names_it() {
    let Some(sb) = Sandbox::new("commit") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let first = sb.head(&dir);
    let mut printed = String::new();
    let seen = spans(&sb, &dir, || printed = sb.commit(&dir, "second"));

    let head = sb.head(&dir);
    let added = seen.added();
    assert_eq!(added.len(), 1);
    assert_eq!(
        added[0].entry(),
        &JournalEntry::new(hash(&head), made_after(&first))
    );

    let name = &head[..7];
    assert!(
        printed.contains(&format!("{name}]")),
        "the summary line names the commit: {printed}"
    );
    let candidates = sb
        .open(&dir)
        .candidates(&short(name))
        .expect("the candidates are listed");
    let lookup = HashLookup::new(short(name), candidates).expect("each one begins with it");
    assert_eq!(lookup.resolve(), Resolved::One(hash(&head)));
}

#[test]
fn a_quiet_commit_is_added_and_prints_nothing() {
    let Some(sb) = Sandbox::new("quiet") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let first = sb.head(&dir);
    let mut printed = String::from("not written");
    let seen = spans(&sb, &dir, || {
        printed = sb.git(&dir, &["commit", "-q", "--allow-empty", "-m", "second"]);
    });

    assert_eq!(printed, "");
    let added = seen.added();
    assert_eq!(added.len(), 1);
    assert_eq!(
        added[0].entry(),
        &JournalEntry::new(hash(&sb.head(&dir)), made_after(&first))
    );
}

#[test]
fn an_amend_is_added_with_the_commit_it_replaced() {
    let Some(sb) = Sandbox::new("amend") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    sb.commit(&dir, "second");
    let replaced = sb.head(&dir);
    let seen = spans(&sb, &dir, || {
        sb.git(
            &dir,
            &["commit", "--amend", "--allow-empty", "-m", "amended"],
        );
    });

    let added = seen.added();
    assert_eq!(added.len(), 1);
    assert_eq!(
        added[0].entry(),
        &JournalEntry::new(
            hash(&sb.head(&dir)),
            EntryKind::Amend {
                replaced: hash(&replaced)
            }
        )
    );
}

// ---- worktrees ------------------------------------------------------------------

#[test]
fn a_commit_in_another_worktree_is_added_to_its_journal_and_not_to_the_main_one() {
    let Some(sb) = Sandbox::new("other_worktree") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let wt = sb.path("wt");
    sb.git(&dir, &["worktree", "add", "-b", "wtb", text(&wt)]);
    let started_from = sb.head(&wt);

    let seen = spans(&sb, &dir, || {
        sb.commit(&wt, "in the other worktree");
    });

    let added = seen.added();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].journal(), &id_of(&wt));
    assert_eq!(
        added[0].entry(),
        &JournalEntry::new(hash(&sb.head(&wt)), made_after(&started_from))
    );
    assert!(matches!(
        &seen.marked()[&id_of(&dir)],
        MarkedOutcome::Kept { outcome: KeptOutcome::Added(entries), .. } if entries.is_empty()
    ));
}

#[test]
fn a_worktree_removed_during_the_call_is_gone_and_one_made_during_it_is_on() {
    let Some(sb) = Sandbox::new("worktree_removed_and_made") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let removed = sb.path("removed");
    sb.git(&dir, &["worktree", "add", "-b", "gone", text(&removed)]);
    let made = sb.path("made");

    let seen = spans(&sb, &dir, || {
        fs::remove_dir_all(&removed).expect("the worktree's directory is removed");
        sb.git(&dir, &["worktree", "add", "-b", "new", text(&made)]);
    });

    assert!(matches!(
        &seen.marked()[&id_of(&removed)],
        MarkedOutcome::Kept {
            outcome: KeptOutcome::NotRead(NotRead::WorktreeGone),
            ..
        }
    ));
    assert_eq!(seen.unmarked().get(&id_of(&made)), Some(&NowState::On));
    assert!(!seen.unmarked().contains_key(&id_of(&removed)));
}

#[test]
fn the_journal_that_lasts_is_the_main_worktrees_whichever_worktree_the_hook_ran_in() {
    let Some(sb) = Sandbox::new("lasting") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let wt = sb.path("wt");
    sb.git(&dir, &["worktree", "add", "-b", "wtb", text(&wt)]);

    for from in [&dir, &wt] {
        let now = sb.open(from).now().expect("the journals are listed");
        assert_eq!(now.lasting(), &id_of(&dir), "{}", text(from));
        assert_eq!(now.journals().journals().len(), 2);
    }
}

#[test]
fn a_detached_worktree_and_a_locked_one_whose_directory_is_gone_are_listed() {
    let Some(sb) = Sandbox::new("detached_and_locked") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let detached = sb.path("detached");
    sb.git(&dir, &["worktree", "add", "--detach", text(&detached)]);
    let locked = sb.path("locked");
    sb.git(&dir, &["worktree", "add", "-b", "lk", text(&locked)]);
    sb.git(&dir, &["worktree", "lock", text(&locked)]);
    fs::remove_dir_all(&locked).expect("the locked worktree's directory is removed");

    let marks = marks_of(&sb, &dir);
    assert_eq!(marks.marks().len(), 3);
    assert!(matches!(mark_of(&marks, &detached), JournalMark::Kept(_)));
    assert!(matches!(mark_of(&marks, &locked), JournalMark::Kept(_)));
}

#[test]
fn a_bare_repository_keeps_no_journal_of_its_own_and_its_worktree_keeps_one() {
    let Some(sb) = Sandbox::new("bare") else {
        return;
    };
    let source = sb.repo("source");
    sb.commit(&source, "first");
    let bare = sb.path("bare.git");
    sb.git(sb.root(), &["clone", "--bare", text(&source), text(&bare)]);
    let wt = sb.path("wt");
    sb.git(&bare, &["worktree", "add", text(&wt), "main"]);

    let marks = marks_of(&sb, &bare);
    assert_eq!(marks.marks().len(), 2);
    assert_eq!(
        mark_of(&marks, &bare),
        JournalMark::NoPosition(NoPositionAtMark::Off)
    );
    assert!(matches!(mark_of(&marks, &wt), JournalMark::Kept(_)));
}

#[test]
fn the_marks_of_one_repository_are_not_taken_in_another() {
    let Some(sb) = Sandbox::new("elsewhere") else {
        return;
    };
    let here = sb.repo("here");
    sb.commit(&here, "first");
    let there = sb.repo("there");
    sb.commit(&there, "first");

    let marks = marks_of(&sb, &here);
    let now_here = sb.open(&here).now().expect("the journals are listed");
    let now_there = sb.open(&there).now().expect("the journals are listed");
    assert_eq!(marks.taken_in(now_here.lasting()), MarkOrigin::Here);
    assert_eq!(marks.taken_in(now_there.lasting()), MarkOrigin::Elsewhere);
}

// ---- a short hash ---------------------------------------------------------------

#[test]
fn a_short_hash_that_names_several_objects_lists_them_all_and_one_that_names_none_lists_none() {
    let Some(sb) = Sandbox::new("several") else {
        return;
    };
    let dir = sb.repo("blobs");
    // 2000 blobs of fixed content: some pairs of names begin with the same four
    // characters, the same ones every time.
    let mut input = String::new();
    for number in 1..=2000 {
        let body = format!("{number}\n");
        input.push_str(&format!("blob\ndata {}\n{body}\n", body.len()));
    }
    sb.git_input(&dir, &["fast-import", "--quiet"], input.as_bytes());
    let listing = sb.git(
        &dir,
        &[
            "cat-file",
            "--batch-all-objects",
            "--batch-check=%(objectname)",
        ],
    );
    let mut names: Vec<&str> = listing.lines().collect();
    names.sort_unstable();
    let pair = names
        .windows(2)
        .find(|pair| pair[0][..4] == pair[1][..4])
        .expect("two names share their first four characters");
    let prefix = &pair[0][..4];
    let sharing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| name.starts_with(prefix))
        .collect();

    let repository = sb.open(&dir);
    let found = repository
        .candidates(&short(prefix))
        .expect("the candidates are listed");
    assert!(found.len() >= 2);
    for candidate in &found {
        assert!(candidate.object().as_str().starts_with(prefix));
        assert!(matches!(candidate, Candidate::Other(_)));
    }
    let mut listed: Vec<&str> = found.iter().map(|c| c.object().as_str()).collect();
    listed.sort_unstable();
    assert_eq!(listed, sharing);
    let lookup = HashLookup::new(short(prefix), found.clone()).expect("each one begins with it");
    assert!(matches!(
        lookup.resolve(),
        Resolved::Unresolved(UnresolvedReason::Several { .. })
    ));

    // The first name by itself begins with a prefix that is not shared, and a
    // blob is not a commit.
    let unshared = &names[0][..16];
    let one = repository
        .candidates(&short(unshared))
        .expect("the candidates are listed");
    assert_eq!(
        one,
        vec![Candidate::Other(
            ObjectHash::try_from(names[0]).expect("a full name")
        )]
    );
}

#[test]
fn a_short_hash_names_a_commit_a_tree_or_nothing() {
    let Some(sb) = Sandbox::new("kinds") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let head = sb.head(&dir);
    let tree = sb
        .git(&dir, &["rev-parse", "HEAD^{tree}"])
        .trim()
        .to_owned();
    let repository = sb.open(&dir);

    assert_eq!(
        repository.candidates(&short(&head[..12])).expect("listed"),
        vec![Candidate::Commit(hash(&head))]
    );
    assert_eq!(
        repository.candidates(&short(&tree[..12])).expect("listed"),
        vec![Candidate::Other(
            ObjectHash::try_from(tree.as_str()).expect("a full name")
        )]
    );
    // The first character is changed, so no object begins with it.
    let first = if head.starts_with('0') { '1' } else { '0' };
    let none = format!("{first}{}", &head[1..12]);
    assert_eq!(
        repository.candidates(&short(&none)).expect("listed"),
        Vec::<Candidate>::new()
    );
}

#[test]
fn the_type_of_an_object_is_asked_without_the_replacements() {
    let Some(sb) = Sandbox::new("replaced") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let head = sb.head(&dir);
    let blob = sb
        .git_input(&dir, &["hash-object", "-w", "--stdin"], b"a blob\n")
        .trim()
        .to_owned();
    sb.git(&dir, &["replace", "-f", &head, &blob]);

    assert_eq!(
        sb.open(&dir)
            .candidates(&short(&head[..12]))
            .expect("listed"),
        vec![Candidate::Commit(hash(&head))]
    );
}

// ---- a journal that is not kept -------------------------------------------------

#[test]
fn a_journal_that_is_set_off_and_has_no_file_has_no_position() {
    let Some(sb) = Sandbox::new("off") else {
        return;
    };
    let dir = sb.repo("r");
    sb.git(&dir, &["config", "core.logAllRefUpdates", "false"]);
    sb.commit(&dir, "first");

    let marks = marks_of(&sb, &dir);
    assert_eq!(
        mark_of(&marks, &dir),
        JournalMark::NoPosition(NoPositionAtMark::Off)
    );
    // It is not listed after the call, since a journal turned off is not on.
    let now = sb.open(&dir).now().expect("the journals are listed");
    assert!(now.journals().journals().is_empty());
}

#[test]
fn a_journal_cut_during_the_call_is_off_now() {
    let Some(sb) = Sandbox::new("cut") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");

    let seen = spans(&sb, &dir, || {
        sb.git(&dir, &["config", "core.logAllRefUpdates", "false"]);
        fs::remove_file(dir.join(".git").join("logs").join("HEAD"))
            .expect("the journal's file is removed");
    });

    assert!(matches!(
        &seen.marked()[&id_of(&dir)],
        MarkedOutcome::Kept {
            outcome: KeptOutcome::NotRead(NotRead::OffNow),
            ..
        }
    ));
}

#[test]
fn a_journal_that_is_on_but_has_no_entry_yet_has_no_position() {
    let Some(sb) = Sandbox::new("no_entries") else {
        return;
    };
    let dir = sb.repo("r");

    assert_eq!(
        mark_of(&marks_of(&sb, &dir), &dir),
        JournalMark::NoPosition(NoPositionAtMark::NoEntries)
    );
}

#[test]
fn the_setting_is_read_as_git_reads_it_in_every_file_it_is_set_in() {
    let Some(sb) = Sandbox::new("settings") else {
        return;
    };

    // Written without `=`, the setting is listed without a value. Some versions of
    // git refuse it for this setting, and the refusal is shown; the others read it
    // as true. Either is an answer, and neither is a failure to understand it.
    let valueless = sb.repo("valueless");
    let config = valueless.join(".git").join("config");
    let mut written = fs::read_to_string(&config).expect("the config is read");
    written.push_str("[core]\n\tlogAllRefUpdates\n");
    fs::write(&config, written).expect("the config is written");
    match sb
        .adapter()
        .open(&WorkingDir::new(valueless.clone()))
        .and_then(|opened| match opened {
            Opened::Repository(repository) => repository.marks().map(Some),
            Opened::NotARepository | Opened::OtherObjectNames => Ok(None),
        }) {
        Err(RepositoryError::Refused { .. }) => {}
        Ok(Some(marks)) => assert!(
            matches!(
                mark_of(&marks, &valueless),
                JournalMark::NoPosition(NoPositionAtMark::NoEntries) | JournalMark::Kept(_)
            ),
            "read as true"
        ),
        other => panic!("expected an answer, got {other:?}"),
    }

    // Not set in the repository, and false in the user's file.
    let global = sb.path("global.config");
    fs::write(&global, "[core]\n\tlogAllRefUpdates = FALSE\n").expect("the file is written");
    let unset = sb.repo("unset");
    sb.git(&unset, &["config", "--unset", "core.logAllRefUpdates"]);
    let adapter = GitRepositories::with_env("git", sb.env_with("GIT_CONFIG_GLOBAL", &global));
    let marks = open_with(&adapter, &unset)
        .marks()
        .expect("the marks are taken");
    assert_eq!(
        mark_of(&marks, &unset),
        JournalMark::NoPosition(NoPositionAtMark::Off)
    );

    // Not set anywhere: a repository with a working directory keeps its journal.
    assert_eq!(
        mark_of(&marks_of(&sb, &unset), &unset),
        JournalMark::NoPosition(NoPositionAtMark::NoEntries)
    );

    // A form of references in the user's file is not the repository's.
    let kept = sb.repo("kept");
    sb.commit(&kept, "first");
    fs::write(&global, "[extensions]\n\trefStorage = reftable\n").expect("the file is written");
    let marks = open_with(&adapter, &kept)
        .marks()
        .expect("the marks are taken");
    assert!(matches!(mark_of(&marks, &kept), JournalMark::Kept(_)));
}

// ---- what only moves HEAD -------------------------------------------------------

#[test]
fn a_checkout_a_reset_and_a_fast_forward_only_move_head() {
    let Some(sb) = Sandbox::new("moves") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "one");
    sb.commit(&dir, "two");
    let seen = spans(&sb, &dir, || {
        sb.git(&dir, &["checkout", "-b", "feat"]);
        sb.commit(&dir, "three");
        sb.git(&dir, &["checkout", "main"]);
        sb.git(&dir, &["merge", "--ff-only", "feat"]);
        sb.git(&dir, &["reset", "--hard", "HEAD~1"]);
    });

    assert_eq!(kinds(&seen), ["moved", "other", "moved", "moved", "moved"]);
}

#[test]
fn the_start_and_the_finish_of_a_rebase_only_move_head() {
    let Some(sb) = Sandbox::new("rebase") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "base");
    sb.git(&dir, &["checkout", "-b", "side"]);
    sb.commit(&dir, "on side");
    sb.git(&dir, &["checkout", "main"]);
    sb.commit(&dir, "on main");
    sb.git(&dir, &["checkout", "side"]);
    let seen = spans(&sb, &dir, || {
        sb.git(&dir, &["rebase", "main"]);
    });

    assert_eq!(kinds(&seen), ["moved", "other", "moved"]);
}

#[test]
fn a_fast_forward_by_pull_only_moves_head() {
    let Some(sb) = Sandbox::new("pull") else {
        return;
    };
    let origin = sb.repo("origin");
    sb.commit(&origin, "one");
    let clone = sb.path("clone");
    sb.git(sb.root(), &["clone", text(&origin), text(&clone)]);
    sb.commit(&origin, "two");
    let seen = spans(&sb, &clone, || {
        sb.git(&clone, &["pull", "--ff-only"]);
    });

    let journal = fs::read_to_string(clone.join(".git").join("logs").join("HEAD"))
        .expect("the journal is read");
    let words = journal
        .lines()
        .last()
        .and_then(|line| line.split_once('\t'))
        .map(|(_, words)| words.to_owned())
        .expect("the last line has words");
    assert!(
        words.starts_with("pull") && words.ends_with(": Fast-forward"),
        "the words of the journal for a fast-forward by pull: {words}"
    );
    assert_eq!(kinds(&seen), ["moved"]);
}

// ---- a reading one entry off ----------------------------------------------------

#[test]
fn the_position_taken_after_a_checkout_holds_for_the_commit_made_after_it() {
    let Some(sb) = Sandbox::new("position") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    sb.git(&dir, &["checkout", "-b", "feat"]);
    let first = sb.head(&dir);
    let seen = spans(&sb, &dir, || {
        sb.commit(&dir, "second");
    });

    let added = seen.added();
    assert_eq!(added.len(), 1);
    assert_eq!(
        added[0].entry(),
        &JournalEntry::new(hash(&sb.head(&dir)), made_after(&first))
    );
    // Two entries at the mark (the commit and the checkout), so the commit after
    // them is the third.
    assert_eq!(added[0].place().get().get(), 3);
}

// ---- a directory that cannot be opened, and a git that fails --------------------

#[test]
fn a_directory_in_no_repository_is_told_from_a_broken_repository() {
    let Some(sb) = Sandbox::new("not_a_repository") else {
        return;
    };
    let plain = sb.path("plain");
    fs::create_dir(&plain).expect("the directory is made");
    assert!(matches!(
        sb.adapter().open(&WorkingDir::new(plain)),
        Ok(Opened::NotARepository)
    ));

    let dangling = sb.path("dangling");
    fs::create_dir(&dangling).expect("the directory is made");
    fs::write(
        dangling.join(".git"),
        "gitdir: /srv/gone/.git/worktrees/x\n",
    )
    .expect("the file is written");
    let error = open_error(&sb.adapter(), &dangling);
    assert!(
        matches!(
            error,
            RepositoryError::Refused {
                step: RepositoryStep::Open,
                ..
            }
        ),
        "{error}"
    );
    // What git says of it begins otherwise than of a search that found nothing.
    let said = String::from_utf8_lossy(&sb.git_output(&dangling, &["rev-parse"]).stderr)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    assert!(said.starts_with("fatal: "), "{said}");
    assert!(
        !said.starts_with("fatal: not a git repository (or any "),
        "{said}"
    );
}

#[test]
fn a_working_directory_that_is_not_there_is_refused_and_a_program_that_is_not_there_is_unreachable()
{
    let Some(sb) = Sandbox::new("not_there") else {
        return;
    };
    let error = open_error(&sb.adapter(), &sb.path("nowhere"));
    match error {
        RepositoryError::Refused { step, reason } => {
            assert_eq!(step, RepositoryStep::Open);
            assert_eq!(reason, "the hook's working directory is not there");
        }
        other => panic!("expected a refusal, got {other}"),
    }

    let dir = sb.repo("r");
    let adapter = GitRepositories::with_env("/srv/no-such-git", sb.env());
    match open_error(&adapter, &dir) {
        RepositoryError::Unreachable { step, source } => {
            assert_eq!(step, RepositoryStep::Open);
            assert_eq!(source.kind(), io::ErrorKind::NotFound);
        }
        other => panic!("expected an unreachable git, got {other}"),
    }
}

#[test]
fn a_git_dir_in_the_environment_does_not_move_git_to_another_repository() {
    let Some(sb) = Sandbox::new("git_dir") else {
        return;
    };
    let dir = sb.repo("r");
    sb.commit(&dir, "first");
    let adapter = GitRepositories::with_env("git", sb.env_with("GIT_DIR", "/srv/nowhere/.git"));

    let marks = open_with(&adapter, &dir)
        .marks()
        .expect("the marks are taken");
    assert!(matches!(mark_of(&marks, &dir), JournalMark::Kept(_)));
}

#[test]
fn a_repository_that_names_its_objects_by_sha256_is_not_read() {
    if !has_git(2, 29, "a repository of SHA-256") {
        return;
    }
    let Some(sb) = Sandbox::new("sha256") else {
        return;
    };
    let dir = sb.path("r");
    sb.git(
        sb.root(),
        &["init", "--object-format=sha256", "-b", "main", text(&dir)],
    );

    assert!(matches!(
        sb.adapter().open(&WorkingDir::new(dir)),
        Ok(Opened::OtherObjectNames)
    ));
}

#[test]
fn a_repository_whose_references_are_not_files_has_journals_that_cannot_be_read() {
    if !has_git(2, 45, "a repository of reftable") {
        return;
    }
    let Some(sb) = Sandbox::new("reftable") else {
        return;
    };
    let dir = sb.path("r");
    sb.git(
        sb.root(),
        &["init", "--ref-format=reftable", "-b", "main", text(&dir)],
    );
    sb.commit(&dir, "first");

    let repository = sb.open(&dir);
    let marks = repository.marks().expect("the marks are taken");
    assert_eq!(
        mark_of(&marks, &dir),
        JournalMark::NoPosition(NoPositionAtMark::Unreadable)
    );
    let now = repository.now().expect("the journals are listed");
    assert_eq!(
        now.journals().journals().get(&id_of(&dir)),
        Some(&NowState::Unreadable)
    );
}

// ---- stand-ins for git ----------------------------------------------------------

#[cfg(unix)]
mod stand_in {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    use std::thread;

    use super::*;

    /// A program that is a script of `sh`, in the directory of the test.
    ///
    /// A file just written cannot be run while another thread's fork still holds a
    /// copy of the descriptor it was written through ("Text file busy"), so the
    /// script is run once, to no effect, until that is over; the adapter under test
    /// then runs a script that can be run.
    pub fn program(sb: &Sandbox, name: &str, script: &str) -> PathBuf {
        let path = sb.path(name);
        let ready = "case \"$1\" in --stand-in-ready) exit 0 ;; esac";
        fs::write(&path, format!("#!/bin/sh\n{ready}\n{script}\n")).expect("the script is written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .expect("the script can be run");
        for _ in 0..100 {
            match Command::new(&path).arg("--stand-in-ready").status() {
                Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(status) => {
                    assert!(status.success(), "the script is run");
                    return path;
                }
                Err(error) => panic!("the script is not run: {error}"),
            }
        }
        panic!("the script stayed busy");
    }

    /// How many lines the file holds: how many times a script wrote one.
    pub fn lines(path: &Path) -> usize {
        fs::read_to_string(path).map_or(0, |text| text.lines().count())
    }

    /// The text of the file once it is there, which a script that was started
    /// writes at its start.
    pub fn written(path: &Path) -> String {
        for _ in 0..200 {
            if let Ok(text) = fs::read_to_string(path)
                && text.ends_with('\n')
            {
                return text;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("{} was not written", path.display());
    }

    /// Whether the process with this id is gone, collected as well as ended.
    #[cfg(target_os = "linux")]
    pub fn is_gone(pid: &str) -> bool {
        !Path::new("/proc").join(pid.trim()).exists()
    }

    #[cfg(not(target_os = "linux"))]
    pub fn is_gone(_pid: &str) -> bool {
        eprintln!("not checked: that a process is gone is read from /proc, and this is not Linux");
        true
    }
}

/// A repository made for a stand-in to be run in; none when git is too old for the
/// adapter.
#[cfg(unix)]
fn stood_in(name: &str) -> Option<(Sandbox, PathBuf)> {
    let sb = Sandbox::new(name)?;
    let dir = sb.repo("r");
    Some((sb, dir))
}

#[cfg(unix)]
#[test]
fn a_working_directory_that_cannot_be_searched_is_refused() {
    use std::os::unix::fs::PermissionsExt;

    let Some(sb) = Sandbox::new("unsearchable") else {
        return;
    };
    let dir = sb.path("closed");
    fs::create_dir(&dir).expect("the directory is made");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o000)).expect("the mode is set");
    // Whoever may search it anyway (root) cannot be refused: nothing to check.
    let searchable = fs::metadata(dir.join(".")).is_ok();
    let error = if searchable {
        None
    } else {
        Some(open_error(&sb.adapter(), &dir))
    };
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("the mode is reset");

    match error {
        None => eprintln!("not checked: the directory can be searched by this user"),
        Some(RepositoryError::Refused { step, reason }) => {
            assert_eq!(step, RepositoryStep::Open);
            assert_eq!(reason, "the hook's working directory cannot be read");
        }
        Some(other) => panic!("expected a refusal, got {other}"),
    }
}

#[cfg(unix)]
#[test]
fn a_failure_of_rev_parse_is_a_search_that_found_nothing_or_a_refusal() {
    let Some((sb, dir)) = stood_in("stand_in_rev_parse") else {
        return;
    };
    let searched = stand_in::program(
        &sb,
        "searched",
        "case \"$1\" in rev-parse)\n  echo 'fatal: not a git repository (or any parent up to mount point /srv)' >&2\n  echo 'Stopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).' >&2\n  exit 128 ;;\nesac\nexec git \"$@\"",
    );
    assert!(matches!(
        GitRepositories::with_env(searched, sb.env()).open(&WorkingDir::new(dir.clone())),
        Ok(Opened::NotARepository)
    ));

    let unknown = stand_in::program(
        &sb,
        "unknown",
        "case \"$1\" in rev-parse)\n  echo 'fatal: something nobody foresaw' >&2\n  exit 128 ;;\nesac\nexec git \"$@\"",
    );
    match open_error(&GitRepositories::with_env(unknown, sb.env()), &dir) {
        RepositoryError::Refused { step, reason } => {
            assert_eq!(step, RepositoryStep::Open);
            assert_eq!(
                reason,
                "git exited with status 128: fatal: something nobody foresaw"
            );
        }
        other => panic!("expected a refusal, got {other}"),
    }

    let killed = stand_in::program(&sb, "killed", "kill -9 $$");
    match open_error(&GitRepositories::with_env(killed, sb.env()), &dir) {
        RepositoryError::Refused { reason, .. } => {
            assert_eq!(reason, "git was ended by a signal");
        }
        other => panic!("expected a refusal, got {other}"),
    }
}

#[cfg(unix)]
#[test]
fn a_setting_that_is_not_there_is_none_and_any_other_failure_of_config_is_a_refusal() {
    let Some((sb, dir)) = stood_in("stand_in_config") else {
        return;
    };

    // Exit code 1 of `config` is "no such setting": a repository with a working
    // directory keeps its journal, and there is none yet.
    let none = stand_in::program(
        &sb,
        "none",
        "case \"$1\" in config) exit 1 ;; esac\nexec git \"$@\"",
    );
    let marks = open_with(&GitRepositories::with_env(none, sb.env()), &dir)
        .marks()
        .expect("the marks are taken");
    assert_eq!(
        mark_of(&marks, &dir),
        JournalMark::NoPosition(NoPositionAtMark::NoEntries)
    );

    let failing = stand_in::program(
        &sb,
        "failing",
        "case \"$1\" in config)\n  echo 'fatal: bad config' >&2\n  exit 3 ;;\nesac\nexec git \"$@\"",
    );
    match open_error(&GitRepositories::with_env(failing, sb.env()), &dir) {
        RepositoryError::Refused { step, reason } => {
            assert_eq!(step, RepositoryStep::Open);
            assert_eq!(reason, "git exited with status 3: fatal: bad config");
        }
        other => panic!("expected a refusal, got {other}"),
    }

    let odd = stand_in::program(
        &sb,
        "odd",
        "case \"$1\" in config) printf 'core.logallrefupdates'; exit 0 ;; esac\nexec git \"$@\"",
    );
    let error = open_error(&GitRepositories::with_env(odd, sb.env()), &dir);
    assert!(
        matches!(
            error,
            RepositoryError::Unexpected {
                step: RepositoryStep::Open,
                ..
            }
        ),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn an_object_that_does_not_begin_with_the_short_hash_is_an_answer_not_understood() {
    let Some((sb, dir)) = stood_in("stand_in_lookup") else {
        return;
    };
    sb.commit(&dir, "first");
    let program = stand_in::program(
        &sb,
        "lookup",
        "case \"$2\" in\n  --disambiguate=*) echo 1111111111111111111111111111111111111111; exit 0 ;;\n  cat-file) echo '1111111111111111111111111111111111111111 commit'; exit 0 ;;\nesac\nexec git \"$@\"",
    );
    let repository = open_with(&GitRepositories::with_env(program, sb.env()), &dir);

    match repository.candidates(&short("abcd")) {
        Err(RepositoryError::Unexpected { step, .. }) => {
            assert_eq!(step, RepositoryStep::Candidates);
        }
        other => panic!("expected an answer not understood, got {other:?}"),
    }
    // The same answer to a short hash it begins with is an answer.
    assert_eq!(
        repository
            .candidates(&short("1111"))
            .expect("the candidates are listed"),
        vec![Candidate::Commit(hash(&"1".repeat(40)))]
    );
}

#[cfg(unix)]
#[test]
fn a_process_that_runs_past_the_deadline_is_killed_and_collected() {
    let Some((sb, dir)) = stood_in("stand_in_sleeping") else {
        return;
    };
    let pid = sb.path("pid");
    let program = stand_in::program(
        &sb,
        "sleeping",
        &format!("echo $$ > '{}'\nexec sleep 30", text(&pid)),
    );
    let adapter = GitRepositories::with_env(program, sb.env()).with_budget(Duration::from_secs(2));

    let started = Instant::now();
    match open_error(&adapter, &dir) {
        RepositoryError::Unreachable { step, source } => {
            assert_eq!(step, RepositoryStep::Open);
            assert_eq!(source.kind(), io::ErrorKind::TimedOut);
        }
        other => panic!("expected an unreachable git, got {other}"),
    }
    assert!(started.elapsed() < Duration::from_secs(10));
    let pid = stand_in::written(&pid);
    assert!(stand_in::is_gone(&pid), "process {pid} is left");
}

#[cfg(unix)]
#[test]
fn nothing_is_started_once_the_deadline_has_passed() {
    let Some((sb, dir)) = stood_in("stand_in_after_deadline") else {
        return;
    };
    sb.commit(&dir, "first");
    let runs = sb.path("runs");
    let program = stand_in::program(
        &sb,
        "slow_listing",
        &format!(
            "echo \"$1\" >> '{}'\ncase \"$1\" in worktree) exec sleep 30 ;; esac\nexec git \"$@\"",
            text(&runs)
        ),
    );
    // Long enough for the three processes of opening whatever the load; only the
    // listing, which sleeps, takes the rest of it.
    let adapter = GitRepositories::with_env(program, sb.env()).with_budget(Duration::from_secs(3));
    let repository = open_with(&adapter, &dir);
    let before = stand_in::lines(&runs);

    let started = Instant::now();
    match repository.now() {
        Err(RepositoryError::Unreachable { step, source }) => {
            assert_eq!(step, RepositoryStep::Worktrees);
            assert_eq!(source.kind(), io::ErrorKind::TimedOut);
        }
        other => panic!("expected the listing to time out, got {other:?}"),
    }
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(stand_in::lines(&runs), before + 1);

    match repository.candidates(&short("abcd")) {
        Err(RepositoryError::Unreachable { step, source }) => {
            assert_eq!(step, RepositoryStep::Candidates);
            assert_eq!(source.kind(), io::ErrorKind::TimedOut);
        }
        other => panic!("expected no process to be started, got {other:?}"),
    }
    match repository.marks() {
        Err(RepositoryError::Unreachable { step, .. }) => {
            assert_eq!(step, RepositoryStep::Worktrees);
        }
        other => panic!("expected no process to be started, got {other:?}"),
    }
    assert_eq!(stand_in::lines(&runs), before + 1);
}
