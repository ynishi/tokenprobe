---
id: "01a2318a-3c40-77c8-8dbf-9abd89dfaf41"
key: "REQ-30"
area: "evidence"
basis: ["Measured: in short runs of a few calls each, every call matched one to one", "Decision of the maintainer, 2026-12-26: each call is a line item that is labelled first and gathered afterwards; it has one account and any number of tags, a user gathers tags into groups at any time, what came of the work (a commit, an issue) is a tag the user gives, and no commit is linked to a run"]
title: "The calls of the two paths are matched by request id, and a call they differ on says so on its row"
---
## Requirement

- The calls received as events and the calls counted from the transcript are matched by request id.
- A call whose records differ is marked on its row, with what each said. No separate report of the differences is made.
