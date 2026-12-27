---
id: "01a2b490-198c-76e6-b0c6-b14eadf7871a"
key: "REQ-63"
after: ["REQ-41", "REQ-42"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-26: each call is a line item that is labelled first and gathered afterwards; it has one account and any number of tags, a user gathers tags into groups at any time, what came of the work (a commit, an issue) is a tag the user gives, and no commit is linked to a run"]
title: "Any subject can be given any number of tags, whose meaning is the user's"
---
## Requirement

- A tag is a word (`#refactor`) or a kind with an id (`#commit:a1b2`, `#issue:12`). It can be given to a call, a tool call, a subagent, a prompt or a session, any number to each.
- What a tag means is the user's: tokenprobe fixes none, checks no commit or issue one names, and does nothing by what one says.
- A row carries every tag that reaches it, those of its account among them, each with what gave it.
- A row can have several tags, so sums by tag overlap; the output says so.
