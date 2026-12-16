---
id: "01a27c08-e21e-77c1-b0f8-ebe378a80988"
key: "ADR-86"
amends: ["ADR-21"]
chosen: "A run's place in the hierarchy is kept as ADR-21 says; which tool call started a subagent is not read or kept in 0.1.0, and the crate docs name it as a limit. Keeping it changes the shape of the facts and is decided on its own"
kind: "decision"
materials: ["Review before 0.1.0, 2026-12-15: the tie was never built, and nothing said so", "Decision of the maintainer, 2026-12-15: 0.1.0 goes out without it, though much of the hierarchy's use rests on it"]
rejected: ["Holding 0.1.0 until it is built"]
serves: ["REQ-9"]
title: "Which tool call started a subagent is not kept in 0.1.0"
---
## Decision

The tie of a subagent to the call that started it is a limit of 0.1.0, stated in the crate docs.
