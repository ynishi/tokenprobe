---
id: "01a28fb6-ff0e-72ad-b87d-cb00a02e53de"
key: "REQ-41"
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up", "Decision of the maintainer, 2026-12-24: accounts are registered by the user, tokenprobe provides a default, ids are UUIDs so that a chart can be shared, and the management of accounts is a domain of its own"]
title: "Accounts are kept in a chart the user manages or takes as provided: a tree, where the chart, its versions and its accounts have ids that never change"
---
## Requirement

- The accounts calls are labelled with are those of a chart of accounts, kept apart from the rules that give them. The user defines a chart, or uses one tokenprobe provides, as it is or as a copy the user changes.
- An account can have one parent, so the chart is a tree (for example, service cost > infrastructure cost). A label names one account; its parents follow from the chart.
- The chart, each of its versions and each account have a UUID that never changes and is never used again. A name is not an id: it can change.
- An account is renamed, merged or retired only by a new version, which states how the accounts of the earlier version are read under it; a label keeps the version it was given under. An account is never deleted.
- A chart has one owner, who alone changes it. Others can use the same chart, or make a copy of their own, whose accounts have ids of their own and name the accounts they were copied from.
- The names tokenprobe gives to places that are not an account (unlabelled, not observed) cannot be the name of an account.
