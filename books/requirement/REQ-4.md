---
id: "01a2318a-3c40-77c8-8dbf-9aa36d93c4e1"
key: "REQ-4"
area: "count"
basis: ["Adding an estimate of text length to the provider's own count inflates input tokens several times over"]
title: "An estimated value is never added to a measured one"
---
## Requirement

- What the provider returned (measured) and what tokenprobe worked out (estimated) are separate fields.
- An estimate is never added into a measured total.
- A value that could not be counted is held as absent, not as 0.
