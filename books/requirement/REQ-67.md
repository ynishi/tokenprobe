---
id: "01a2bd78-4ab9-73d9-8b40-85bb3589c6d3"
key: "REQ-67"
area: "count"
basis: ["Provider documentation: the reported cost is an estimate and may differ from the bill", "Decision of the maintainer, 2026-12-28: what a call cost is asked for different ends, so each ground has a line of its own; tokenprobe counts the tokens and the price"]
replaces: ["REQ-44"]
title: "The cost of a call is held as lines of different grounds, which are never made one"
---
## Requirement

- The cost of a call is held as separate lines, each on a ground of its own: the amount the provider reported, the amount at the public list price in effect on the day of the call, and the amount at a price table the user registered.
- A line has an id and says its ground.
- No line is filled from another, and they are not made one.
- A call whose amount a line cannot tell says that it has none; it is not 0.
- No line is said to be the bill.
