---
id: "01a2380d-73a2-74cb-b60c-cc2319616778"
key: "ADR-55"
chosen: "A call that only the events observed, and whose kind the provider states as one it does not write in the session transcript (as measured with Claude Code v2.1.334), is counted apart as outside the record, with its kind, and does not make reconciliation answer no; a kind the adapter does not know, or no kind, is read as one the transcript carries, so the call counts as missing from the transcript"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02", "Measured (2026-12-02, Claude Code v2.1.334, an interactive session with two subagents at the same time and a compaction): 25 calls in the events, 21 in the transcript, none in the transcript only; the 21 seen by both agree; the 4 seen by the events only are of the kinds the provider states as the making of a session's title (1), a subagent's summary (2, one for each subagent) and compaction (1, which carries a cost the provider reported, 0.282056 USD)", "Measured (2026-12-02, Claude Code v2.1.334, a session without a person, in six steps: an instruction, a subagent, an interruption, a compaction, an instruction, a fork): 13 calls in the events; the one seen by the events only is the compaction", "Not measured: whether another version writes any of these three kinds in the transcript; whether any other kind is left out of it; the kinds stated on the calls both paths observed in the interactive session"]
rejected: ["Count every call seen by one path only as a disagreement: every session with a compaction or a subagent would answer no, and the answer would say nothing", "Leave such calls out of the reconciliation: a call would be in the totals and in no count of the reconciliation", "Count a kind the adapter does not know as outside the record: a new kind of call that the transcript should carry would stay hidden until someone noticed", "Store the kind with the observation when it is received: the list of kinds would be frozen into the ledger as it was when each call arrived"]
serves: ["REQ-30", "REQ-27", "REQ-31"]
title: "A call the session transcript does not carry, by its kind, is reported apart and is not a disagreement"
---
## Decision

The provider states, on the event of each call, a kind of call. Some kinds are calls it makes for the upkeep of a session: a session's title, a subagent's summary, compaction. As measured with v2.1.334 it does not write them in the session transcript. Such a call, seen by the events only and with no mark of a disagreement, is not missing from the transcript: it is counted apart, with its kind, and the two paths are counted as agreeing on everything they can both carry. The share of calls that agree is taken over the calls both paths can be asked about, and with none of them it has no value (REQ-31). Which kinds the transcript does not carry is known only to the adapter of the provider; the kind is read when the ledger is read, not when the call is received, and the reconciliation names the adapter, its version and the version of the provider the list of kinds was measured with.

## Grounds

- What the two paths can be asked to agree about is what both can carry. A call the transcript does not carry cannot be missing from it, and a call that only the transcript observed still is missing from the events.
- The call stays in every total: it was made and it cost. A ledger made from the transcript alone, the source for the past (ADR-4), does not hold these calls, their tokens or their cost; that is said where the limits of the command are said.
- A kind not known, or not stated, is read as one the transcript carries, so a new kind shows as a call missing from the transcript and is looked at, instead of being hidden (REQ-27).
- A mark of a disagreement on such a call still makes the answer no: the kind says where the call is expected, not that its values are sure.
- The kind is read from what the ledger already keeps of each event, so a corrected list of kinds applies to a ledger already written, and the list it was read with is named with the result (REQ-27).
- A call of one of these kinds that both paths observed is compared as any other call and gets no mark for its kind. None was seen, and one would suggest that the list of kinds is out of date; the list the kinds were read with is named with the result so that it can be found.
