---
id: "01a2c0ca-eb4c-759a-bdf5-df70b6e71642"
key: "REQ-69"
after: ["REQ-58", "REQ-37", "REQ-68"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-29: to sort a call into its account is also to say what it was used for and to what end; tokenprobe gives that label, and what counts as an outcome and which measure the work bears on is another question, of whoever reads the rows", "Decision of the maintainer, 2026-12-28: which tool call made a commit is a fact of the provider's record, and tokenprobe hands it over"]
replaces: ["REQ-65"]
title: "The row of a tool call carries the commit the provider's record says it made, and its labels say what it was for"
---
## Requirement

- The row of a tool call holds what the provider's record says that tool call made: a commit, by its hash as the record gives it, and how it came about (a new commit, one that takes the place of another).
- When the record says nothing of it, the row says that nothing was said, which is not that nothing was made.
- tokenprobe reads no repository for it and checks no commit.
- The commit is a fact. Which work the tool call and the calls around it served is said by their labels.
- Whether the commit counts as an outcome is not said.
