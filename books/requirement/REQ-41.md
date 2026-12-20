---
id: "01a28fb6-ff0e-72ad-b87d-cb00a02e53de"
key: "REQ-41"
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
title: "The user defines a chart of accounts: accounts in a tree, with an id and a version"
---
## Requirement

- The accounts calls are labelled with are defined by the user, in a chart kept apart from the rules that give them.
- An account can have one parent, so the chart is a tree (for example, service cost > infrastructure cost). A label names one account; its parents follow from the chart.
- The chart has an id and a version. An account is renamed, merged or retired only by a new version, which states how the accounts of the earlier version are read under it; a label keeps the version it was given under.
- The names tokenprobe gives to places that are not an account (unlabelled, not observed) cannot be the name of an account.
