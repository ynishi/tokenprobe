---
id: "01a2318a-3c83-75ea-8d4c-ec4fb7e6a631"
key: "ADR-16"
chosen: "yield, loss, pending, unknown. A commit that cannot be followed after its hash changed is unknown"
kind: "decision"
materials: ["Measured (git 2.53.0): squash, fixup and a reworded amend cut the recorded evidence", "Measured: a reverted commit is still reachable from the branch"]
rejected: ["Count what cannot be followed as a loss"]
serves: ["REQ-20"]
title: "Four outcome states, and what can no longer be followed is unknown, not a loss"
---
## Grounds

That the evidence was cut and that the work was thrown away are different things. And because a reverted commit stays reachable, being reachable is not enough to be a yield: a revert has to be looked for.
