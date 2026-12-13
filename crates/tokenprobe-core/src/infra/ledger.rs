//! The ledger, composed: the file store, the id source and the clock, wired once.
//!
//! A caller outside the crate opens a [`Ledger`] with [`open`] and calls
//! [`Ledger::ingest`], [`Ledger::import_transcripts`], [`Ledger::receive_events`],
//! [`Ledger::hook`], [`Ledger::calls`] and [`Ledger::links`]; it never builds the
//! parts or passes
//! ports itself, so the wiring is written in one place.
//!
//! ```text
//! open(dir) ──> Ledger { FileLedger, UuidV7Ids, SystemClock, the adapters' ids,
//!                        the reader of kinds, GitRepositories }
//!
//! write path   Ledger::ingest
//!                ──> app::ingest::ingest(files, files, ids, clock, adapter, facts)
//!              Ledger::import_transcripts(path)
//!                ──> app::import::import(TranscriptFiles(path), files, files, files,
//!                                        ids, clock, the adapter's id)
//!              Ledger::receive_events(body)
//!                ──> claude_code::decode(body) ──> EventBatch
//!                ──> app::receive::receive(batch, files, files, files,
//!                                          ids, clock, the events adapter's id)
//!              Ledger::hook(input)
//!                ──> claude_code::read_hook_from(input) ──> HookRead
//!                ──> app::hook::take_hook(read, git, files, files, files,
//!                                         clock, the hook adapter's id)
//! read path    Ledger::read_calls ──> app::calls::calls(files, files, kinds, scope)
//!              Ledger::calls      ──> read_calls, without what the kinds were read with
//!              Ledger::links      ──> app::links::links(files, files, kinds, files, scope,
//!                                                       policy, pricing)
//!              Ledger::unreadable_count ──> files.count()
//! ```
//!
//! Invariants: a ledger is one directory (REQ-34) and sends nothing anywhere
//! (REQ-35). A `&Ledger` can be shared between threads: facts ingested at once
//! are kept once each, because the file store lets exactly one writer create the
//! file of a key (see [`crate::infra::fact_store::files`]).
//!
//! # Errors
//!
//! [`open`] returns an [`OpenError`]: [`OpenError::Store`] when the directory
//! cannot be created, and [`OpenError::Adapter`] when the name or
//! version of an adapter is refused, which is a defect of the build
//! (a unit test checks the constants). [`Ledger::ingest`] returns an [`IngestError`],
//! [`Ledger::import_transcripts`] an [`ImportError`], [`Ledger::receive_events`]
//! a [`ReceiveError`], [`Ledger::hook`] a [`HookError`], [`Ledger::calls`] a
//! [`ReadError`], [`Ledger::links`] a [`ReadLinksError`] and
//! [`Ledger::unreadable_count`] a [`StoreError`]; the module
//! docs of [`crate::app::ingest`], [`crate::app::import`],
//! [`crate::app::receive`], [`crate::app::hook`], [`crate::app::calls`],
//! [`crate::app::links`], [`crate::app::ports`] and [`crate::infra::claude_code`]
//! say what each means and how to fix it. [`Ledger::hook`] never fails for the
//! input it is given: an input that cannot be read is recorded as such and is no
//! error.

use std::io::Read;
use std::path::Path;

use crate::app::calls::{ReadCalls, ReadError, calls};
use crate::app::hook::{HookError, HookOutcome, HookPorts, take_hook};
use crate::app::import::{ImportError, ImportReport, import};
use crate::app::ingest::{IngestError, IngestReport, ingest};
use crate::app::links::{ReadLinksError, links};
use crate::app::ports::{AdapterId, AdapterIdError, Scope, StoreError, UnreadableLog};
use crate::app::receive::{ReceiveError, ReceiveReport, receive};
use crate::domain::call::Calls;
use crate::domain::link::links::EvidencePolicy;
use crate::domain::link_account::LinkAccount;
use crate::domain::observation::Fact;
use crate::domain::price::Pricing;
use crate::infra::claude_code::{
    ClaudeCodeKinds, TranscriptFiles, adapter_id, decode, events_adapter_id, hook_adapter_id,
    kind_reader, read_hook_from,
};
use crate::infra::clock::SystemClock;
use crate::infra::fact_store::files::FileLedger;
use crate::infra::git::GitRepositories;
use crate::infra::ids::UuidV7Ids;

/// A ledger kept in one directory, with the ids and the clock it needs.
#[derive(Debug)]
pub struct Ledger {
    files: FileLedger,
    ids: UuidV7Ids,
    clock: SystemClock,
    transcript_adapter: AdapterId,
    events_adapter: AdapterId,
    hook_adapter: AdapterId,
    kinds: ClaudeCodeKinds,
    git: GitRepositories,
}

/// Why a ledger could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The directory could not be created.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The name or version of an adapter is refused. The adapters' names and
    /// versions are constants of this build, so this is a defect of the build
    /// and not of the directory.
    #[error(transparent)]
    Adapter(#[from] AdapterIdError),
}

/// Opens the ledger in `dir`, creating the directory when it is missing.
///
/// Opening removes nothing: a temporary file an interrupted write left stays,
/// is never read and stops no write.
pub fn open(dir: &Path) -> Result<Ledger, OpenError> {
    Ok(Ledger {
        files: FileLedger::open(dir)?,
        ids: UuidV7Ids,
        clock: SystemClock,
        transcript_adapter: adapter_id()?,
        events_adapter: events_adapter_id()?,
        hook_adapter: hook_adapter_id()?,
        kinds: kind_reader()?,
        git: GitRepositories::new(),
    })
}

impl Ledger {
    /// The same ledger, taking the repository of a hook through `git` instead of
    /// the opener it was given by [`open`]: another environment or another
    /// deadline.
    #[must_use]
    pub fn with_git(mut self, git: GitRepositories) -> Ledger {
        self.git = git;
        self
    }

    /// Receives `facts`, read by `adapter`, and reports how many were new, the
    /// same as stored, or different from what is stored.
    pub fn ingest(
        &self,
        adapter: &AdapterId,
        facts: impl IntoIterator<Item = Fact>,
    ) -> Result<IngestReport, IngestError> {
        ingest(
            &self.files,
            &self.files,
            &self.ids,
            &self.clock,
            adapter,
            facts,
        )
    }

    /// Reads the session records at `path` (what the transcript adapter takes,
    /// see [`crate::infra::claude_code`]) and receives what they hold: the facts
    /// into the ledger, and a record of each line that could not be read.
    pub fn import_transcripts(&self, path: &Path) -> Result<ImportReport, ImportError> {
        import(
            &TranscriptFiles::new(path),
            &self.files,
            &self.files,
            &self.files,
            &self.ids,
            &self.clock,
            &self.transcript_adapter,
        )
    }

    /// Reads one request body of the provider's log export (see
    /// [`crate::infra::claude_code::decode`]) and receives what it holds: the
    /// facts into the ledger, and a record of each input that could not be read.
    pub fn receive_events(&self, body: &[u8]) -> Result<ReceiveReport, ReceiveError> {
        receive(
            decode(body),
            &self.files,
            &self.files,
            &self.files,
            &self.ids,
            &self.clock,
            &self.events_adapter,
        )
    }

    /// Reads one input of a hook (see [`crate::infra::claude_code::read_hook_from`])
    /// from `input`, to its end, and takes it in: keeps the mark before a call,
    /// keeps the sighting after it when it is worth keeping, and records an input
    /// that cannot be read. The repository the hook ran in is read with
    /// [`GitRepositories`], and the outcome says what was done and what could not
    /// be asked of the repository.
    pub fn hook(&self, input: &mut dyn Read) -> Result<HookOutcome, HookError> {
        take_hook(
            read_hook_from(input),
            &HookPorts {
                repositories: &self.git,
                marks: &self.files,
                sightings: &self.files,
                unreadable: &self.files,
                clock: &self.clock,
                adapter: &self.hook_adapter,
            },
        )
    }

    /// How many unreadable inputs the ledger holds a record of.
    pub fn unreadable_count(&self) -> Result<u64, StoreError> {
        self.files.count()
    }

    /// The calls of `scope`, built from what the ledger holds, with what their
    /// kinds were read with.
    pub fn read_calls(&self, scope: &Scope) -> Result<ReadCalls, ReadError> {
        calls(&self.files, &self.files, &self.kinds, scope)
    }

    /// The calls of `scope`, built from what the ledger holds: what
    /// [`Ledger::read_calls`] returns, without what the kinds were read with.
    pub fn calls(&self, scope: &Scope) -> Result<Calls, ReadError> {
        self.read_calls(scope).map(ReadCalls::into_calls)
    }

    /// What `links` reports for `scope`: the links of every call and every
    /// sighting of the ledger, worked out under `policy`, kept to the session of
    /// `scope` when it is one, with the calls of the range split by whether
    /// their run has a link and priced as `pricing` says.
    pub fn links(
        &self,
        scope: &Scope,
        policy: EvidencePolicy,
        pricing: &Pricing<'_>,
    ) -> Result<LinkAccount, ReadLinksError> {
        links(
            &self.files,
            &self.files,
            &self.kinds,
            &self.files,
            scope,
            policy,
            pricing,
        )
    }
}
