---
id: "01a2318a-3c83-75ea-8d4c-ec5df04c48d6"
key: "ADR-30"
chosen: "The two paths are taken to agree for a call retried and then answered and for a long session observed by both, and their agreement is one of the checks a measure is judged by: a call the paths disagree on keeps a measure from being offered (REQ-28). An attempt the provider refused before the answer leaves no call in either path and no event of an error, so a retry is not seen and costs nothing in either; the call answered is in both once. A compaction's call is in the events only, outside the record (ADR-55), and is not a disagreement"
kind: "decision"
materials: ["Measured (2026-12-13, Claude Code 2.1.346, Haiku): sessions through a local relay that answered the first model calls of each with 529 overloaded and then passed every request on to the provider; no api_error event, no retries-exhausted event and no attempt attribute; the reconciliation of the calls passed on: all agree, none in one path only", "Measured, the same day and version: a session started and resumed on each turn, with /compact at a later turn; the session id kept; every comparable call agrees, the compaction's call is in the events only; repeated transcript lines, none differing", "The earlier measurements of 2026-12-02 and 2026-12-03 below"]
rejected: ["Leaving the question open until sessions of real work are reconciled: the cases it names were produced and measured end to end, and a later disagreement is caught by the checks of `measure` on every run", "Reading a retry from the events: in this version a retry answered after an overloaded answer leaves no event that says so"]
serves: ["REQ-28", "REQ-30"]
title: "The two paths agree for a call retried and then answered and for a long session observed by both; a disagreement keeps a measure from being offered"
---
## Decision

The two paths are taken to agree for a call retried and then answered, and for a long session observed by both. Their agreement is checked on every measure: a call they disagree on keeps it from being offered.

## Grounds

- A call answered after overloaded answers is in both paths once and agrees; the refused attempts are in neither, so the cost of a retry is not counted twice nor left in one path.
- A long session of many turns, resumed each time and compacted once, has every comparable call in agreement; the compaction's call is in the events only, as ADR-55 says.
- A retry is not seen in either path in this version. Nothing the project reports depends on seeing it, so it is a limit, not a gap in a figure.
- What is still only seen in short sessions (a fork, an interruption) stays under ADR-56 and ADR-59.

## What there was

Short runs of a few calls each agree on all four kinds of tokens.

## Measured

On 2026-12-02:

- In a session made for measuring, every call was observed by both paths. They matched one to one, and none differed in model, session, run or tokens. The times differed on every call (ADR-51). Of its repeated transcript lines, none differed. It holds no failed, interrupted or retried call.
- One long session of this project's own work, with several compactions, was read through the transcript path only: no line could not be read and no observation differed. Nothing of it was compared with events, so it says nothing of whether the paths agree for a long session or for compaction.
- An interactive session with subagents at the same time, a compaction and exchanges before and after it (Claude Code v2.1.334): the events hold more calls than the transcript, and none is in the transcript only. The calls seen by both agree; those seen by the events only are calls the transcript does not carry (ADR-55).
- A session without a person, in steps that included a subagent, an interruption and a compaction, ending in a fork (the same version): the calls seen by both paths agree; the compaction's call is seen by the events only, and a response the fork wrote again in its own transcript is a copy (ADR-56). Whether the interruption left a failed or cut call is not known from this.

On 2026-12-03, sessions without a person, in steps (the same version): an instruction in a new session; instructions that resume it, one interrupted partway; an instruction in a new session naming a model that does not exist; and an instruction in a new session whose API address is a local stand-in that always answers that it is overloaded:

- The events hold fewer calls than the transcripts, read after, which also hold an error response (ADR-58). The calls seen by both agree.
- The resumed steps wrote no line again: no observation differed and none was a copy.
- The interrupted step left a call in the transcript whose event never arrived: it is missing from the events (ADR-59).
- The refused request left an event of an API error and, in the transcript, a line the provider marks as the answer to an API error, with no tokens. It was read as a call missing from the events; it is an error response and not a call (ADR-58).
- The request the agent retried until it gave up, on the overloaded answers of the stand-in, left events of an API error and of retries exhausted, and no line of a call in the transcript: neither path holds a call, and they agree.

What was then still not known, whether the paths agree for a call retried and then answered and for a long session observed by both paths, was measured on 2026-12-13 (above, in the materials). A compaction and a fork were each seen in a short session; they are looked at again if another session shows them otherwise.
