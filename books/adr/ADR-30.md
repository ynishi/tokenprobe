---
id: "01a2318a-3c83-75ea-8d4c-ec5df04c48d6"
key: "ADR-30"
kind: "open"
needs: "Reconciliation of the two paths over real sessions whose events were received: a call retried and then answered, and a long session observed by both paths"
title: "Whether the two paths still agree for a call retried and then answered, and for a long session observed by both paths"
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

On 2026-12-03, three sessions without a person, in five steps (the same version): an instruction in a new session; two instructions that resume it, the second interrupted after 12 seconds; an instruction in a new session naming a model that does not exist; and an instruction in a new session whose API address is a local stand-in that always answers that it is overloaded:

- The events hold 6 calls; the transcripts, read after, hold 7 calls and 1 error response (ADR-58). The 6 seen by both agree.
- The resumed steps wrote no line again: no observation differed and none was a copy.
- The interrupted step left one call in the transcript whose event never arrived: it is missing from the events (ADR-59).
- The refused request left an event of an API error and, in the transcript, a line the provider marks as the answer to an API error, with no tokens. It was read as a call missing from the events; it is an error response and not a call (ADR-58).
- The request the agent retried until it gave up, on the overloaded answers of the stand-in, left events of an API error and of retries exhausted, and no line of a call in the transcript: neither path holds a call, and they agree.

What is still not known is whether the paths agree for a call retried and then answered, and for a long session observed by both paths. A compaction and a fork were each seen in a short session; they are looked at again if another session shows them otherwise.
