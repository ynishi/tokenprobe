---
id: "01a26b37-8823-7010-8033-b780e50ce95f"
key: "ADR-74"
amends: ["ADR-62"]
chosen: "When two amend entries give one before and one after, there is one replacement, and its strength is the stronger of the strengths ADR-62 gives each entry"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-12: the stronger", "ADR-61: two calls of one run that claim one commit without one entry in common give one link, with the stronger evidence", "Reasoned, 2026-12-12: an amend makes a new commit, so one pair from two entries needs two amends equal to the second"]
rejected: ["Take the weaker strength: an amend stated as a record by one entry would be an estimate because another entry also states it"]
serves: ["REQ-10", "REQ-14"]
title: "One replacement for a pair of commits, with the stronger strength of the entries that give it"
---
## Decision

ADR-62 is amended for one pair given by two entries: it is one replacement, as strong as the stronger entry makes it.

## Grounds

- Each entry is evidence of the same replacement; as for two calls of one run, the stronger evidence is what the replacement rests on.
