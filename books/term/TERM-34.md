---
id: "01a28767-d7ae-7068-962c-3899e737716b"
key: "TERM-34"
decided_by: ["ADR-141"]
definition: "That a subagent's run was started: the tool call that started it and the run that tool call was made in, the main run when none is named. Read from the subagent transcript's metadata (`toolUseId`, `parentAgentId`) by the import, and named by the session and the agent id. A nested run's parent is the one its start names. A run whose start is not seen has its calls outside any work, never placed by the prompt id they carry"
related: ["TERM-29", "TERM-33", "TERM-35"]
scope: "outcome"
title: "run start"
---
