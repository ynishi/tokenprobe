---
id: "01a235dc-387f-7164-8f4b-a1d8dcab0b19"
key: "ADR-51"
amends: ["ADR-48"]
chosen: "A call that both paths observed takes its model and its time from the event observation, as it takes its tokens; a difference in model between the paths is marked on the call, and a difference in time is not"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02", "Measured (2026-12-02, a session made for measuring): every call was observed by both paths, and none differed in model, session, run or tokens", "Measured (the same calls): the time differed on every call; the event's was always the later one, by milliseconds on most calls and by some seconds at most", "Not measured: a failed, interrupted or retried call; the calls measured hold none, and the calls of the project's own long session were observed by one path only"]
rejected: ["Take the model and the time from the transcript observation: the call's tokens come from the event (ADR-41), and the call would draw its values from two paths", "Mark every difference in time: the paths record two moments of one call and always differ, so every call observed by both would carry the mark and it would say nothing", "Mark a difference in time only above a threshold: any threshold would be a guess from the calls of one session, and the figure the mark guards, the period of a price, is not made safe by it"]
serves: ["REQ-30", "REQ-56"]
title: "A call takes its model and its time from the event, and only a difference in model is marked"
---
## Decision

When ADR-41 takes the event's tokens, the same observation gives the call's model and time. The paths are compared for the model, and a difference is marked on the call as a difference in what the paths say about it. The times of the two paths are not compared for a mark.

## Grounds

- A call whose values come from one observation can be read whole; the event is the main path (ADR-4).
- A model that differs between the paths is a disagreement about what the call was, so it is marked. A time that differs is not: the event's time is later than the transcript's on every call measured, by milliseconds to some seconds, so the two are two instants of one call, and a mark on all of them would not separate one call from another.
- A computed cost chooses the period of a price by the call's time (ADR-48), so it is the event's time that chooses. A call with a period boundary between the event's time and the transcript's, at most some seconds apart in the range measured, would be priced in another period by the transcript's time, and carries no mark to say so.
- No model, session, run or token differed in the calls measured, and none of them failed or was retried; the rule is looked at again when ADR-30 is decided.
