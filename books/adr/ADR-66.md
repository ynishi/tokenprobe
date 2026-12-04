---
id: "01a23f1a-3432-7779-bf32-1ee5aacada9a"
key: "ADR-66"
amends: ["ADR-40"]
chosen: "A commit sighting (what the hook saw after one tool call) is kept as received, like an observation of a call. The artifact facts about the commits the hook saw, with their kind and strength, are worked out from commit sightings when the ledger is read and can be rebuilt (ADR-38). Other artifact facts (the records of ADR-10 from other sources, and corrections of a link, REQ-14) are not changed by this. TERM-4 and TERM-5 are changed to say so"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-04", "ADR-40: a fact about a call is an observation, and a call is worked out from observations"]
rejected: ["Store an artifact fact about a commit, with its kind and strength, when the hook runs: the strength depends on other calls' spans, which are known only when the ledger is read"]
serves: ["REQ-7", "REQ-10", "REQ-11"]
title: "What the hook saw is an observation; an artifact fact about a commit it saw is worked out from observations, as a call is"
---
## Decision

ADR-40 is amended to hold for the commits the hook saw as for calls: what the hook saw is kept as received, and what it means is worked out from it. Artifact facts from other sources are kept as before.

## Grounds

- Whether a commit is claimed as a record depends on whether another call's span holds the same entry, which one sighting cannot tell. Worked out when the ledger is read, the strength can be decided again when the rule changes, without rewriting a fact (ADR-38).
