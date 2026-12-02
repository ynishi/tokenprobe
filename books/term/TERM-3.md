---
id: "01a2318a-3cbe-74a5-9c0b-4623f5352c65"
key: "TERM-3"
decided_by: ["ADR-21"]
definition: "One agent running once: the main session, a subagent it started, or a subagent started by a subagent. A run belongs to one session. Its place in that session's hierarchy is read from the agent id and the parent agent id; the place alone names a run only within its session, since every session has a main run"
related: ["TERM-1"]
scope: "ledger"
title: "run"
---
