---
id: "01a2380d-73a2-74cb-b60c-cc25f9bdb761"
key: "ADR-57"
chosen: "A range of one session is chosen after the calls are put together from the whole ledger, by the session of each call, and not by the session of each observation"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02", "Code read on 2026-12-02: the store selects the observations of the session asked for before the calls are put together, while the observations kept apart are read whatever the session", "Code read on 2026-12-02: the files of the transcripts are read in the order of their names, so which of two observations of one identity is kept first depends on the session ids and on the order of the imports", "Code read on 2026-12-02: a call takes its session from the observation it takes its tokens from (ADR-41, ADR-51): the event's when there is one", "Measured (2026-12-02, Claude Code v2.1.334): a forked session's transcript holds a response of the session it came from, written under the fork's session (ADR-56)"]
rejected: ["Select the observations of the session before the calls are put together (as it is done): a call whose paths name different sessions is a call of both paths over the whole ledger and a call of one path in the range of a session, and when a copy was kept first the call of the session it came from loses its transcript and reads as missing from it", "Select by the session of any observation of the call: one call would be in the range of several sessions, and the totals of the sessions would count it more than once"]
serves: ["REQ-2", "REQ-8", "REQ-30"]
title: "The range of a session is chosen by the session of each call, after the calls are put together"
---
## Decision

When a command is asked for one session, every observation of the ledger is read, the calls are put together as for the whole ledger, and the calls whose session is the one asked for are kept. This holds for the report, the export and the reconciliation. The session of a call is the one the call already takes when it is put together: the event's when there is an event, and otherwise that of the transcript observation the call takes its values from.

## Grounds

- A call is one thing whatever range is asked for (REQ-2): the same call, with the same marks, is in the whole ledger and in the range of its session, and in no other.
- REQ-8 asks that a call be followed from its run, and a run belongs to one session (TERM-3); so a session's calls are those whose run, and so whose own session, is that session, not those whose observations name it.
- The reconciliation of a range answers about the same calls as the reconciliation of the whole ledger (REQ-30): a call is not missing from a path because a range was asked for.
- The result does not depend on the order in which the observations were received, which a range chosen by the observations does once a fork's copy is kept first (ADR-56).
- The amount read does not change: the store already reads every observation before it selects them; what is added is putting together the calls outside the range. How fast that is for a large ledger is for ADR-39.
- A call whose event and transcript name different sessions, and which is not a copy, is now in the range of the event's session only, with its mark that its paths name different sessions; before, it was a call of one path in each of the two ranges. The counts and totals of the report and the export with a session change for such calls.
