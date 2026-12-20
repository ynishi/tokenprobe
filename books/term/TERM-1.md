---
id: "01a2318a-3cbe-74a5-9c0b-4621924465b3"
key: "TERM-1"
decided_by: ["ADR-5", "ADR-120", "ADR-40", "ADR-58"]
definition: "One request to a provider's API, identified by its request id. A request the provider states failed, and for which it states no tokens, is not a call (its line in a transcript is an error response). What tokens and cost are counted for; worked out from its observations, not kept as a fact of its own"
scope: "ledger"
title: "call"
---
