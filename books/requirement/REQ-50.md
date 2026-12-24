---
id: "01a28fb6-ff0e-72ad-b87d-cb096f292e93"
key: "REQ-50"
after: ["REQ-41", "REQ-42"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up", "Decision of the maintainer, 2026-12-24: accounts are registered by the user, tokenprobe provides a default, ids are UUIDs so that a chart can be shared, and the management of accounts is a domain of its own"]
replaces: ["REQ-22"]
title: "Each call is given an account from the chart in use"
---
## Requirement

- Each call is given one account from the chart of accounts in use (REQ-41).
- tokenprobe fixes no axis of its own: direct or indirect, like any other grouping, is an account or a tag of the chart.
