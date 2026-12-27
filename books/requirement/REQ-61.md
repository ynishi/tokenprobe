---
id: "01a28fb6-ff0e-72ad-b87d-cb14e87e3a11"
key: "REQ-61"
after: ["REQ-53", "REQ-48"]
area: "evidence"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up", "Decision of the maintainer, 2026-12-26: each call is a line item that is labelled first and gathered afterwards; it has one account and any number of tags, a user gathers tags into groups at any time, what came of the work (a commit, an issue) is a tag the user gives, and no commit is linked to a run"]
title: "Every label and every correction says who gave it, when it was received and on what basis, in one form"
---
## Requirement

- Every label and every correction (a rule's label, an account or a tag given by hand or by an agent, one taken back) carries the same evidence: who gave it (a rule and its version, or the writer), when it was received, its basis and strength, and the facts it read.
- A label or a correction given without a writer is not kept.
