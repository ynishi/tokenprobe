---
id: "01a28767-d814-77c4-b783-977aa4c2b4b5"
key: "TERM-35"
decided_by: ["ADR-149"]
definition: "The instruction a call of a subagent's run answers: the run's opening instruction, a later instruction of the session itself, or a message from another run; or a copy of a response of the run that started it, or none reached. Read by the import within the subagent's transcript, following the parent links of the call's first line to the first line of one of those shapes, never by time or by the order of lines. It decides the prompt the call served"
related: ["TERM-33", "TERM-34"]
scope: "outcome"
title: "instruction of a call"
---
