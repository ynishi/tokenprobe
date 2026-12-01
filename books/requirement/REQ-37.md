---
id: "01a2318a-3c40-77c8-8dbf-9ac46b758ef2"
key: "REQ-37"
area: "run"
basis: ["Provider documentation: the transcript format is internal and changes between versions"]
title: "What breaks when a provider changes its outputs is confined to adapters"
---
## Requirement

- Differences between providers, and between the outputs of one provider, are handled inside adapters only.
- The core (the ledger's types and rules) knows no provider's format.
