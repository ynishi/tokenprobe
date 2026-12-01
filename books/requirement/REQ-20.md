---
id: "01a2318a-3c40-77c8-8dbf-9ab3adfc8f09"
key: "REQ-20"
area: "outcome"
basis: ["Measured (git 2.53.0): after a squash merge, a fixup or a reworded amend, the recorded evidence of a commit no longer leads to it", "Measured: a reverted commit is still reachable from the branch it was reverted on"]
title: "An outcome is in one of four states (yield, loss, pending, unknown), and the time of judgement is kept"
---
## Requirement

- The states are: yield, loss, pending, unknown.
- Something that can no longer be followed is unknown, not a loss.
- The time at which a judgement was made is kept.
