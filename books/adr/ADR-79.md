---
id: "01a26dda-c72c-7645-85cd-21cb3ed8622e"
key: "ADR-79"
amends: ["ADR-77"]
chosen: "The links are worked out by the rule (ADR-61) under the policy (ADR-11) first, and the corrections of each commit, taken in their chain, decide after it. When they leave a run that made the commit and the rule links the commit to that run, the rule's link stands with its evidence, marked as checked by the correction. When they leave a run and the rule does not link the commit to it, the commit is linked to that run as an estimate, since a correction is made afterwards (REQ-11). That link is counted only where estimates count, and is not made when the run matches two or more runs of the ledger (REQ-12). When they leave no run and the rule links the commit to a run they say did not make it, the commit is not linked, under every policy. Otherwise the rule's judgement stands. REQ-14's 'can be corrected' is met under records only by removing the wrong link, and the right link is counted where estimates are turned on. The share is over the same commits (ADR-73), each counted by what decides it, and each part says how many of its commits a correction decided. The range of a session holds, besides the commits its sightings claim, the commits that a correction naming a run of the session decides. Every commit carries its corrections, the one that decided or checked it, and the judgement it replaced (REQ-27)"
kind: "decision"
materials: ["REQ-11, REQ-14, TERM-5, ADR-66", "ADR-11, ADR-61, ADR-65, ADR-73", "ADR-77: the range of a session is the commits its sightings claim", "Decision of the maintainer, 2026-12-13: a link a correction makes is an estimate (option A)"]
rejected: ["Count a link a correction makes as a record: REQ-11 defines a record as taken while the work happened", "Give the share a fourth part, by correction: REQ-11 reports three parts", "Remove a link only where estimates count: a removal adds no link, and a record would go on being counted against the statement", "Let a correction that names the run the rule links take the place of the rule's link: a record would become an estimate, and under records only an agreeing correction would leave the commit unlinked", "Feed the corrections into the rule as claims: the rule for two runs (ADR-61) would leave unlinked a commit a person linked", "Add to a session's range every commit any correction names with a run of the session: a correction that decides nothing would move a commit into a range"]
serves: ["REQ-14", "REQ-11", "REQ-12", "REQ-27"]
title: "After the corrections, a commit is linked by the run the corrections say made it, as an estimate; a link the rule made is removed by a correction that says its run did not make the commit; a correction that agrees with the rule leaves the rule's link"
---
## Decision

Corrections do not change the rule. They decide each commit after it. A link a person makes is an estimate. A removal holds under every policy. ADR-77 is amended in which commits a session's range holds.

## Grounds

- A correction is made after the work, so under REQ-11 it is an estimate, and ADR-11 keeps it out of a figure of records only. Under records only a correction still corrects, by removing the wrong link.
- A removal adds nothing to what is counted, so the policy has nothing to decide about it.
- An agreeing correction says what the evidence says. The rule's stronger evidence is kept, and the check is shown.
- A run linked by a correction has to be in its session's range, or the parts of the range and of the whole would disagree.
