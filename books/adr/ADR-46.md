---
id: "01a235d6-6a1c-70e9-ae5c-c75be437c75c"
key: "ADR-46"
chosen: "A change of price over time is written in one price table, as entries for a model whose periods of effect do not overlap; the table's version tells corrected writings of a table apart, and one invocation of a command uses one table"
kind: "decision"
materials: ["REQ-6: the price table has a version and a date", "ADR-7: a corrected price table shows which values move"]
rejected: ["Choose among several versions of a table by the time of the call", "Merge several tables in one invocation"]
serves: ["REQ-6"]
title: "A table's version and its periods of effect are kept apart, and a command uses one table at a time"
---
## Grounds

A version tells writings of a table apart; a period says when a price applied. Choosing a version by a call's time would make a correction and a change of price indistinguishable; with one table per invocation, running again with a corrected table shows which values move (ADR-7).
