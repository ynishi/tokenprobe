---
id: "01a28fb6-ff0e-72ad-b87d-cb04bb7df35c"
key: "REQ-45"
area: "link"
basis: ["Measured: the telemetry event of a commit carries the full hash; the transcript and the hook input carry seven characters, and nothing for a quiet commit", "Measured (2026-12-04, Claude Code v2.1.336, sessions without a person in a repository made for measuring, the measuring hooks added for that process and the agent started without leaving the user's own settings out): the hook input carried the id of the tool call in every PreToolUse and PostToolUse input of Bash measured, and of the summary lines of git in the output it held, nearly every one resolved to exactly one commit; the exception resolved to none (a printed line that only looked like one), and none to several", "Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
replaces: ["REQ-10"]
title: "Which run and tool call made a commit is held as a fact of that operation, with the full hash and the kind of evidence"
---
## Requirement

- Which operation made a commit is held as a fact the operation carries: the run, the tool call where it is known, and the full (40-character) hash.
- Each such fact keeps the kind of evidence it rests on.
- A hash known only by a short prefix is tied only when the repository resolves it to one full hash.
- It is held as evidence about the operation, a ground on which a label of the operation can be given or given again; tokenprobe does not judge the commit.
