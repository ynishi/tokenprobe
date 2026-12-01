---
id: "01a2318a-3c83-75ea-8d4c-ec48f8da509e"
key: "ADR-9"
chosen: "(run, 40-character hash). A hash known by seven characters links only when the repository resolves it to one full hash; otherwise it is an estimate"
kind: "decision"
materials: ["Measured: the event carries the full hash, the transcript and the hook input carry seven characters"]
serves: ["REQ-10"]
title: "A commit link is a pair of run and full hash; a short hash links only when it resolves"
---
## Grounds

Seven characters do not say for certain, later, whether the commit stayed.
