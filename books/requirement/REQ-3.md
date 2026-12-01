---
id: "01a2318a-3c40-77c8-8dbf-9aa293e0a5b5"
key: "REQ-3"
area: "count"
basis: ["Measured: a subagent's calls are in a transcript of their own; with them the two paths agree", "Provider documentation: the top-level `usage` of a headless run excludes subagents, `modelUsage` includes them"]
title: "Subagent calls are always in the total, and kept apart per run"
---
## Requirement

- The calls of subagents are part of every total.
- They are also kept apart per run: the main session, a child, a grandchild.
