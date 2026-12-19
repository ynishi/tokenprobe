---
id: "01a2318a-3c40-77c8-8dbf-9aa936c81202"
key: "REQ-10"
area: "link"
basis: ["Measured: the telemetry event of a commit carries the full hash; the transcript and the hook input carry seven characters, and nothing for a quiet commit", "Measured (2026-12-04, Claude Code v2.1.336, sessions without a person in a repository made for measuring, the measuring hooks added for that process and the agent started without leaving the user's own settings out): the hook input carried the id of the tool call in every PreToolUse and PostToolUse input of Bash measured, and of the summary lines of git in the output it held, nearly every one resolved to exactly one commit; the exception resolved to none (a printed line that only looked like one), and none to several"]
title: "A commit is linked as a pair of run and full hash, with the kind of evidence kept"
---
## Requirement

- A link to a commit is a pair: the run, and the full (40-character) hash.
- Each pair keeps the kind of evidence it rests on.
- A hash known only by a short prefix is paired only when the repository resolves it to one full hash.
