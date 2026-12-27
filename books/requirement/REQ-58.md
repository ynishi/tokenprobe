---
id: "01a28fb6-ff0e-72ad-b87d-cb118c680351"
key: "REQ-58"
after: ["REQ-41", "REQ-8"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up", "Decision of the maintainer, 2026-12-26: each call is a line item that is labelled first and gathered afterwards; it has one account and any number of tags, a user gathers tags into groups at any time, what came of the work (a commit, an issue) is a tag the user gives, and no commit is linked to a run"]
title: "A tool call can be labelled on its own, apart from the model call that asked for it"
---
## Requirement

- A tool call (an action of the agent) is a subject of its own: it can be given an account and tags, apart from the model call whose response asked for it.
- A tool call is named by the id the provider gives it.
- A tool call has no tokens and no cost of its own: its row names the model call it came from, and the tokens and the cost stay on that call's row, counted once.
