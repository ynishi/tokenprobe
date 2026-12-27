---
id: "01a2318a-3c83-75ea-8d4c-ec43082edc86"
key: "ADR-4"
chosen: "OpenTelemetry events are the main path. The transcript supplies the links between runs and the tool calls, is what the events are compared with, and is the source for importing the past. No hook is needed"
kind: "decision"
materials: ["Measured with Claude Code v2.1.333 over headless runs", "Provider documentation: the transcript format is internal and changes between versions"]
rejected: ["Read the session transcript as the main path"]
serves: ["REQ-1", "REQ-8", "REQ-37"]
title: "Intake: the provider's telemetry events are the main path, and the session transcript gives the links, the comparison and the history"
---
## Grounds

- Tokens, cost and the full commit hash are together only in the events. The transcript has seven characters of the hash, and nothing for a quiet commit.
- The tie between a tool call and the subagent it started is only in the hook input and in the subagent transcript's metadata.
- The provider states that the transcript format is internal.
