//! What a commit sighting claims and the evidence it rests on, and the links,
//! the share linked and the replacements worked out from the sightings and the
//! calls of the ledger (ADR-60, ADR-61, ADR-62, ADR-63, ADR-65, ADR-66, ADR-70,
//! ADR-71, ADR-72, ADR-73, ADR-74, ADR-75, ADR-77, ADR-78, ADR-79, ADR-11;
//! REQ-10, REQ-11, REQ-14).
//!
//! ```text
//! hook before a call:  HeadMark { key: CallKey { session, call }, marks: HeadMarks }
//! hook after it:       CommitSighting { seen_at, content: SightingContent { run, call } }
//!                        call: Identified { id, end, span } | Unidentified { end }
//!                        end:  Succeeded(Printed*) | Failed
//!                        span: NoMark | MarkElsewhere | RepositoryUnread
//!                              | Journals(JournalSpans)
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
//! SightingContent::journals: NoCallId | NoMark | MarkElsewhere
//!                            | RepositoryUnread | Read(spans)     (ADR-61, ADR-75)
//! SightingContent::keeping:  Keep | Empty                         (ADR-75)
//! HeadMark::compare:        Same | Differs(Key?, Journal(id)*)
//! ```
//!
//! What the sightings of a ledger's runs add up to:
//!
//! ```text
//! KeptSightings::new(sightings)   each identity once, in the order of the names,
//!                                 the claims of each worked out once
//! SpanIndex::of(sightings)        the entries the claims hold, collected; a call's
//!                                 span is what JournalSpans::added read (ADR-72)
//! SpanIndex::standing(evidence)   Alone(strength) | Shared(entries)        (ADR-61)
//!
//! LinkAccount::of(calls, sightings, corrections, policy, session, pricing) is the
//!   one way in: it works out the links of the whole ledger, and then keeps a
//!   session's.
//! Links::of(calls, sightings, corrections, policy), per commit, in this order:
//!   standing Shared for a claim           -> Unlinked(SpansOverlap { entries, claims })
//!   two or more runs claim it             -> Unlinked(SeveralRuns)
//!   resolve + bind  Ambiguous             -> Unlinked(RunAmbiguous)
//!   strongest(claims) not admitted        -> Unlinked(EstimateNotCounted)
//!   else                                  -> Linked(Ledger(run) | NoCalls(seen))
//!   then settle(judgement, the commit's corrections)  -> Settled { decision }   (ADR-79)
//! Links::within(session)                  -> the commits a sighting of the session claims, and
//!                                            those a correction naming a run of the session
//!                                            decides, with what the whole ledger decided
//!                                            (ADR-77, ADR-79)
//!
//! Corrections::new(kept)               each commit's corrections in one chain  | BrokenChain
//! AdmittedCorrection::of(proposal, ..) accepts a correction, or says why not
//! settle(rule, chain, runs, policy)    Rule | Confirmed | Corrected, over the rule's judgement
//!
//! LinkShare::of(links): record | estimate | unlinked, over commits; ratio None over none
//! Readings::of(sightings): by SightingContent::journals, sightings that read no
//!                          journal, by why (no id, no mark, a mark of another
//!                          repository, a repository not read); journals by what
//!                          they said (JournalSpans::readings); the one place the
//!                          counts are worked out
//! ShortCounts::of(links): short hashes that name no commit, by reason, each
//!                         sighting's once                                 (ADR-73)
//! Replacements::of(sightings): amend entries held -> before, after, strength by standing
//! Replacements::follow(from, policy) -> Stands | Forked | Uncounted | Returns
//! ```
//!
//! Invariants:
//!
//! - What a sighting claims is worked out by [`sighting::SightingContent::claims`]
//!   alone; whether an entry adds a commit is one match there. Which entries
//!   were read as added, and their places, come from the module of journals,
//!   which counts places once.
//! - Whether something rests on a record or on an estimate is decided by one
//!   method for each kind of thing that can be the ground of a link:
//!   [`evidence::Evidence::strength`] for the evidence of a sighting, and
//!   [`correction::Correction::strength`] for a correction, which is made
//!   afterwards and so is an estimate (REQ-11, ADR-79).
//! - One entry is a journal, a place and an entry equal as a whole (ADR-68).
//! - What is not compared is outside the type that is: the time a sighting was
//!   seen is outside its content (ADR-71). Two marks are compared whole, the
//!   key included, as two facts are.
//! - Whether a sighting is identified by its call or by its content (ADR-60)
//!   is decided by [`sighting::SightingContent::identity`] alone; the name it
//!   is reported by is made from that.
//! - A sighting without the id of its call reads no journal, and a call that
//!   failed has no output read: their types hold no such field. Whether a
//!   sighting read the journals is [`sighting::SightingContent::journals`]
//!   alone. A call whose mark was taken in another repository, or whose
//!   repository could not be read, read none, and is told apart from a call that
//!   found no mark (ADR-75).
//! - Whether a sighting is worth keeping is [`sighting::SightingContent::keeping`]
//!   alone, and the counts in [`links::Readings`] are over the sightings kept
//!   (ADR-75).
//! - A short hash whose answer could not be read is kept, apart from one that
//!   resolved to no commit.
//! - A call's span is decided by the module of journals
//!   ([`crate::domain::journal::JournalSpans::added`]); whether another span
//!   holds an entry is one function of this module, and one entry is one equal
//!   [`crate::domain::journal::PlacedEntry`] (ADR-68).
//! - Which of the claims of one run on a commit is the stronger evidence is
//!   chosen in one place (`strongest`), and whether evidence counts is
//!   [`links::EvidencePolicy::admit`] alone (ADR-11). The strength of a
//!   replacement that two entries give is not that choice: it is the stronger
//!   of two [`evidence::Strength`] values (ADR-74).
//! - Each reason a commit is not linked means the reasons before it in
//!   [`links::UnlinkedReason`] did not hold. Two runs' claims leave a commit
//!   unlinked whatever the policy (ADR-61).
//! - [`links::KeptSightings`] holds each identity once and puts the sightings in
//!   the order of their names, so the links do not depend on the order they
//!   were given in, but for the order, in [`links::Links::shorts`], of two
//!   sightings without the id of their call that share a run and a time.
//! - The share is over the commits judged, each once; a short hash that names
//!   no commit is counted apart (ADR-73). A share over none has no value
//!   (REQ-31).
//! - A replacement is a record only when the claim of its after stands alone as
//!   a record (ADR-61, ADR-62). One pair from two entries is one replacement,
//!   the stronger (ADR-74). A before with two afters is a fork whatever their
//!   strength; the policy decides only whether a replacement is followed.
//! - A rule that follows replacements stops: it starts from the commit it
//!   follows and passes each commit once.
//!
//! What a sighting alone cannot tell: whether another call's span holds the
//! same entry, which ADR-61 asks of a record. It is worked out over all the
//! sightings, by one function that the rule of links and the replacements both
//! use, and both are made only by
//! [`link_account::LinkAccount::of`](crate::domain::link_account::LinkAccount::of),
//! from the same calls and sightings. A range of one session is chosen from what
//! it worked out for the whole ledger (ADR-77), never worked out again from the
//! session's own.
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
//!   claim when the rule for two runs is applied (ADR-61), so a line that only
//!   looks like a summary line can leave another run's commit unlinked.
//! - A journal that had a position and is found gone, off or unreadable gives
//!   the call no span, so an entry the call held there does not stop another
//!   call's record (ADR-72), as with a lost position.
//! - The kinds of evidence are the ones a commit sighting gives; ADR-10's other
//!   kinds are added with the adapters that read them.
//! - The before of an amend known only from the transcript (ADR-22, ADR-62) is
//!   not handled: no observation carries it.
//!
//! # Errors
//!
//! What cannot be resolved or read is a value, not an error. The two errors
//! refuse sightings the store should not hand over:
//!
//! - [`links::KeptSightingError::OtherIdentity`]: a sighting put apart for a
//!   first one has another identity than the first. The store paired the wrong
//!   sightings; find where it decides that two are of one identity.
//! - [`links::KeptSightingsError::SameIdentity`]: two sightings have one
//!   identity. The store keeps the first of an identity and puts the others
//!   apart (ADR-43, ADR-71), so it hands over one; find where it keeps them.

pub mod correction;
pub mod evidence;
pub mod links;
pub mod replacement;
pub mod share;
pub mod sighting;
mod span;
