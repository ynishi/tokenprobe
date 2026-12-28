---
id: "01a2bca2-711f-75be-96f2-e7b6006fe26f"
key: "REQ-65"
after: ["REQ-58", "REQ-37"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-28: which tool call made a commit is a fact of the provider's record, and tokenprobe hands it over; which calls worked for the commit is judged by whoever reads the rows"]
title: "The row of a tool call carries the commit the provider's record says it made"
---
## Requirement

- The row of a tool call holds what the provider's record says that tool call made: a commit, by its hash as the record gives it, and how it came about (a new commit, one that takes the place of another).
- When the record says nothing of it, the row says that nothing was said, which is not that nothing was made.
- tokenprobe reads no repository for it and checks no commit.
- It is a fact and not a label: it gives no account and no tag, and which calls worked for the commit is not said.
