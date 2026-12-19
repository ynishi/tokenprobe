---
id: "01a27528-ed25-70c5-8dbb-2461fdc4a249"
key: "ADR-82"
chosen: "Before a measure is offered, the checks of the range are judged under bounds named by a version and reported with every measure (REQ-28, REQ-29). Under bounds version 1: no call the two paths disagree on (what reconcile answers no for: missing from the record or from the events, or a finding of disagreement); no call with its token count or its reported cost absent; no unreadable record in the ledger; at least one commit judged; at most one tenth of the commits judged linked on an estimate; at most one tenth of the reported cost of the range in runs whose commits are unknown, differ in state or are not linked; and a reported cost above zero. A run whose commits are pending counts as settled: its state is what the definition says of it now. When a check fails, every failing reason is given, no yield is shown, and the command answers no (exit 1). A share is compared with a bound by multiplying across, never by a division or a float"
kind: "decision"
materials: ["Reasoned (2026-12-14): what the checks cannot vouch for can move a yield by at most its share of the whole, so a bound of one tenth keeps a yield within one tenth of what it would be, the width ADR-25 asks of a baseline", "Measured (2026-12-13): under the template default-branch, some of the synthetic sessions were unknown for an estimate excluded, a share of the reported cost above the bound of one tenth; under the copy with estimates counted none was, and the same run is within the bounds", "Measured (2026-12-13): the two paths agreed on every comparable call of the sessions retried and of the long session (ADR-30), so any disagreement is a sign of a fault, not of normal noise"]
rejected: ["Offering the measure with the checks beside it and leaving the judgement to the reader: REQ-28 asks that a measure be offered for decisions only while the checks are within their bounds", "A bound on the share of comparable calls that agree instead of none disagreeing: no disagreement was measured on a working setup, so a tolerance would only hide a fault", "Counting pending as not settled: pending is a state the definition gives, and a measure is of the state now; the share pending is in the outcome parts"]
serves: ["REQ-28", "REQ-29", "REQ-31"]
title: "A measure is offered only within bounds of trust that are versioned: nothing disagreeing, absent or unreadable, a commit judged, and at most one tenth on an estimate or not settled"
---
## Decision

A measure is offered only when the checks of its range are within the bounds of version 1, which are reported with it. Otherwise each reason is given, no yield is shown, and the answer is no.

## Grounds

- One tenth is the most what the checks cannot vouch for may move a yield, the same width ADR-25 asks before a baseline is set.
- The two paths agreed on every comparable call in the measurements of ADR-30, so a single disagreement points to a fault in the setup, not to noise.
- The bounds are versioned and named on every measure, so a later version can loosen or tighten them without figures under two versions being read as one.
