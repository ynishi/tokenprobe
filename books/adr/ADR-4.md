---
id: "01a2318a-3c83-75ea-8d4c-ec43082edc86"
key: "ADR-4"
chosen: "OpenTelemetry events are the main path. Hooks supply the links. The transcript is the other side of reconciliation, and the source for importing the past"
kind: "decision"
materials: ["Measured with Claude Code v2.1.333 over seven headless runs", "Provider documentation: the transcript format is internal and changes between versions"]
rejected: ["Read the session transcript as the main path"]
serves: ["REQ-1", "REQ-8", "REQ-37"]
title: "Intake: the provider's telemetry events are the main path, hooks give the links, the session transcript is for reconciliation and for history"
---
## Grounds

- Tokens, cost and the full commit hash are together only in the events. The transcript has seven characters of the hash, and nothing for a quiet commit.
- The tie between a tool call and the subagent it started is only in the hook input and in the subagent transcript's metadata.
- The provider states that the transcript format is internal.
