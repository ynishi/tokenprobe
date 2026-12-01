---
id: "01a2318a-3c83-75ea-8d4c-ec46281e6f45"
key: "ADR-7"
chosen: "Two fields. The price table has a version and a date. Output says neither is a bill"
kind: "decision"
materials: ["Provider documentation: the reported cost is an estimate computed at list price"]
serves: ["REQ-6"]
title: "Cost has two fields: what the provider reported, and what a price table gives"
---
## Grounds

The provider's own figure is an estimate. With the source of each value kept, a corrected price table shows which values move.
