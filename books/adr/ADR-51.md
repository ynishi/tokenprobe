---
id: "01a235dc-387f-7164-8f4b-a1d8dcab0b19"
key: "ADR-51"
kind: "open"
needs: "A measurement, over real sessions, of whether the time and the model of a call ever differ between the two paths, and by how much"
serves: ["REQ-27", "REQ-30"]
title: "Which path gives a call's model and time when the two paths differ, and whether a difference in time is marked"
when: "Intake, ledger and reconciliation"
---
## What there is

When the two paths give different tokens for a call, ADR-41 says which are used. No record says which path gives the call's model and time when those differ, nor whether a difference in time is marked on the call as a difference in tokens is.

A computed cost chooses the period of a price by the call's time (ADR-48), so a call whose paths give different times can be priced in another period, with no mark to say so.
