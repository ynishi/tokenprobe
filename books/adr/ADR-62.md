---
id: "01a23f1a-3432-7779-bf32-1ee1df61c27e"
key: "ADR-62"
amends: ["ADR-22"]
chosen: "When the entry added during the call says amend, its old value is the before and the claimed commit the after. When the commit is known to be an amend by another source (the transcript, which says `amended`, ADR-22) and no entry gives the before, ADR-22's before (the same run's previous commit, by the time each sighting was seen) is used, and none when two sightings of the run have the same time. A replacement takes the weaker of the strength of the claim of the after and the strength of the source of its before: it is a record only when the claim is a record and the before is the old value of the entry; a quiet amend (ADR-63), a claim that is not a record, or ADR-22's before gives a replacement that is an estimate. When the commit is not known to be an amend, no replacement is made. A before with two afters is a fork; the chain is not followed past it, and what is past it is unknown (ADR-16)"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-04", "ADR-22: the amend's event carries the new hash only; the transcript and the hook input say `amended`", "Measured (2026-12-04, Claude Code v2.1.336, a session without a person in a repository made for measuring, amends, the measuring hooks added for that process and the user's own settings left out for this scene): an entry `commit (amend)` was added in the span of each call, and the entry before each amend entry was the same run's previous commit, in every case"]
rejected: ["Keep ADR-22's before as a record: a run that committed in two repositories, or whose previous commit was not seen, gives the wrong before", "Order a run's commits by the id given on receipt: the domain does not know how an id is made, and the id only tells observations apart (ADR-40)"]
serves: ["REQ-10", "REQ-14"]
title: "The commit an amend replaced is the old value of the journal entry of the amend; the same run's previous commit is an estimate"
---
## Decision

ADR-22 is amended in where the before comes from: the journal entry of the amend gives it, and the same run's previous commit is used only as an estimate, when the amend is known and no entry gives the before. A replacement is no stronger than the claim of its after.

## Grounds

- The journal entry of an amend holds both commits, the one replaced and the one that replaced it. As measured, the entry before each amend entry was the same run's previous commit in every case, which is the before ADR-22 gives.
- ADR-22's before is right only when the run's previous commit was seen and was in the same repository; nothing guarantees that, so it is an estimate.
- A replacement says the after took the place of the before; if the after is only an estimate for this run, so is the replacement.
