---
id: "01a28fb6-ff0e-72ad-b87d-cb0fe8bc0a84"
key: "REQ-56"
area: "run"
basis: ["The OpenTelemetry GenAI conventions name the token attributes; they name no cost attribute yet", "Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
replaces: ["REQ-39"]
title: "The labelled rows are handed to other tools: JSON lines first, and tokens under the OpenTelemetry GenAI attribute names"
---
## Requirement

- The labelled rows are the main output, as JSON lines, one per call and one per tool call: each with its facts (tokens, the cost the provider reported), its labels and what each rests on. tokenprobe adds none of them up; other tools do.
- Tokens can be exported under the attribute names and rules of the OpenTelemetry GenAI conventions.
