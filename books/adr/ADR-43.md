---
id: "01a234a5-85dc-730c-ba31-e0ed5f0b4bcf"
key: "ADR-43"
amends: ["ADR-38", "ADR-40"]
chosen: "When an observation is received with the identity of one already kept and with different content, the one received first stays the fact; the later one is not used as a fact, it is kept apart from the facts, whole, with the fields in which it differs, and the call it belongs to carries a mark that a differing observation was received"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02", "Measured (2026-12-02, one long session of this project's own work with several compactions): one observation was stored for each call; many lines repeated one of them in everything but its time, and none differed; no line could not be read; importing the same files again stored nothing, found every observation already there and none that differed", "Measured (2026-12-02, a session made for measuring): none of its repeated lines differed", "Measured (2026-12-02, Claude Code v2.1.334, a session without a person, in steps that included a subagent, an interruption and a compaction, ending in a fork): a response in the transcript was written again in the forked session's transcript, with the same message id and request id and another session and prompt, and in nothing else; ADR-56 decides what that is", "Measured (2026-12-03, Claude Code v2.1.334, a session without a person that was resumed, ADR-30): no observation differed", "Not measured: a source that corrects itself"]
rejected: ["Replace the first observation by the later one: a fact would change after it was received (ADR-38), and the figures of a call already counted would move on an import repeated", "Keep both as facts of the call: nothing says which of two values of one identity is right, and the call would have two values with no way to choose", "Keep the later one apart with no mark on the call: the call would be read as more certain than it is (REQ-27)"]
serves: ["REQ-7", "REQ-56"]
title: "When a second observation arrives with the same identity and different content, the first stays the fact and the call is marked"
---
## Decision

An observation is identified by its path and the ids that path carries (ADR-40). When a later one has the identity of one already kept and a different content, the first is still what the call is counted by. The later one is kept whole beside the facts, and the call, and every total that includes it, carries in what it rests on (REQ-27) that a differing observation was received.

## Grounds

- A fact does not change once received (ADR-38). The first observation is what the ledger already counted, so an import repeated gives the same figures.
- Nothing says which of the two is right, so neither is made a correction: ADR-38's correction is a new fact that names the one it corrects, and a differing observation names nothing. What the source said is kept apart and whole (REQ-7), so it can be looked at when a source is found to correct itself.
- The mark keeps the figure from being read as more certain than it is (REQ-27).
- In the range measured no observation differed, on a repeated import or among the lines of one response. One did differ in a forked session, in the session and the prompt only: the same response in two records, which ADR-56 marks as such. The rule is looked at again if an observation differs in anything else.
