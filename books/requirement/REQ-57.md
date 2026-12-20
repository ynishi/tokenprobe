---
id: "01a28fb6-ff0e-72ad-b87d-cb104ebce11a"
key: "REQ-57"
after: ["REQ-8", "REQ-43", "REQ-4", "REQ-41"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-17: every call is sorted into a piece of work", "Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
replaces: ["REQ-40"]
title: "Every call is labelled with its account and the piece of work it served, by the ids it carries"
---
## Requirement

- Every provider call is labelled: its account and the piece of work it served.
- Calls are the smallest unit of the facts. A session or a run is a fact a call carries, never the unit.
- A call is tied to a piece of work by ids carried between them. A tie made by comparing times is an estimate and is named as one.
- What was not observed, or cannot be placed, is written as such on its row: never given a label, and never spread over other pieces of work.
