---
id: "01a28767-d814-77c4-b783-977aa4c2b4b5"
key: "TERM-35"
decided_by: ["ADR-109"]
definition: "The instruction a call of a subagent's run answers: the run's opening instruction, a later instruction the main run sent, or a message from another run; or a copy of a response of the run that started it, or none reached. Read by the import within the subagent's transcript file, following the parent links of the call's first line to the first line of one of those shapes, never by time or by the order of lines, and named by the session, the agent id and the call's request id. It decides the call's piece of work: the opening instruction through the run's start, a later instruction through the main run's tool call that sent it"
related: ["TERM-29", "TERM-33", "TERM-34"]
scope: "outcome"
title: "instruction of a call"
---
