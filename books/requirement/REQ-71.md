---
id: "01a2c4b8-88e7-700d-9ee4-7b706fc4740d"
key: "REQ-71"
after: ["REQ-8", "REQ-9", "REQ-70", "REQ-37"]
area: "link"
basis: ["Decision of the maintainer, 2026-12-30: a run of a skill is accounted for as that of a subagent is, so tokenprobe hands over the skill of a call, what began it, what started a subagent, and the repository a call was made in", "Decision of the maintainer, 2026-12-31: what was seen of the place while a call was made counts before what the record says of it"]
title: "The row of a call says in which run of a skill and of a subagent it was made, what began each, and in which repository"
---
## Requirement

- The row of a call holds the name of the skill the provider's record says it was made in.
- Two uses of one skill are told apart: the row names the tool call that loaded the skill for the call, where the record leads to one. The row of a call of a subagent names the tool call that started the subagent.
- So whoever reads the rows can go up from each call to the call that brought it about, and find what a skill or a subagent spent with all that is below it. tokenprobe adds nothing up.
- What began a skill or a subagent is told by ids. Neither the order of the lines nor a time is taken for it.
- A skill that a person began has no such tool call, and the row says none. It is never given that of another use.
- The row holds the repository of the directory the call was made in, by the name the user gives it. It is where the call was made and not what it was for, which its labels say.
- When the record says nothing of one of these, or two records say it differently, the row leaves that one unsaid.
- Of the repository, what was seen while the call was made counts before what the record says.
- They are facts and no labels: they give no account and no tag.
- Of a tool call that loads a skill the name of the skill alone is kept, and nothing of what was handed to it.
