---
id: "01a28fb6-ff0e-72ad-b87d-cb0353f2d8b0"
key: "REQ-44"
area: "count"
basis: ["Provider documentation: the reported cost is an estimate and may differ from the bill", "Decision of the maintainer, 2026-12-19: tokenprobe keeps no price table and computes no cost"]
replaces: ["REQ-6"]
title: "Cost is held as the provider reported it, and tokenprobe computes none"
---
## Requirement

- The cost of a call is the value the provider reported, kept as it was received.
- tokenprobe holds no price table and computes no cost: whoever wants one computes it from the tokens on the rows.
- Output says that the value is not a bill.
