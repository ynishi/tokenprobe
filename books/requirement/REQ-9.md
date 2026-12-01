---
id: "01a2318a-3c40-77c8-8dbf-9aa896996657"
key: "REQ-9"
area: "link"
basis: ["Measured: no event field ties an Agent tool call to the subagent it started; two subagents ran overlapping for about 18 seconds"]
title: "Which call started which subagent is held as a record, not inferred from order or time"
---
## Requirement

- The tie between a tool call and the subagent it started comes from a record: the hook input, or the subagent transcript's metadata.
- A tie inferred from order or time is marked as an estimate.
