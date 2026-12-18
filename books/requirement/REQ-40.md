---
id: "01a2849f-57b3-704f-99fd-34c997b53eec"
key: "REQ-40"
after: ["REQ-8", "REQ-3", "REQ-4"]
area: "outcome"
basis: ["Decision of the maintainer, 2026-12-17: every call is sorted into a piece of work"]
title: "Every call is sorted into the piece of work it served, and the cost of work is counted on that sorting"
---
## Requirement

- Every provider call is sorted on each axis: its kind of work, whether it was direct or
  indirect, the piece of work it belongs to, and what came of that piece of work.
- Calls are the smallest unit, and are bundled into pieces of work. A session or a run is a fact
  a call carries, never the unit.
- A call is tied to a piece of work by ids carried between them. A tie made by comparing times is
  an estimate and is named as one.
- What was not observed, or cannot be placed, is reported as such: never counted as 0, and never
  spread over other pieces of work.
