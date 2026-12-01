---
id: "01a2318a-3c83-75ea-8d4c-ec54eac5bd74"
key: "ADR-21"
chosen: "No agent id: the main session. An agent id and no parent agent id: a subagent the main session started. A parent agent id: started by the run of that id. Which tool call started a subagent comes from the hook input or the subagent transcript's metadata"
kind: "decision"
materials: ["Measured with Claude Code v2.1.333: two levels of nesting, and two subagents overlapping", "Provider documentation"]
serves: ["REQ-8", "REQ-9"]
title: "A run's place in the hierarchy is read from whether an event has an agent id and a parent agent id"
---
## Grounds

Every event of a grandchild carried the parent agent id, equal to the child's agent id. A child's events carry none: the field is absent when the starter is the main session.
