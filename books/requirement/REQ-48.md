---
id: "01a28fb6-ff0e-72ad-b87d-cb07f3117d02"
key: "REQ-48"
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
replaces: ["REQ-14"]
title: "A label or a link can be given again afterwards, and every earlier one is kept"
---
## Requirement

- Any label or link that is wrong (an account, a piece of work, a commit tie) can be replaced or withdrawn afterwards.
- The earlier one is not deleted; the new one is a record that names the one it replaces.
