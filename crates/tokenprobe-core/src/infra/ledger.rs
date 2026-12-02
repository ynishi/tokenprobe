//! The ledger, composed: the file store, the id source and the clock, wired once.
//!
//! A caller outside the crate opens a [`Ledger`] with [`open`] and calls
//! [`Ledger::ingest`] and [`Ledger::calls`]; it never builds the parts or passes
//! ports itself, so the wiring is written in one place.
//!
//! ```text
//! open(dir) ──> Ledger { FileLedger, UuidV7Ids, SystemClock }
//!
//! write path   Ledger::ingest ──> app::ingest::ingest(files, files, ids, clock, adapter, facts)
//! read path    Ledger::calls  ──> app::calls::calls(files, files, scope)
//! ```
//!
//! Invariants: a ledger is one directory (REQ-34) and sends nothing anywhere
//! (REQ-35). A `&Ledger` can be shared between threads: facts ingested at once
//! are kept once each, because the file store lets exactly one writer create the
//! file of a key (see [`crate::infra::fact_store::files`]).
//!
//! # Errors
//!
//! [`open`] returns a [`StoreError`] when the directory cannot be created or
//! swept. [`Ledger::ingest`] returns an [`IngestError`] and [`Ledger::calls`] a
//! [`ReadError`]; the module docs of [`crate::app::ingest`],
//! [`crate::app::calls`] and [`crate::app::ports`] say what each means and how
//! to fix it.

use std::path::Path;

use crate::app::calls::{ReadError, calls};
use crate::app::ingest::{IngestError, IngestReport, ingest};
use crate::app::ports::{AdapterId, Scope, StoreError};
use crate::domain::call::Calls;
use crate::domain::observation::Fact;
use crate::infra::clock::SystemClock;
use crate::infra::fact_store::files::FileLedger;
use crate::infra::ids::UuidV7Ids;

/// A ledger kept in one directory, with the ids and the clock it needs.
#[derive(Debug)]
pub struct Ledger {
    files: FileLedger,
    ids: UuidV7Ids,
    clock: SystemClock,
}

/// Opens the ledger in `dir`, creating the directory when it is missing.
///
/// Opening removes the temporary files an interrupted write left behind.
pub fn open(dir: &Path) -> Result<Ledger, StoreError> {
    Ok(Ledger {
        files: FileLedger::open(dir)?,
        ids: UuidV7Ids,
        clock: SystemClock,
    })
}

impl Ledger {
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

    /// The calls of `scope`, built from what the ledger holds.
    pub fn calls(&self, scope: &Scope) -> Result<Calls, ReadError> {
        calls(&self.files, &self.files, scope)
    }
}
