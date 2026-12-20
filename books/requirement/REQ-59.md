---
id: "01a28fb6-ff0e-72ad-b87d-cb12f9c9ac23"
key: "REQ-59"
after: ["REQ-41", "REQ-8"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
title: "A prompt can be given an account, and the calls that answer it take it"
---
## Requirement

- A prompt is a subject a label can be given to: an account, by hand or by a rule.
- Each call that answers the prompt takes that account, unless a label given to the call itself says otherwise; the row says which subject it took it from.
- A label of a whole session is one way of giving it, not the only one.
