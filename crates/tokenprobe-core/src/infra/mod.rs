//! Adapters: the ports of [`crate::app`] implemented with real I/O (files,
//! processes, git, the network, the clock).
//!
//! What this layer holds:
//!
//! - [`fact_store`]: the ledger's file store, which keeps observations and
//!   differing observations as files in one directory
//!   ([`fact_store::files::FileLedger`]).
//! - [`ids`]: [`ids::UuidV7Ids`], the source of the ids observations are given.
//! - [`clock`]: [`clock::SystemClock`], the reader of the time of receipt.
//! - [`ledger`]: [`ledger::Ledger`] and [`ledger::open`], the one composition of
//!   the parts above. A caller outside the crate opens a ledger with it and
//!   never wires the parts itself.
//!
//! The outside world's formats and errors are translated here, at the edge,
//! so that nothing past this layer sees them. An adapter that grows large
//! moves to a crate of its own.

pub mod clock;
pub mod fact_store;
pub mod ids;
pub mod ledger;
