---
id: "01a2c5a6-45e3-7463-8659-47b5cfff8014"
key: "REQ-72"
after: ["REQ-34", "REQ-37", "REQ-46"]
area: "run"
basis: ["Decision of the maintainer, 2026-12-30: the rows are made to be read by other tools, which can send them on, so a promise that nothing is sent anywhere cannot be kept and says nothing of use"]
replaces: ["REQ-35"]
title: "Which tool gets what tokenprobe hands on is for the user to decide, and what is in it is written down"
---
## Requirement

- The user decides which tool gets what tokenprobe hands on.
- The text of prompts, the whole input and output of tool calls, commands and paths are not kept in the ledger, so they are in nothing that is handed on.
- Every field of the rows is written down where the user reads how the rows are used.
- A connection tokenprobe makes by itself is written down, with whom it is made and what is in it, and the user can turn it off.
