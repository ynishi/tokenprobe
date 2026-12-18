//! The repository of a hook, read with `git`: whether a directory is in a
//! repository, the position of each worktree's journal of `HEAD` and what each
//! says after a call, and what a short hash may name.
//!
//! [`GitRepositories`] implements [`Repositories`], and what it opens implements
//! [`Repository`]. This is the
//! one place that knows git's words (the output of `rev-parse`, the list of
//! worktrees, the lines and words of a reflog, the summary line of a commit); the
//! use cases decide with the domain and see none of them (ADR-60, ADR-61, ADR-64,
//! ADR-70). A [`Repository`] returns what is
//! there and decides nothing: whether marks were taken in it, which commit a short
//! hash names and what a journal says after a call are the domain's.
//!
//! # What it reads
//!
//! ```text
//! open(dir)         rev-parse --path-format=absolute --git-common-dir
//!                             --show-object-format --is-bare-repository
//!                     128 and "fatal: not a git repository (or any "  -> NotARepository
//!                     sha256                                          -> OtherObjectNames
//!                   config --local --null --get-regexp ^extensions\.refstorage$
//!                   config         --null --get-regexp ^core\.logallrefupdates$
//!                     -> the repository: its common directory, bare or not,
//!                        the form of its references, the setting of its journals
//!
//! marks() | now()   worktree list --porcelain -z            once per repository
//!                     -> the worktrees that are there, the main one first, and
//!                        the file of each one's journal
//!                   each journal's file, read whole
//!                     -> kept_journal -> a mark | a state now | a tail
//!
//! tail(question)    the journal's file, read whole; no process
//!
//! candidates(short) rev-parse --disambiguate=<short>
//!                   cat-file --batch-check='%(objectname) %(objecttype)'
//!                                                     when it listed any
//!                     -> HashLookup::new -> the candidates, or "not understood"
//! ```
//!
//! A journal is the file `logs/HEAD` of the repository (the main worktree) or of
//! the directory git keeps for a worktree, read directly: git has no command that
//! prints the old and the new value of each entry. Only the line a mark counts,
//! and the lines from the place asked, are parsed. A line is read for its two
//! names and the words that follow its first tab; the name, the mail and the time
//! before the tab, and the subject after the words, are not read into any value
//! (ADR-64).
//!
//! The summary line of a commit made, `[<branch> <short>] <subject>`, is read by
//! `summary::short_hashes`, which the reader of an agent's tool output calls: the
//! lines git prints when it only moves `HEAD` say where `HEAD` is and name no commit
//! made (ADR-70).
//!
//! # Processes and the deadline
//!
//! A hook before a call runs four processes: the `rev-parse`, the two `config`
//! reads of opening, and the listing of worktrees. A hook after one runs those
//! four, and for each short hash printed one more (none listed) or two (the
//! listing, then the types).
//!
//! A hook has one deadline, [`GitRepositories::DEFAULT_BUDGET`] from the moment
//! [`Repositories::open`] is called, and every process waits for what is left of
//! it and no longer. A process
//! still running at the deadline is killed and collected, and the answer is
//! [`RepositoryError::Unreachable`] with the kind [`std::io::ErrorKind::TimedOut`]
//! at the step it was waited for. After that no process is started: `marks`, `now`
//! and `candidates` answer the same way at once, and `tail`, which starts none,
//! is unaffected. The deadline is counted from the open, so what the use case does
//! between two asks (reading a store, say) takes from it too. The worst a hook
//! waits for git is the deadline, with the time to kill a process, a grace of 50
//! milliseconds for a process that ended at the deadline to hand over what it
//! printed, and the time to read a file; it does not grow with the number of
//! short hashes. 3 s is long next to what a whole hook takes, measured through
//! the command at about 120 ms at most on a machine that is not busy (ADR-64), and
//! short next to the time a hook may hold an agent (ADR-80).
//! [`GitRepositories::with_budget`] sets it.
//!
//! Every process runs in the hook's working directory with `LC_ALL=C` and
//! `GIT_OPTIONAL_LOCKS=0`. The variables a hook inherits that would send git to
//! another repository (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_COMMON_DIR`,
//! `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`,
//! `GIT_NAMESPACE`), that add settings (`GIT_CONFIG`, `GIT_CONFIG_PARAMETERS`,
//! `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_*`, `GIT_CONFIG_VALUE_*`) or that change
//! what git prints (`GIT_TRACE*`) are removed, those given to
//! [`GitRepositories::with_env`] included; `GIT_CONFIG_GLOBAL`,
//! `GIT_CONFIG_NOSYSTEM` and the rest are left, since they say where settings are
//! read from. The types of objects are asked without replacement refs.
//!
//! # Invariants
//!
//! - "There is none" and "it could not be read" are two answers. A directory that
//!   git searched and found in no repository is `Opened::NotARepository`; a
//!   `.git` file that points to a directory that is gone, a damaged repository and
//!   a directory of another owner are refusals. A setting git says it does not
//!   have (exit code 1) is no setting; any other failure of `config` is a refusal.
//!   A journal that cannot be read is its own [`Tail`] and
//!   removes no other.
//! - A journal is read once for the hook after a call: `now` reads each one, and
//!   `tail` answers from what `now` found, so a journal that grows between the two
//!   asks says what it said when it was listed, and one journal never says two
//!   things in one hook.
//! - Whether a journal is kept is one decision: a file that is there is read
//!   whatever the setting says (git appends to it even when it is set off); a file
//!   that is not there is on when the setting is true, off when it is false, and
//!   when there is none, on in a repository with a working directory and off in a
//!   bare one; a setting of another value, and a form of references that is not
//!   files, make the journal unreadable. The journals of the worktrees are told
//!   by this one rule from the setting of the directory the hook ran in.
//! - Lines are counted in one place: the lines that end in a newline. A line being
//!   written is not counted, so the place of an entry is the same whenever it is
//!   read, and the line a mark counted is the first one read from its place.
//! - What an entry is, an amend, a move of `HEAD` to a commit that was there or
//!   anything else, is told in one place, from the words of the line. Words that
//!   are not known, and a line with none, are anything else (ADR-70).
//! - What a short hash may name is what git lists and the domain accepts: every
//!   object given begins with the short hash, which
//!   [`HashLookup::new`](crate::domain::commit::HashLookup::new) checks and this
//!   module does not. A list that does not is
//!   [`RepositoryError::Unexpected`], an answer not understood.
//! - A worktree whose directory is gone and that git would prune is not listed, so
//!   a journal asked of it is `Tail::WorktreeGone`. A worktree for which no
//!   directory of git's, or more than one, names its path, or whose directories
//!   could not all be read (one that is not there is no failure to read), is
//!   listed, with a journal that is unreadable. The worktree that lasts as long as the repository
//!   is the first one listed, the main one.
//!
//! # Limits
//!
//! - Only repositories that name their objects by 40 hexadecimal characters are
//!   read; a repository of SHA-256 is `Opened::OtherObjectNames`.
//! - Only references stored as files have journals that are read: the journals of
//!   any other form, reftable included, are unreadable.
//! - The setting of keeping journals is read from the directory the hook ran in
//!   and applied to every worktree. A repository with a setting for each
//!   worktree (`extensions.worktreeConfig`) is not told apart: a journal that is
//!   not there may be told off or on by the setting of another worktree.
//! - The summary line is read wherever it is. A command that shows the log of a
//!   commit prints lines of that form, and their short hashes are read; ADR-60
//!   accepts that, because what the short hash names is told by the repository.
//! - The variables that are left (`GIT_CEILING_DIRECTORIES`,
//!   `GIT_DISCOVERY_ACROSS_FILESYSTEM` and the like) can change where git looks for
//!   a repository, and so which repository a directory is in.
//! - Whether the repository is bare is also the value seen from the directory the
//!   hook ran in.
//! - Paths are read as text: a path that is not UTF-8 is not understood. The
//!   least version of git is 2.36, the first whose `git worktree list` takes `-z`,
//!   which the list of worktrees is read with.
//! - The words of the journal for a fast-forward are those of `merge` and of
//!   `pull`; a pull that makes a commit is another entry.
//!
//! # Errors
//!
//! - [`RepositoryError::Unreachable`]: git could not be started (the program is
//!   not there or not usable: install it, or fix the path given to
//!   [`GitRepositories::with_env`]), the deadline passed (the kind of the error is
//!   `TimedOut`), or what git printed could not be read from its pipes or its end
//!   could not be waited for.
//! - [`RepositoryError::Refused`]: git was asked and refused, or the working
//!   directory of the hook is not there or cannot be read, or git was ended by a
//!   signal. The reason is the first line of what git said, and is shown and never
//!   kept.
//! - [`RepositoryError::Unexpected`]: git answered in a form that is not
//!   understood: a name that is not 40 hexadecimal characters, a type or a value
//!   it was not asked for, a different number of lines, a list of worktrees that
//!   does not begin with a path.
//! - [`RepositoryError::Duplicate`]: two worktrees were given one id.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::app::ports::hook::{
    Opened, Repositories, Repository, RepositoryError, RepositoryNow, RepositoryStep, WorkingDir,
};
use crate::app::ports::work::Worktrees as WorktreeTeller;
use crate::domain::commit::{Candidate, ShortHash};
use crate::domain::journal::{
    HeadMarks, HeadMarksError, JournalId, JournalPlace, JournalsNow, JournalsNowError, NowState,
    Tail, TailQuestion,
};
use crate::domain::nonempty::NonEmpty;
use crate::domain::work::WorktreeRef;

pub use self::evidence::GitEvidence;
use self::journal::KeptJournal;
use self::open::{Found, RefFormat, Setting};
use self::run::Runner;
pub(crate) use self::run::{Finished, Stopped, run_within};
use self::worktrees::{Listed, Worktrees};

mod evidence;
mod journal;
mod lookup;
mod open;
mod run;
pub(crate) mod summary;
mod worktrees;

/// The opener of a repository by `git`.
///
/// It holds how to start git and how long a hook may wait for it; it holds no
/// repository, so one value opens the repository of every hook.
#[derive(Debug, Clone)]
pub struct GitRepositories {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    budget: Duration,
}

impl GitRepositories {
    /// How long a hook may wait for git, from its open to its last answer: the
    /// deadline of an opener that was not given another by
    /// [`GitRepositories::with_budget`]. A caller that must not run longer than
    /// git may, as a hook's timeout must not, reads it from here (ADR-80).
    pub const DEFAULT_BUDGET: Duration = Duration::from_secs(3);

    /// The opener that runs `git` found on the `PATH`, with the environment of
    /// the process as it is, and a deadline of [`GitRepositories::DEFAULT_BUDGET`]
    /// for a hook.
    pub fn new() -> Self {
        Self::with_env("git", Vec::<(OsString, OsString)>::new())
    }

    /// The opener that runs `program` with `env` added to the environment of the
    /// process. The variables the module's doc lists as removed are removed after
    /// `env` is added, so one of them given here does not reach git.
    pub fn with_env<P, I, K, V>(program: P, env: I) -> Self
    where
        P: Into<PathBuf>,
        I: IntoIterator<Item = (K, V)>,
        K: Into<OsString>,
        V: Into<OsString>,
    {
        Self {
            program: program.into(),
            env: env
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            budget: Self::DEFAULT_BUDGET,
        }
    }

    /// The same opener with a deadline of `budget` for a hook.
    #[must_use]
    pub fn with_budget(mut self, budget: Duration) -> Self {
        self.budget = budget;
        self
    }
}

impl Default for GitRepositories {
    fn default() -> Self {
        Self::new()
    }
}

impl Repositories for GitRepositories {
    fn open(&self, dir: &WorkingDir) -> Result<Opened, RepositoryError> {
        let runner = Runner::new(
            self.program.clone(),
            self.env.clone(),
            Instant::now(),
            self.budget,
        );
        let facts = match open::open(&runner, dir.as_path())? {
            Found::NotARepository => return Ok(Opened::NotARepository),
            Found::OtherObjectNames => return Ok(Opened::OtherObjectNames),
            Found::Repository(facts) => facts,
        };
        Ok(Opened::Repository(Box::new(GitRepository {
            runner,
            dir: dir.as_path().to_path_buf(),
            common: facts.common,
            bare: facts.bare,
            format: facts.format,
            setting: facts.setting,
            worktrees: OnceCell::new(),
            seen: RefCell::new(BTreeMap::new()),
        })))
    }
}

/// What git says, and nothing else, when it is asked for the top directory of a
/// worktree in a repository that has none (a bare one): the first line of that
/// message begins so.
const NO_WORK_TREE: &str = "fatal: this operation must be run in a work tree";

impl WorktreeTeller for GitRepositories {
    /// One run of git: the top directory of the worktree `dir` is in, as git
    /// says it. The name is the SHA-256 of that path, and the path is dropped.
    fn worktree_of(&self, dir: &WorkingDir) -> Result<Option<WorktreeRef>, RepositoryError> {
        let step = RepositoryStep::Open;
        let runner = Runner::new(
            self.program.clone(),
            self.env.clone(),
            Instant::now(),
            self.budget,
        );
        let ran = runner.run(
            step,
            dir.as_path(),
            &["rev-parse", "--path-format=absolute", "--show-toplevel"],
        )?;
        if ran.code == 128 {
            let no_work_tree = ran
                .stderr
                .lines()
                .next()
                .is_some_and(|first| first.starts_with(NO_WORK_TREE));
            if no_work_tree || open::searched_and_not_found(&ran.stderr) {
                return Ok(None);
            }
        }
        let ran = ran.success(step)?;
        let text = ran.stdout_text(step)?;
        let top = text.strip_suffix('\n').unwrap_or(text);
        if top.is_empty() {
            return Err(run::unexpected(
                step,
                "git did not print the top directory of the worktree",
            ));
        }
        let digest: [u8; 32] = Sha256::digest(top.as_bytes()).into();
        Ok(Some(WorktreeRef::from_sha256(&digest)))
    }
}

/// One repository, as it is now.
struct GitRepository {
    runner: Runner,
    dir: PathBuf,
    common: PathBuf,
    bare: bool,
    format: RefFormat,
    setting: Setting,
    /// The worktrees as listed, once, when a listing succeeded; a failure is not
    /// kept, so the next ask lists again.
    worktrees: OnceCell<Worktrees>,
    /// What `now` found of each journal: `tail` answers from it, so that a journal
    /// is read once for the hook after a call and says one thing in it.
    seen: RefCell<BTreeMap<JournalId, KeptJournal>>,
}

impl GitRepository {
    /// The worktrees, listed on the first ask.
    fn listed(&self) -> Result<&Worktrees, RepositoryError> {
        if let Some(worktrees) = self.worktrees.get() {
            return Ok(worktrees);
        }
        let worktrees = worktrees::list(&self.runner, &self.dir, &self.common)?;
        Ok(self.worktrees.get_or_init(|| worktrees))
    }

    /// What is kept of the journal of `worktree`.
    fn kept(&self, worktree: &Listed) -> KeptJournal {
        match &worktree.journal {
            Some(file) => {
                journal::kept_journal(fs::read(file), self.setting, self.bare, self.format)
            }
            None => KeptJournal::Unreadable,
        }
    }

    /// What the journal `journal` holds from `place`: what `now` found of it, or,
    /// when `now` was not asked, read from its file. The one reading that `tail`
    /// is.
    fn read_from(&self, journal: &JournalId, place: JournalPlace) -> Tail {
        // `tail` starts no process: a repository whose worktrees were never listed
        // has no journal to read from.
        let Some(worktrees) = self.worktrees.get() else {
            return Tail::Unreadable;
        };
        let Some(worktree) = worktrees.all().find(|worktree| worktree.id == *journal) else {
            return Tail::WorktreeGone;
        };
        match self.seen.borrow().get(journal) {
            Some(kept) => journal::tail(kept, place),
            None => journal::tail(&self.kept(worktree), place),
        }
    }
}

impl Repository for GitRepository {
    fn marks(&self) -> Result<HeadMarks, RepositoryError> {
        let worktrees = self.listed()?;
        let mark = |worktree: &Listed| (worktree.id, journal::mark(self.kept(worktree)));
        let marks = NonEmpty::with_head(
            mark(&worktrees.main),
            worktrees.others.iter().map(mark).collect(),
        );
        HeadMarks::new(marks).map_err(|error| match error {
            HeadMarksError::Duplicate(id) => RepositoryError::Duplicate(id),
        })
    }

    fn now(&self) -> Result<RepositoryNow, RepositoryError> {
        let worktrees = self.listed()?;
        let kept: Vec<(JournalId, KeptJournal)> = worktrees
            .all()
            .map(|worktree| (worktree.id, self.kept(worktree)))
            .collect();
        let states: Vec<(JournalId, NowState)> = kept
            .iter()
            .filter_map(|(id, kept)| journal::now_state(kept).map(|state| (*id, state)))
            .collect();
        let journals = JournalsNow::new(states).map_err(|error| match error {
            JournalsNowError::Duplicate(id) => RepositoryError::Duplicate(id),
        })?;
        *self.seen.borrow_mut() = kept.into_iter().collect();
        Ok(RepositoryNow::new(worktrees.main.id, journals))
    }

    fn candidates(&self, short: &ShortHash) -> Result<Vec<Candidate>, RepositoryError> {
        lookup::candidates(&self.runner, &self.dir, short)
    }

    fn tail(&self, question: &TailQuestion) -> Tail {
        self.read_from(question.journal(), question.read_from())
    }
}
