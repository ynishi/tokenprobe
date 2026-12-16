---
id: "01a27c08-e21e-77c1-b0f8-ebe083b44e0c"
key: "ADR-83"
amends: ["ADR-3", "ADR-10", "ADR-15", "ADR-35", "ADR-36"]
chosen: "tokenprobe reads no record of the cvr workflow: there is no adapter for it and no template that links by it. The templates are a commit on the default branch, a commit contained in a tag and a merged pull request, and the records of outcomes are those of Git and GitHub. A cvr run is not a kind of run of its own; a subagent is told by the agent id the provider gives it, as any run is"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-15: the cvr workflow is not supported", "Review before 0.1.0, 2026-12-15: nothing of cvr was built, and REQ-18 and REQ-19 still asked for it"]
rejected: ["Building the cvr adapter and template after 0.1.0: it is not wanted, not only late"]
serves: ["REQ-18", "REQ-19"]
title: "No adapter or template reads the records of the cvr workflow"
---
## Decision

The cvr workflow is not supported. The first use on the authors' own development (ADR-3) is checked against Git and GitHub, whose adapters are built. REQ-18 and REQ-19 name the adapters and templates that are.
