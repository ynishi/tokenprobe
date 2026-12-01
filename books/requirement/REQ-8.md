---
id: "01a2318a-3c40-77c8-8dbf-9aa7cb84213d"
key: "REQ-8"
area: "link"
basis: ["Measured: events carry the session id, the prompt id and, inside a subagent, the agent id"]
title: "A call can be followed to its prompt, its session and its run by ids"
---
## Requirement

- Every call holds the ids of its prompt, its session and its run.
- The reverse holds too: from a run to all of its calls.
