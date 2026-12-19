---
id: "01a235d6-6a1c-70e9-ae5c-c75d844257ee"
key: "ADR-48"
chosen: "A call is priced from the tokens, model and time it already carries, at its model's entry whose period holds that time; it is unpriced, with the first reason that applies, in this order: its tokens are absent; its time is absent; the table has no entry for its model; no period of that entry holds the time; its cache writes have to be priced by lifetime, because the two lifetimes are priced differently, and their split is absent; or they have to be priced by lifetime and their split does not add up to them"
kind: "decision"
materials: ["ADR-6: cache writes carry their split by lifetime", "ADR-41: a call's tokens may be absent, and the event's values are used when the paths differ"]
rejected: ["Price an unpriced call as zero", "Price cache writes at one lifetime's price when the split is missing", "Recompute whether the split adds up when pricing", "Match a model by prefix or alias"]
serves: ["REQ-6", "REQ-31"]
title: "How a call is priced, and when it is unpriced"
---
## Grounds

- Choosing one lifetime's price when the split is missing would guess; when the two prices are equal there is nothing to guess, and the call is priced.
- Whether the split adds up is decided once, when the call is put together; pricing reads that mark, so the two cannot disagree.
- A call whose two paths give different tokens is priced from the event's tokens (ADR-41) and keeps its mark. Which path's model and time a call takes is not decided by this record; a call whose paths give different times can fall in another period without a mark.
