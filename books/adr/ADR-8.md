---
id: "01a2318a-3c83-75ea-8d4c-ec4764835fda"
key: "ADR-8"
chosen: "The ledger's smallest record is the call, always with the ids of its prompt, run and session. The unit that is the denominator of a yield is declared by the outcome definition: a task under the cvr template, a commit or a pull request under the Git ones"
kind: "decision"
materials: ["A session does not match the boundaries of a piece of work: one session touches several, and one piece of work spans several sessions", "ADR-1"]
rejected: ["The session as the unit", "The pull request as the unit", "The prompt as the unit"]
serves: ["REQ-8", "REQ-15"]
title: "No single unit of work is fixed: the unit an analysis groups by is declared by the outcome definition"
---
## Grounds

- Cost attaches as a fact to a call; how calls are grouped lies outside the record, in a workflow or in a key the user supplies.
- If the user defines the outcome, the unit is part of that definition.
