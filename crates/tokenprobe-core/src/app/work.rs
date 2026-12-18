//! Work: keep the mark that starts, continues or stops a piece of work, and
//! stamp a prompt with the work open when it is submitted (REQ-40; ADR-106).
//!
//! ```text
//! mark(asked, scope, made_in)                    stamp(prompt, dir)
//!   scope_of ──────> WorkScope                     read_marks ── Err ─> Undecided
//!     a directory in no worktree ─> NoWorktree     worktree_of(dir) ─ Err ─> Undecided
//!   read_marks ────> WorkMarks::new(store.marks())  process.work()
//!   clock.now() once ─> made_at                    Stamped::decide(..)
//!   CheckedMark::of(asked, scope, .., marks)        put_stamp
//!     Err(refused) ─> WorkError::Refused              Created ─> Receipt::Stored
//!     Ok(checked)                                     Exists(first)
//!       put_mark  Created ─> read back ─> Kept::New     ─> Receipt::Found(first.compare)
//!                 Exists(kept) ─ checked.against(&kept)
//!                    Ok ──> Kept::Already
//!                    Err ─> WorkError::Refused(RecordedAtOnce)
//!
//! read_place_facts ── submissions, stamps, tool call records, run starts,
//!                      instructions (no marks) ─> PlaceFacts
//!                      the lines of the calls (export, the sorted entries)
//! read_work_facts ─── read_place_facts, then read_marks ─> WorkFacts
//!                      report --by work
//! ```
//!
//! Invariants:
//!
//! - Every judgement is the domain's: whether a mark is accepted and which mark
//!   it follows is `CheckedMark::of`, whether the marks make one chain per scope
//!   is `WorkMarks::new`, and what a prompt is stamped with is `Stamped::decide`.
//!   The store never compares (ADR-38).
//! - Nothing is written for a mark that is refused. A mark written stays.
//! - A stamp is written for every prompt the hook takes, whatever could be read:
//!   what could not be read is the stamp's own value (`Undecided`), so a hook
//!   that ran and could not decide is told apart from no hook.
//! - A stamp received again leaves the first one as the stamp of the prompt;
//!   the receipt says whether the second said the same.
//!
//! # Errors
//!
//! [`WorkError`] says which step failed: `Marks` ([`ReadMarksError`]), `Store`
//! and `Clock` ([`crate::app::ports`]), `Repository` (the worktree could not be
//! asked), `NoWorktree` (the directory is in none), `Refused` (the message says
//! why and what to do; nothing was written), and `KeptUnread` and `Lost`, after
//! the mark was written ([`WorkError::was_written`]). [`stamp`] fails only with
//! [`StoreError`], when the stamp itself cannot be written. [`read_place_facts`]
//! fails with [`StoreError`] alone; [`read_work_facts`] with [`ReadWorkError`].

use std::collections::BTreeSet;

use crate::app::hook::{Receipt, receive_once};
use crate::app::kept::{KeepOutcome, keep_once};
use crate::app::ports::hook::{RepositoryError, WorkingDir};
use crate::app::ports::tie::{InstructionStore, RunStartStore, ToolCallStore};
use crate::app::ports::work::{ProcessWork, WorkStore, Worktrees};
use crate::app::ports::{AdapterId, Clock, ClockError, StoreError, SubmissionStore};
use crate::domain::ids::SessionId;
use crate::domain::nonempty::NonEmpty;
use crate::domain::place::PlaceFacts;
use crate::domain::prompt::{PromptRef, Submissions};
use crate::domain::uncounted::{Damaged, DamagedFile, cut_after_unread};
use crate::domain::work::{
    BrokenWorkMarks, CheckedMark, KeptWorkMark, PromptStamp, StampField, Stamped, Stamps,
    Undecided, WorkAsked, WorkId, WorkMarks, WorkRefused, WorkScope, WorktreeSeen,
};

/// The ports a work mark is kept through, and the adapter it is kept as.
pub struct WorkPorts<'a> {
    /// The work marks.
    pub store: &'a dyn WorkStore,
    /// What tells the worktree of a directory.
    pub worktrees: &'a dyn Worktrees,
    /// The time a mark is made at.
    pub clock: &'a dyn Clock,
    /// The adapter the mark is kept as.
    pub adapter: &'a AdapterId,
}

/// The ports a prompt is stamped through, and the adapter it is kept as.
pub struct StampPorts<'a> {
    /// The work marks and the stamps.
    pub store: &'a dyn WorkStore,
    /// What tells the worktree of a directory.
    pub worktrees: &'a dyn Worktrees,
    /// The variable of the agent's environment.
    pub process: &'a dyn ProcessWork,
    /// The adapter the stamp is kept as.
    pub adapter: &'a AdapterId,
}

/// The scope a command names, before the worktree of its directory is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeAsked {
    /// The prompts of this session.
    Session(SessionId),
    /// The worktree this directory is in.
    WorktreeOf(WorkingDir),
}

/// Why the work marks could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadMarksError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The marks of a scope are not one chain. The message names the marks to
    /// move out of the ledger.
    #[error(transparent)]
    Broken(#[from] BrokenWorkMarks),
}

/// Why a work mark could not be kept, or a scope could not be told.
#[derive(Debug, thiserror::Error)]
pub enum WorkError {
    /// The work marks could not be read.
    #[error(transparent)]
    Marks(#[from] ReadMarksError),
    /// A store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The clock could not be read.
    #[error(transparent)]
    Clock(#[from] ClockError),
    /// The worktree of the directory could not be asked.
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    /// The directory is in no worktree, so it names no scope.
    #[error(
        "this directory is in no worktree; run the command inside a repository, or name a session \
         with `--session`"
    )]
    NoWorktree,
    /// Work mark files cannot be read, so what a scope has open cannot be told
    /// and no mark is added. The scope of an unreadable file is not known, so
    /// any such file stops every mark.
    #[error(
        "{} work mark file(s) of the ledger cannot be read, the first is {}, so what is open cannot \
         be told; `tokenprobe work status` lists them: restore them from a backup, or move them \
         out of the ledger, and run the command again",
        .count,
        .first
    )]
    DamagedMarks {
        /// How many work mark files cannot be read, those left out because they
        /// follow one included.
        count: u64,
        /// Where the first of them is, below the ledger.
        first: String,
    },
    /// The mark is not accepted.
    #[error(transparent)]
    Refused(#[from] WorkRefused),
    /// The mark was written, and the marks could not be read again to find it.
    #[error("the work marks cannot be read again after the mark was written")]
    KeptUnread(#[source] ReadMarksError),
    /// The mark was written and is not among the marks read again.
    #[error("the work mark written is not among the marks read again")]
    Lost,
}

impl WorkError {
    /// Whether the mark was written before this failed.
    pub fn was_written(&self) -> bool {
        matches!(self, Self::KeptUnread(_) | Self::Lost)
    }
}

/// What keeping a work mark came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marked {
    kept: KeepOutcome<KeptWorkMark>,
    closed: Option<WorkId>,
}

impl Marked {
    /// The mark as the ledger holds it, and how it was kept.
    pub fn kept(&self) -> &KeepOutcome<KeptWorkMark> {
        &self.kept
    }

    /// The work the mark closed: the work that was open, when the mark stopped
    /// it or started another.
    pub fn closed(&self) -> Option<&WorkId> {
        self.closed.as_ref()
    }
}

/// The reason given for a mark left out because one before it in its chain
/// cannot be read.
const FOLLOWS_UNREAD: &str =
    "it follows a work mark that cannot be read, so it is left out with that one";

/// Every work mark kept, put in one chain for each scope, and the files that
/// could not be read (ADR-85).
///
/// A mark that cannot be read costs itself and every mark that follows it in
/// its chain: each of those is left out and counted with it as a damaged file.
///
/// # Errors
///
/// [`ReadMarksError`]: the store failed, or the marks of a scope are not one
/// chain.
pub fn read_marks(store: &dyn WorkStore) -> Result<(WorkMarks, Damaged), ReadMarksError> {
    let (kept, mut damaged) = store.marks()?.into_parts();
    let unread: BTreeSet<String> = damaged
        .files()
        .iter()
        .map(|file| file.location().to_owned())
        .collect();
    let (standing, cut) = cut_after_unread(
        kept,
        KeptWorkMark::key,
        |item| item.mark().after(),
        |key| unread.contains(&store.mark_location(key)),
    );
    for item in cut {
        damaged.push(DamagedFile::new(
            store.mark_location(item.key()),
            FOLLOWS_UNREAD.to_owned(),
        ));
    }
    Ok((WorkMarks::new(standing)?, damaged))
}

/// Every stamp kept, and the files that could not be read.
///
/// # Errors
///
/// [`StoreError`]: the store failed.
pub fn read_stamps(store: &dyn WorkStore) -> Result<(Stamps, Damaged), StoreError> {
    let (kept, damaged) = store.stamps()?.into_parts();
    Ok((Stamps::new(kept), damaged))
}

/// Why the facts of work could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadWorkError {
    /// The prompt submissions or the prompt stamps could not be read.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The work marks could not be read.
    #[error(transparent)]
    Marks(#[from] ReadMarksError),
}

/// Reads what a place on the axis of work is decided from: the prompt
/// submissions, the prompt stamps, the records of tool calls, the starts of
/// subagents' runs and the instructions their calls answer, of the whole
/// ledger, with the files of those kinds that could not be read. The work marks
/// are not read, so marks that are not one chain do not stop the lines of the
/// calls. A ledger with none of the records of runs gives empty ones.
///
/// # Errors
///
/// [`StoreError`]: one of the kinds could not be listed.
pub fn read_place_facts(
    submissions: &dyn SubmissionStore,
    work: &dyn WorkStore,
    records: &dyn ToolCallStore,
    starts: &dyn RunStartStore,
    instructions: &dyn InstructionStore,
) -> Result<PlaceFacts, StoreError> {
    let (kept, mut damaged) = submissions.submissions()?.into_parts();
    let (stamps, damaged_stamps) = read_stamps(work)?;
    damaged.absorb(damaged_stamps);
    let (records, damaged_records) = records.tool_call_records()?.into_parts();
    damaged.absorb(damaged_records);
    let (starts, damaged_starts) = starts.run_starts()?.into_parts();
    damaged.absorb(damaged_starts);
    let (instructions, damaged_instructions) = instructions.call_instructions()?.into_parts();
    damaged.absorb(damaged_instructions);
    Ok(PlaceFacts::new(
        Submissions::new(kept),
        stamps,
        records,
        starts,
        instructions,
        damaged,
    ))
}

/// What a ledger holds about work, read once: the facts a call is placed by
/// ([`PlaceFacts`]) and the work marks. Each file that could not be read is
/// held once: a file of the place facts in them, a mark file beside the marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkFacts {
    placed: PlaceFacts,
    marks: WorkMarks,
    mark_damaged: Damaged,
}

impl WorkFacts {
    /// The facts a call is placed by; [`PlaceFacts::place_of`] says where.
    pub fn placed(&self) -> &PlaceFacts {
        &self.placed
    }

    /// The work marks.
    pub fn marks(&self) -> &WorkMarks {
        &self.marks
    }

    /// The files of the place facts and the work mark files of the whole
    /// ledger that could not be read: those of `placed`, then the mark files.
    pub fn damaged(&self) -> impl Iterator<Item = &DamagedFile> + '_ {
        self.placed
            .damaged()
            .files()
            .iter()
            .chain(self.mark_damaged.files())
    }
}

/// Reads what the ledger holds about work: [`read_place_facts`], then the marks.
///
/// # Errors
///
/// [`ReadWorkError`]: a store failed, or the marks of a scope are not one chain.
pub fn read_work_facts(
    submissions: &dyn SubmissionStore,
    work: &dyn WorkStore,
    records: &dyn ToolCallStore,
    starts: &dyn RunStartStore,
    instructions: &dyn InstructionStore,
) -> Result<WorkFacts, ReadWorkError> {
    let placed = read_place_facts(submissions, work, records, starts, instructions)?;
    let (marks, mark_damaged) = read_marks(work)?;
    Ok(WorkFacts {
        placed,
        marks,
        mark_damaged,
    })
}

/// The scope `asked` names: a session as it is, a directory as its worktree.
///
/// # Errors
///
/// [`WorkError::Repository`]: the worktree could not be asked;
/// [`WorkError::NoWorktree`]: the directory is in none.
pub fn scope_of(asked: ScopeAsked, worktrees: &dyn Worktrees) -> Result<WorkScope, WorkError> {
    match asked {
        ScopeAsked::Session(session) => Ok(WorkScope::Session(session)),
        ScopeAsked::WorktreeOf(dir) => match worktrees.worktree_of(&dir)? {
            Some(worktree) => Ok(WorkScope::Worktree(worktree)),
            None => Err(WorkError::NoWorktree),
        },
    }
}

/// Keeps the mark `asked` makes in `scope`, after the scope's last mark, or says
/// why it is not accepted. `made_in` is the session the agent's environment
/// names for the command, if any: data of the mark.
///
/// # Errors
///
/// [`WorkError`], each variant as its doc says.
pub fn mark(
    asked: WorkAsked,
    scope: ScopeAsked,
    made_in: Option<SessionId>,
    ports: &WorkPorts<'_>,
) -> Result<Marked, WorkError> {
    let scope = scope_of(scope, ports.worktrees)?;
    let (marks, damaged) = read_marks(ports.store)?;
    if let Some(first) = damaged.files().first() {
        return Err(WorkError::DamagedMarks {
            count: damaged.count(),
            first: first.location().to_owned(),
        });
    }
    let made_at = ports.clock.now()?;
    let checked = CheckedMark::of(asked, scope, made_in, made_at, &marks)?;
    let put = ports.store.put_mark(&checked, ports.adapter)?;
    let kept = keep_once(
        put,
        || {
            let (now, _) = read_marks(ports.store).map_err(WorkError::KeptUnread)?;
            let wanted = checked.mark();
            now.chain(wanted.scope())
                .iter()
                .find(|kept| kept.mark().after() == wanted.after())
                .cloned()
                .ok_or(WorkError::Lost)
        },
        |found| checked.against(found).map_err(WorkError::from),
    )?;
    Ok(Marked {
        kept,
        closed: checked.closed().cloned(),
    })
}

/// Stamps `prompt`, submitted in `dir`, with the work its sources name, and
/// keeps the stamp under the name of the prompt, once.
///
/// What cannot be read does not stop it: marks that cannot be read, a worktree
/// that cannot be told (a missing `dir` included) and a variable that is not an
/// id each make the stamp `Undecided`, which is written as the stamp.
///
/// # Errors
///
/// [`StoreError`]: the stamp could not be written or read back; nothing of it
/// was kept.
pub fn stamp(
    prompt: &PromptRef,
    dir: Option<&WorkingDir>,
    ports: &StampPorts<'_>,
) -> Result<(PromptStamp, Receipt<StampField>), StoreError> {
    let stamped = match read_marks(ports.store) {
        Err(_) => Stamped::Undecided(Undecided::MarksNotRead),
        // A mark that cannot be read is left out with every mark after it, so
        // the chain that is left may say that work is open which a mark not
        // read closed. The scope of an unreadable file is not known, so any
        // such file leaves every stamp undecided.
        Ok((_, damaged)) if damaged.count() > 0 => Stamped::Undecided(Undecided::MarksNotRead),
        Ok((marks, _)) => {
            let worktree = match dir.map(|dir| ports.worktrees.worktree_of(dir)) {
                Some(Ok(Some(worktree))) => WorktreeSeen::In(worktree),
                Some(Ok(None)) => WorktreeSeen::Outside,
                Some(Err(_)) | None => WorktreeSeen::NotRead,
            };
            Stamped::decide(prompt.session(), worktree, &ports.process.work(), &marks)
        }
    };
    let stamp = PromptStamp::new(prompt.clone(), stamped);
    let put = ports.store.put_stamp(&stamp, ports.adapter)?;
    let receipt = receive_once(
        put,
        |first| first.compare(&stamp),
        // The first stamp is the stamp of the prompt; a later one that differs is
        // told by the receipt and kept nowhere.
        |_: &NonEmpty<StampField>| Ok(()),
    )?;
    Ok((stamp, receipt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fakes::{FakeProcessWork, FakeWorkStore, FakeWorktrees, FixedClock};
    use crate::app::kept::Kept;
    use crate::domain::compare::Comparison;
    use crate::domain::ids::PromptId;
    use crate::domain::time::Timestamp;
    use crate::domain::work::{StampSource, VariableSeen, WorktreeRef};

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-work", "1.0.0").expect("valid")
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn session(text: &str) -> SessionId {
        SessionId::try_from(text).expect("valid")
    }

    fn dir() -> WorkingDir {
        WorkingDir::new("/srv/tokenprobe-test/repo".into())
    }

    fn tree() -> WorktreeRef {
        WorktreeRef::from_sha256(&[7; 32])
    }

    fn start(id: &str) -> WorkAsked {
        WorkAsked::Start {
            work: work(id),
            label: None,
        }
    }

    fn prompt(session_text: &str, prompt_text: &str) -> PromptRef {
        PromptRef::new(
            session(session_text),
            PromptId::try_from(prompt_text).expect("valid"),
        )
    }

    struct Rig {
        store: FakeWorkStore,
        worktrees: FakeWorktrees,
        process: FakeProcessWork,
        clock: FixedClock,
        adapter: AdapterId,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                store: FakeWorkStore::default(),
                worktrees: FakeWorktrees::in_worktree(tree()),
                process: FakeProcessWork(VariableSeen::NotSet),
                clock: FixedClock(Ok(Timestamp::from_unix_nanos(5))),
                adapter: adapter(),
            }
        }

        fn mark(&self, asked: WorkAsked, scope: ScopeAsked) -> Result<Marked, WorkError> {
            mark(
                asked,
                scope,
                None,
                &WorkPorts {
                    store: &self.store,
                    worktrees: &self.worktrees,
                    clock: &self.clock,
                    adapter: &self.adapter,
                },
            )
        }

        fn stamp(
            &self,
            prompt: &PromptRef,
            dir: Option<&WorkingDir>,
        ) -> (PromptStamp, Receipt<StampField>) {
            stamp(
                prompt,
                dir,
                &StampPorts {
                    store: &self.store,
                    worktrees: &self.worktrees,
                    process: &self.process,
                    adapter: &self.adapter,
                },
            )
            .expect("stamped")
        }
    }

    #[test]
    fn a_mark_is_kept_after_the_last_one_of_its_scope_and_says_what_it_closed() {
        let rig = Rig::new();
        let first = rig
            .mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        assert_eq!(first.kept().kept(), Kept::New);
        assert_eq!(first.closed(), None);
        assert_eq!(first.kept().record().mark().after(), None);
        let second = rig
            .mark(start("b"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        assert_eq!(second.closed(), Some(&work("a")));
        assert_eq!(
            second.kept().record().mark().after(),
            Some(first.kept().record().key())
        );
        assert_eq!(rig.store.marks_kept().len(), 2);
    }

    #[test]
    fn a_refused_mark_writes_nothing() {
        let rig = Rig::new();
        let refused = rig
            .mark(WorkAsked::Stop, ScopeAsked::Session(session("s1")))
            .expect_err("refused");
        assert!(matches!(
            refused,
            WorkError::Refused(WorkRefused::NothingOpen)
        ));
        assert!(!refused.was_written());
        assert!(rig.store.marks_kept().is_empty());
    }

    #[test]
    fn a_directory_in_no_worktree_names_no_scope() {
        let mut rig = Rig::new();
        rig.worktrees = FakeWorktrees::outside();
        let refused = rig
            .mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect_err("refused");
        assert!(matches!(refused, WorkError::NoWorktree));
        assert!(rig.store.marks_kept().is_empty());
    }

    #[test]
    fn a_prompt_is_stamped_with_the_work_open_in_its_worktree() {
        let rig = Rig::new();
        rig.mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let (stamp, receipt) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(receipt, Receipt::Stored);
        assert_eq!(
            stamp.stamped(),
            &Stamped::work(work("a"), BTreeSet::from([StampSource::WorktreeScope]))
                .expect("a source")
        );
    }

    #[test]
    fn the_first_stamp_of_a_prompt_stays_when_the_work_changes() {
        let rig = Rig::new();
        let (first, _) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(first.stamped(), &Stamped::NoWork);
        rig.mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let (_, receipt) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert!(matches!(receipt, Receipt::Found(Comparison::Differs(_))));
        let (stamps, _) = read_stamps(&rig.store).expect("read");
        assert_eq!(stamps.of(&prompt("s1", "p1")), Some(&Stamped::NoWork));
        // A later prompt takes the work.
        let (later, _) = rig.stamp(&prompt("s1", "p2"), Some(&dir()));
        assert!(matches!(later.stamped(), Stamped::Work(_)));
    }

    #[test]
    fn a_mark_file_that_cannot_be_read_leaves_every_stamp_undecided_and_stops_every_mark() {
        // The scope has `start a` and then a stop whose file cannot be read: what
        // is left of the chain says that `a` is open, which the stop closed.
        let rig = Rig::new();
        rig.mark(start("a"), ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let stop = rig
            .mark(WorkAsked::Stop, ScopeAsked::WorktreeOf(dir()))
            .expect("kept");
        let mut rig = rig;
        rig.store = FakeWorkStore::holding_unread(
            rig.store.marks_kept(),
            vec![stop.kept().record().clone()],
        );

        let (stamp, _) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::MarksNotRead)
        );
        // No mark is added on a chain that cannot be read whole.
        let refused = rig
            .mark(start("b"), ScopeAsked::WorktreeOf(dir()))
            .expect_err("refused");
        assert!(
            matches!(refused, WorkError::DamagedMarks { count: 1, .. }),
            "{refused:?}"
        );
        assert!(!refused.was_written());
        assert_eq!(rig.store.marks_kept().len(), 2);
    }

    #[test]
    fn what_cannot_be_read_is_written_as_an_undecided_stamp() {
        let mut rig = Rig::new();
        rig.worktrees = FakeWorktrees::failing();
        let (stamp, _) = rig.stamp(&prompt("s1", "p1"), Some(&dir()));
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::WorktreeNotRead)
        );
        let rig = Rig::new();
        let (stamp, _) = rig.stamp(&prompt("s1", "p2"), None);
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::WorktreeNotRead)
        );
        let mut rig = Rig::new();
        rig.store = FakeWorkStore::failing_marks();
        let (stamp, _) = rig.stamp(&prompt("s1", "p3"), Some(&dir()));
        assert_eq!(
            stamp.stamped(),
            &Stamped::Undecided(Undecided::MarksNotRead)
        );
        let (stamps, _) = read_stamps(&rig.store).expect("read");
        assert!(stamps.of(&prompt("s1", "p3")).is_some());
    }
}
