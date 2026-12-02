//! The use cases: read what they need, decide with [`crate::domain`], record
//! the outcome.
//!
//! What a use case needs from the outside world is a port: a trait declared
//! here, by its consumer, and implemented in [`crate::infra`]. Code here calls
//! ports, never the file system, a process or the environment directly.
//!
//! What this layer holds:
//!
//! - [`ports`]: the traits of the ledger ([`ports::FactStore`],
//!   [`ports::DifferingLog`], [`ports::UnreadableLog`], [`ports::IdSource`],
//!   [`ports::Clock`]), the trait of a reader of past calls
//!   ([`ports::TranscriptSource`]) and the values that cross them
//!   ([`ports::Scope`], [`ports::Envelope`], [`ports::AdapterId`],
//!   [`ports::PutOutcome`], [`ports::TranscriptBatch`],
//!   [`ports::UnreadableInput`]) with their errors.
//! - [`ingest`]: receive facts and keep them once each, setting a fact that
//!   differs from the stored one apart.
//! - [`import`]: read a source of past calls, record what it could not read,
//!   and ingest the facts it did.
//! - [`calls`]: read the ledger and build [`crate::domain::call::Calls`], the
//!   one way in for every figure.
//!
//! The outside world's formats and errors are translated in [`crate::infra`],
//! at the edge, so that nothing past this layer sees them.

pub mod calls;
pub mod import;
pub mod ingest;
pub mod ports;

#[cfg(test)]
mod fakes;
