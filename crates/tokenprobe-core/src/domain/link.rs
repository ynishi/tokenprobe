//! What a commit sighting claims and the evidence it rests on (ADR-60, ADR-61,
//! ADR-63, ADR-66, ADR-70, ADR-71; REQ-10, REQ-11).
//!
//! ```text
//! hook before a call:  HeadMark { key: CallKey { session, call }, marks: HeadMarks }
//! hook after it:       CommitSighting { seen_at, content: SightingContent { run, call } }
//!                        call: Identified { id, end, span } | Unidentified { end }
//!                        end:  Succeeded(Printed*) | Failed
//!                        span: NoMark | Journals(JournalSpans)
//!
//! SightingContent::claims --> SightingClaims
//!   entries read as added, with places: JournalSpans::added        (ADR-61, ADR-68)
//!   entries that add a commit: Amend, Other; not Moved            (ADR-70)
//!   printed: HashLookup::resolve  One -> named; else ShortClaim,
//!            one per short hash, the first printed                 (ADR-60)
//!   per commit:  named and added     -> NamedAndAdded
//!                named, not added    -> NamedOnly
//!                added, not named    -> AddedOnly                  (ADR-63)
//!                added, call failed  -> AddedInFailedCall
//!
//! Evidence::strength:  NamedAndAdded -> Record; the others -> Estimate
//! SightingContent::compare: Same | Differs(fields)
//! SightingContent::identity: ByCall(key) | ByContent(content)         (ADR-60)
//! HeadMark::compare:        Same | Differs(Key?, Journal(id)*)
//! ```
//!
//! Invariants:
//!
//! - What a sighting claims is worked out by [`sighting::SightingContent::claims`]
//!   alone; whether an entry adds a commit is one match there. Which entries
//!   were read as added, and their places, come from the module of journals,
//!   which counts places once.
//! - Whether evidence is a record or an estimate is
//!   [`evidence::Evidence::strength`] alone.
//! - One entry is a journal, a place and an entry equal as a whole (ADR-68).
//! - What is not compared is outside the type that is: the time a sighting was
//!   seen is outside its content (ADR-71). Two marks are compared whole, the
//!   key included, as two facts are.
//! - Whether a sighting is identified by its call or by its content (ADR-60)
//!   is decided by [`sighting::SightingContent::identity`] alone; the name it
//!   is reported by is made from that.
//! - A sighting without the id of its call reads no journal, and a call that
//!   failed has no output read: their types hold no such field.
//! - A short hash whose answer could not be read is kept, apart from one that
//!   resolved to no commit.
//!
//! What a sighting alone cannot tell: whether another call's span holds the
//! same entry, which ADR-61 asks of a record. It is worked out over all the
//! sightings, not here.
//!
//! Limits:
//!
//! - An entry the journal states only moved HEAD adds no commit; an entry
//!   whose words the edge does not know counts as adding one (ADR-70).
//! - A commit named in the output whose only entries added only moved HEAD is
//!   claimed as named and not added, an estimate (ADR-61, ADR-70). The output is
//!   read for the lines git prints when it makes a commit; were a line that only
//!   says where HEAD now is read as naming a commit, a call that moved HEAD
//!   would claim that commit. A claim drawn from the output alone is still a
//!   claim when the rule for two runs is applied (ADR-61).
//! - The kinds of evidence are the ones a commit sighting gives; ADR-10's other
//!   kinds are added with the adapters that read them.
//!
//! The functions here return no error: what cannot be resolved or read is a
//! value.

pub mod evidence;
pub mod sighting;
