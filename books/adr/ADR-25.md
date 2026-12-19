---
id: "01a2318a-3c83-75ea-8d4c-ec58b9550018"
key: "ADR-25"
chosen: "No baseline is kept in the first release. A measure is reported with its baseline stated as none kept, so the set of REQ-29 is never short of it, and no line between normal and abnormal loss is drawn. A baseline is set only from linked sessions of real work under one definition, by id and version (REQ-32), once there are enough of them to tell a level from its spread: as a guide, about 100 sessions, the count at which a share near one half is known to within about a tenth either way at ninety-five percent confidence"
kind: "decision"
materials: ["Measured (2026-12-13, Claude Code 2.1.346, synthetic sessions on Haiku, one definition): each session's commit was a yield or not, so the yield of a session over its cost was all or nothing; some were a yield and some were not", "Measured: records imported from before the hook was set carry no link, so no session of real work yet has a yield", "Reasoned: a share p over n sessions has a 95% half-width of about 1.96 × sqrt(p(1 − p)/n); at p = 0.5 that is 0.1 at n ≈ 96"]
rejected: ["A baseline from the synthetic sessions: they were made to give each state, so their level says nothing of real work", "A baseline from the first table made by hand: a few days of work, under no definition the command can name", "A line between normal and abnormal loss now: with no level and no spread, any line is a guess shown as a figure"]
serves: ["REQ-29", "REQ-32"]
title: "No baseline is kept until linked sessions of real work under one definition are enough to tell a level from its spread"
---
## Decision

The first release keeps no baseline. `measure` states the baseline as none kept, and draws no line between normal and abnormal loss.

## Grounds

- The only linked sessions are synthetic: they were scripted to give each state, so their level is the script's, not the work's.
- A share is known to within about a tenth either way only past about 100 sessions; the trust bounds of `measure` (ADR-82) take the same tenth as the most that what is not vouched for may move a yield.
- The decision is looked at again when linked sessions of real work under one definition reach that count.
