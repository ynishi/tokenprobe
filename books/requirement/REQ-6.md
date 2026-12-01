---
id: "01a2318a-3c40-77c8-8dbf-9aa5dd29ab93"
key: "REQ-6"
area: "count"
basis: ["Provider documentation: the reported cost is an estimate and may differ from the bill"]
title: "Cost is held as what the provider reported and what a price table gives, and the price table has a version and a date"
---
## Requirement

- Cost has two fields: the value the provider reported, and the value computed from a price table.
- The price table has a version and a date.
- A model with no price is reported as unpriced, not as 0.
- Output says that neither value is a bill.
