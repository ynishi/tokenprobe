---
id: "01a26b00-5a12-7234-8709-14fbfd6e7838"
key: "ADR-71"
amends: ["ADR-43", "ADR-60"]
chosen: "When ADR-43 is applied to commit sightings identified by the id of their tool call, the time each was seen is not part of what is compared: two sightings that differ in that time only are the same, and the first is kept. Any other difference, in the run, the id of the call, the end of the call with the short hashes and the answers, or what the journals said, is a different content, and the links drawn from the first carry the mark. A mark kept before a tool call is received the same way: of two marks with one session and one id of the tool call, the first stays the fact, and one whose marks of the journals differ is kept apart, whole, with the journals in which it differs"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-12: the time seen is not compared, and ADR-43 holds for marks as for sightings", "ADR-60: a sighting without the id of its tool call is identified by what it holds other than the time it was seen", "ADR-40: the time of receipt is not a field of a fact", "ADR-61: a mark is keyed by the session and the id of the tool call"]
rejected: ["Compare the time seen too: a hook set twice, in two settings, sees one call twice moments apart, and every link would carry a mark that says nothing", "Keep the later of two marks: a fact would change after it was received (ADR-38)"]
serves: ["REQ-7", "REQ-27"]
title: "Two commit sightings of one tool call differ only in what they say, not in when they were seen; two marks of one tool call are compared the same way"
---
## Decision

ADR-60 is amended in how ADR-43 applies to sightings: the time seen is when the hook looked, not what it saw. ADR-43 is amended to hold for marks kept before a tool call, which are facts of the ledger (TERM-4) but not observations of a call.

## Grounds

- The same input seen twice is seen at two moments; the time tells the moments apart, not two accounts of the call.
- A mark that every repeated hook sets would no longer tell a sighting that differs from one that does not (REQ-27).
- A mark is found again by its key; two marks of one key are two accounts of the journals before one call, and as for observations, the first is what the ledger already used.
