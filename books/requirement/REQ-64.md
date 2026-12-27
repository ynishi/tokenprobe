---
id: "01a2b490-1aac-74a8-9274-08a4dad87c61"
key: "REQ-64"
after: ["REQ-63"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-26: each call is a line item that is labelled first and gathered afterwards; it has one account and any number of tags, a user gathers tags into groups at any time, what came of the work (a commit, an issue) is a tag the user gives, and no commit is linked to a run"]
title: "Tags are gathered into groups afterwards, and no label is changed by it"
---
## Requirement

- A group is a name and the tags it gathers. A user makes one, or says its tags again, at any time after the rows were labelled.
- A row is in every group that gathers one of its tags, and carries the names of those groups.
- A group is a way of reading the rows: making or changing one changes no label.
- tokenprobe adds nothing up by group: the rows carry what a reader needs to do it, such as the tokens of one commit.
