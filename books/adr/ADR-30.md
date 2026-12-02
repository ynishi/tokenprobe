---
id: "01a2318a-3c83-75ea-8d4c-ec5df04c48d6"
key: "ADR-30"
kind: "open"
needs: "Reconciliation of the two paths over real sessions whose events were received: a resumed session, a failed or retried call, and a long session observed by both paths"
title: "Whether the two paths still agree for a resumed session, a failed or retried call, and a long session observed by both paths"
when: "Intake, ledger and reconciliation"
---
## What there is

Five short runs of 6 to 10 calls agree on all four kinds of tokens.

## Measured

On 2026-12-02:

- A session made for measuring had 78 calls, every one observed by both paths. They matched one to one, and none differed in model, session, run or tokens. The times differed on every call (ADR-51). Of its 35 repeated transcript lines, none differed. It holds no failed, interrupted or retried call.
- One long session of this project's own work, with several compactions, was read through the transcript path only: no line could not be read and no observation differed. Nothing of it was compared with events, so it says nothing of whether the paths agree for a long session or for compaction.
- An interactive session with two subagents at the same time, a compaction and exchanges before and after it (Claude Code v2.1.334): 25 calls in the events and 21 in the transcript, none in the transcript only. The 21 seen by both agree; the 4 seen by the events only are calls the transcript does not carry (ADR-55).
- A session without a person, in six steps: an instruction, a subagent, an interruption, a compaction, an instruction and a fork (the same version): 13 calls in the events. Of the 13, 11 agree, 1 is seen by the events only (the compaction) and 1 is a response the fork wrote again in its own transcript (ADR-56). Whether the interruption left a failed or cut call is not known from these figures.

What is still not known is whether the paths agree for a resumed session, for a failed or retried call, and for a long session observed by both paths. A compaction and a fork were each seen in a short session; they are looked at again if another session shows them otherwise.
