---
id: "01a28fb6-ff0e-72ad-b87d-cb12f9c9ac23"
key: "REQ-59"
after: ["REQ-41", "REQ-8"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up", "Decision of the maintainer, 2026-12-26: each call is a line item that is labelled first and gathered afterwards; it has one account and any number of tags, a user gathers tags into groups at any time, what came of the work (a commit, an issue) is a tag the user gives, and no commit is linked to a run"]
title: "A prompt can be given an account and tags, and the calls that served it take them"
---
## Requirement

- A prompt is a subject a label can be given to: an account and tags, by a label. A rule gives an account to a call, not to a prompt.
- Each call that served the prompt takes them. For the account, a label that was given while the work happened, or that puts one right, holds over an estimate; of those that weigh the same, the one nearer to the call holds: the call itself, then the subagent that made it, then those that started that one, then its prompt, then its session. Of tags, the call has all of them.
- A call of a subagent served the prompt its run leads up to, by the tool call that started it or the later instruction it answers. The prompt id on its own record is not taken for it. When the way up cannot be told, the row says why.
- The row says which subject each label was taken from.
- A label of a whole session is one way of giving it, not the only one.
