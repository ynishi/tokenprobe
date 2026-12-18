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
//!   [`ports::DifferingLog`], [`ports::UnreadableLog`],
//!   [`ports::CorrectionStore`], [`ports::IdSource`],
//!   [`ports::Clock`]), the trait of a reader of past calls
//!   ([`ports::TranscriptSource`]), the trait of a reader of the kind of a call
//!   ([`ports::KindReader`]) and the values that cross them
//!   ([`ports::Scope`], [`ports::Envelope`], [`ports::AdapterId`],
//!   [`ports::KindSource`],
//!   [`ports::PutOutcome`], [`ports::TranscriptBatch`], [`ports::EventBatch`],
//!   [`ports::IgnoredLines`], [`ports::IgnoredEvents`],
//!   [`ports::UnreadableInput`]) with their errors.
//! - [`ports::hook`]: the ports of the hooks before and after a tool call
//!   ([`ports::hook::Repositories`], [`ports::hook::Repository`],
//!   [`ports::hook::MarkStore`], [`ports::hook::SightingStore`]) and the value a
//!   hook's reader hands over ([`ports::hook::HookRead`]).
//! - [`ingest`]: receive facts and keep them once each, setting a fact that
//!   differs from the stored one apart.
//! - [`import`]: read a source of past calls, record what it could not read,
//!   and ingest the facts it did.
//! - [`receive`]: take in an [`ports::EventBatch`] an adapter made from a
//!   delivery of events, record what it could not read, and ingest the facts it
//!   did. [`import`] and [`receive`] take a batch in through one function.
//! - [`calls`]: read the ledger and build [`crate::domain::call::Calls`], the
//!   one way in for every figure, with the kind of each call's event as a
//!   [`ports::KindReader`] reads it and the list the kinds were read with.
//! - [`hook`]: take in a hook before a tool call (keep the mark of each journal
//!   of HEAD) and a hook after it (keep the commit sighting, when it is worth
//!   keeping), record an input that cannot be read, and read the sightings back
//!   as the links take them.
//! - [`links`]: read every call, every sighting and every correction of the
//!   ledger and hand them to [`crate::domain::link_account::LinkAccount::of`],
//!   which works out the links, where each commit's replacements lead and the
//!   calls split by whether their run has a link.
//! - [`correction`]: record that a run made a commit, or did not, as a
//!   correction that follows the last correction of the commit, and read the
//!   corrections back as one chain for each commit
//!   ([`ports::CorrectionStore`]).
//! - [`outcomes`]: read what [`links`] reads and hand it, with an outcome
//!   definition, to [`crate::domain::outcome::OutcomeAccount::of`], routing
//!   each row's question to the repository or the pull request evidence
//!   ([`ports::outcome`]); a row whose reader is not given is off.
//! - [`measure`]: read the calls once, judge them as [`outcomes`] does, count
//!   the unreadable records by session ([`ports::UnreadableLog`]), and hand the
//!   account and what counts against the range to
//!   [`crate::domain::measure::MeasureReport::of`], which reconciles the calls
//!   of the account's own range.
//! - [`label`]: give a session a word for its kind of work, as a label that
//!   follows the last label of the session, and read the labels back as one
//!   chain for each session ([`ports::LabelStore`]).
//! - [`kept`]: what keeping a record of a chain once came to, for [`label`] and
//!   [`correction`].
//! - [`classes`]: read every observation and label and hand the calls of the
//!   range, the agents' names their facts carry ([`ports::TraitReader`]) and the
//!   labels, with a set of rules, to
//!   [`crate::domain::classify::ClassAccount::of`].
//! - [`classed_outcomes`]: the outcomes of a range and the classes of the same
//!   calls, from one read of the ledger, with the counts by kind and state they
//!   give together.
//!
//! The outside world's formats and errors are translated in [`crate::infra`],
//! at the edge, so that nothing past this layer sees them.

pub mod calls;
pub mod classed_outcomes;
pub mod classes;
pub mod correction;
pub mod hook;
pub mod import;
pub mod ingest;
mod intake;
pub mod kept;
pub mod label;
pub mod links;
pub mod measure;
pub mod outcomes;
pub mod ports;
pub mod receive;
pub mod work;

#[cfg(test)]
mod fakes;
