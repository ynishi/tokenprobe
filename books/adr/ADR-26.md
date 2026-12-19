---
id: "01a2318a-3c83-75ea-8d4c-ec598c003334"
key: "ADR-26"
chosen: "A yield is computed over the cost the provider reported: the reported cost of the runs whose commits are a yield over the reported cost of every call of the range, under the definition named. The yields over the four kinds of tokens summed and over output tokens alone are reported beside it, so the reader sees how far the choice moves the figure. A call with no reported cost is not filled in by an estimate or a price table: the measure is not offered while one is absent (REQ-28, REQ-31). The denominator is every call of the range, not only the calls of linked runs: the share not linked is judged among the checks instead"
kind: "decision"
materials: ["Measured (2026-12-13, Claude Code 2.1.346, synthetic sessions on Haiku, each with one commit, every call linked on records): the yields over the four kinds summed, over output tokens, over input and output, over all but cache reads and over the reported cost were not all equal; the choice of candidate moved the figure", "Measured, the same run: cache reads are most of the four kinds summed", "Decision of the maintainer (2026-12-13): the project states no prices, so a figure weighted by price uses the cost the provider reported, not a price table"]
rejected: ["The four kinds summed: cache reads, priced far lower, dominate it, so it moves with how much was cached more than with what the work cost", "Output tokens alone: it leaves out the input, which is most of what a long session costs", "All but cache reads: it drops a cost that is real, if small, and is still a count, not a cost", "A cost computed from a price table: the project ships no prices, and a table the user writes is not the provider's figure", "The calls of linked runs only as the denominator: it hides the cost not linked, which the checks report instead"]
serves: ["REQ-13", "REQ-28", "REQ-29", "REQ-31"]
title: "A yield is computed over the reported cost, with the yields over tokens beside it"
---
## Decision

The yield is the reported cost of the runs whose commits are a yield over the reported cost of the range. The yields over the four kinds of tokens summed and over output tokens are reported beside it. A missing reported cost keeps the measure from being offered rather than being filled in.

## Grounds

- In the trial the candidates spread apart, on sessions of one shape; real work, with longer sessions and more caching, can only spread them further. The choice moves the figure, so it is fixed and the others are shown beside it.
- Cache reads were most of the tokens, so a count of tokens is a count of mostly cache reads. The reported cost weights each kind as the provider charged it, without the project stating a price.
- The trial ran on synthetic sessions, because links come only from the hook's sightings and records imported from before carry none. The decision is looked at again when linked sessions of real work under one definition are enough to compare the candidates on them (ADR-25).
