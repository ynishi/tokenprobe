---
id: "01a28fb6-ff0e-72ad-b87d-cb023cc2f849"
key: "REQ-43"
area: "count"
basis: ["Measured: a subagent's calls are in a transcript of their own; with them the two paths agree", "Provider documentation: the top-level `usage` of a headless run excludes subagents, `modelUsage` includes them", "Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
replaces: ["REQ-3"]
title: "Subagent calls are rows like every other call, and each carries its run"
---
## Requirement

- Every call of a subagent is a row, as every call of the main session is: none is left out.
- Each row carries its run: the main session, a child, a grandchild.
