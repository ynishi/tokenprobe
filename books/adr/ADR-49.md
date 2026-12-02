---
id: "01a235d6-6a1c-70e9-ae5c-c75e394689f5"
key: "ADR-49"
chosen: "A computed cost is exact: prices are read as decimal numbers, never through binary floating point, and costs are multiplied and added with no rounding, in the text for a person as well; a price with more digits than can be held exactly is refused, not rounded"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02: no rounding, including the text for a person"]
rejected: ["Round each call's cost to a fixed number of digits", "Round only the text for a person", "Read prices as floating-point numbers"]
serves: ["REQ-27", "REQ-36"]
title: "A computed cost is never rounded"
---
## Grounds

Multiplying a decimal by a count and adding decimals are exact, so anyone can recompute a computed cost from the table and the tokens and get the same digits (REQ-36). A rounded figure would need its rule stated beside it.
