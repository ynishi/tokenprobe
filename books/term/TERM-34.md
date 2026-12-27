---
id: "01a28767-d7ae-7068-962c-3899e737716b"
key: "TERM-34"
decided_by: ["ADR-149"]
definition: "That a subagent's run was started: the tool call that started it and the run that tool call was made in, the session itself when none is named. Read from the subagent transcript's metadata (`toolUseId`, `parentAgentId`) by the import, and named by the session and the agent id. The calls of a run whose start is not seen have no prompt served, unless they answer a later instruction"
related: ["TERM-33", "TERM-35"]
scope: "outcome"
title: "run start"
---
