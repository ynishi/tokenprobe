---
id: "01a23496-4253-77fa-a928-524a885a1aed"
key: "TERM-18"
decided_by: ["ADR-5", "ADR-40"]
definition: "What one path (the provider's events, or the session transcript) said about one call: its ids, its tokens and the other fields the ledger takes from that path. The unit in which the ledger keeps facts about calls. Identified by its path and, for an event, the request id; for a transcript, the pair of message id and request id. A call is worked out from the observations that share its request id"
related: ["TERM-1", "TERM-17"]
scope: "ledger"
title: "observation"
---
