---
id: "01a23b47-1b7c-75cc-84c5-a99e2a6eda4e"
key: "ADR-59"
chosen: "A call that only the transcript holds is missing from the events whatever the cause, an interrupted one included: its tokens are counted from the transcript, and reconciliation answers no"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-03", "Measured (2026-12-03, Claude Code v2.1.334, a resumed session without a person, interrupted 12 seconds into an instruction): the events hold 2 calls of that step; the transcript holds one more, a call with a model and tokens (5 output, 42,629 read from the cache), whose event never arrived; reconciliation counts it as missing from the events", "Not measured: whether any member of a transcript line tells that the agent was interrupted; why the event did not arrive"]
rejected: ["Count such a call apart, as outside the events, as ADR-55 counts calls outside the record: a lost event is a disagreement of the two paths that the user is to see, and nothing measured on the line tells an interrupted call from one whose event was lost for another reason", "Leave such a call out: its tokens would be dropped"]
serves: ["REQ-27", "REQ-30"]
title: "A call only the transcript holds is missing from the events, an interrupted one included"
---
## Decision

A call that only the transcript holds is missing from the events, whatever the cause. An interruption is one case, measured: the interrupted step left a call in the transcript whose event never arrived. The call is in every total, counted from the transcript, and reconciliation counts it as missing from the events and answers no.

## Grounds

- The two paths do not agree about such a call, and the answer of reconciliation says whether they do (REQ-30). The answer is how the user sees that an event was lost.
- The transcript is the only path that holds the call, so its tokens come from there, and a figure carries what it rests on (REQ-27).
- ADR-55 counts calls apart by a kind the provider states on the event. Whether the transcript line states such a kind, or tells an interrupted call, is not measured, so there is nothing to count it apart by.
