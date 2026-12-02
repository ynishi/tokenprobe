---
id: "01a2318a-3c83-75ea-8d4c-ec5df04c48d6"
key: "ADR-30"
kind: "open"
needs: "Reconciliation of the two paths over real sessions whose events were received: long sessions, compaction, resume, fork and failed calls"
title: "Whether the two paths still agree for long sessions, compaction, resume, fork and failed calls"
when: "Intake, ledger and reconciliation"
---
## What there is

Five short runs of 6 to 10 calls agree on all four kinds of tokens.

## Measured

On 2026-12-02:

- A session made for measuring had 78 calls, every one observed by both paths. They matched one to one, and none differed in model, session, run or tokens. The times differed on every call (ADR-51). Of its 35 repeated transcript lines, none differed. It holds no failed, interrupted or retried call.
- One long session of this project's own work, with several compactions, was read through the transcript path only: no line could not be read and no observation differed. Nothing of it was compared with events, so it says nothing of whether the paths agree for a long session or for compaction.

What is still not known is whether the paths agree for those, for resume, for fork and for a failed call.
