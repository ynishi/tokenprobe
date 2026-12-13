//! `links`: lists which run made which commit and on what evidence, which
//! commits are not linked and why, and splits the calls by whether their run
//! has a link (REQ-11, REQ-12, REQ-13, REQ-27, REQ-31; ADR-11, ADR-77).
//!
//! ```text
//! --estimates ─> EvidencePolicy ─┐   (made once, in `super`)
//! --prices FILE ─> Pricing ──────┤
//! Ledger::links(scope, policy, pricing) ─> LinkAccount ─> LinksOutput ─> text | JSON
//!                                  │         the links of the range, where each commit's
//!                                  │         replacements lead, the share, the readings,
//!                                  │         and the calls split by run part
//!                                  `─ the whole ledger is read whatever `--session` says
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - It decides nothing and counts nothing: the one call of
//!   [`Ledger::links`] gives every value the output writes, and the output
//!   writes them. Which commits a session's range has, where a replacement
//!   leads, which run has a link and what the parts add up to are the core's
//!   ([`tokenprobe::domain::link_account::LinkAccount`]).
//! - The evidence policy is made from `--estimates` in one place, `super`'s
//!   `policy_of`, and the output says which it was, from the account.
//! - The price table is read before the ledger is opened (in `super`), so a
//!   table that is wrong is refused with no ledger touched. `report` reads it
//!   after the ledger is opened; the order is the only difference.
//! - The exit code is 0 whatever is found: `links` asks no question.
//!
//! # Errors
//!
//! The same as `report`'s ([`super::error`]), with `Links` for what the ledger's
//! links could not be read from.

use tokenprobe::domain::ids::SessionId;
use tokenprobe::domain::link::links::EvidencePolicy;
use tokenprobe::domain::price::Pricing;
use tokenprobe::infra::ledger::Ledger;

use super::location::Location;
use super::output::LinksOutput;
use super::{CliError, Finished, render, scope};

/// The links of `session` (or of all sessions) in `ledger`, worked out under
/// `policy` and priced as `pricing` says.
pub(super) fn run(
    json: bool,
    ledger: &Ledger,
    location: Location,
    session: Option<&SessionId>,
    policy: EvidencePolicy,
    pricing: &Pricing<'_>,
) -> Result<Finished, CliError> {
    let account = ledger
        .links(&scope(session), policy, pricing)
        .map_err(CliError::Links)?;
    let unreadable_records = ledger.unreadable_count().map_err(CliError::Unreadable)?;
    let output = LinksOutput::new(location, session, &account, unreadable_records)?;
    render(json, &output, LinksOutput::text).map(Finished::done)
}
