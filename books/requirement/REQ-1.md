---
id: "01a2318a-3c40-77c8-8dbf-9aa0a1fd38cb"
key: "REQ-1"
area: "count"
basis: ["Measured: the provider's `api_request` event carries these values per call (Claude Code v2.1.333)"]
title: "The smallest thing counted is one model call, with four kinds of tokens and the lifetime split of cache writes"
---
## Requirement

- The smallest unit counted is one call to the provider's API.
- Tokens are held as four kinds that do not overlap: input, output, cache read, cache write.
- Cache writes carry their split by lifetime (5 minutes, 1 hour).
