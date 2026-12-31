---
id: "01a28fb6-ff0e-72ad-b87d-cb1310b0f8de"
key: "REQ-60"
after: ["REQ-48", "REQ-41"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up", "Decision of the maintainer, 2026-12-26: each call is a line item that is labelled first and gathered afterwards; it has one account and any number of tags, a user gathers tags into groups at any time, what came of the work (a commit, an issue) is a tag the user gives, and no commit is linked to a run"]
title: "An account or a tag can be given by hand afterwards, to one subject or a batch"
---
## Requirement

- A person or an agent can give an account or a tag afterwards to a call, a tool call, a subagent, a prompt or a session.
- A batch is checked as a whole, and is kept whole or refused whole; the same batch sent twice is kept once.
- A label given by hand is a record of its own that follows the last label of its subject that weighs the same; nothing earlier is removed.
