---
id: "01a28fb6-ff0e-72ad-b87d-cb01268b6e67"
key: "REQ-42"
after: ["REQ-41"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
title: "An account carries tags, so that accounts can be gathered other than by the tree"
---
## Requirement

- An account can carry any number of tags the user defines in the chart (for example, direct and indirect).
- Tags belong to the chart and change with its version; a row names its account, and the account's tags are read from the chart of the version the label was given under.
- tokenprobe fixes no tag of its own.
