---
id: "01a2318a-3c40-77c8-8dbf-9aa45c6915c6"
key: "REQ-5"
area: "count"
basis: ["The provider returns input without cache; the OpenTelemetry GenAI conventions define input as the total including cache"]
title: "Whether input includes cache is fixed as part of the field's meaning, and every hand-over states the conversion"
---
## Requirement

- In the ledger, input excludes cache.
- When values are handed to or taken from another system, the conversion to that system's convention is explicit.

## Why

The two conventions differ by the whole cache volume. A hand-over that leaves the convention unstated doubles or drops the cache tokens, and the cost with them.
