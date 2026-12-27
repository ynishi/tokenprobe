---
id: "01a28767-d751-7692-972a-1500bca1e41f"
key: "TERM-33"
decided_by: ["ADR-149"]
definition: "What the import keeps of one tool call that starts a subagent or sends one a message, from the line that holds the call's `tool_use` in the transcript of the run that made it: its session and its id, the run, and the prompt it was made in or, in a subagent, the instruction it answers. It holds ids and short words only, never the tool's input"
related: ["TERM-34", "TERM-35"]
scope: "outcome"
title: "tool call record"
---
