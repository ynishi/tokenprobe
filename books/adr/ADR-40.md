---
id: "01a23496-2c4d-72a5-a609-c0b548b1c90b"
key: "ADR-40"
amends: ["ADR-8", "ADR-24", "ADR-38"]
chosen: "A fact about a call is an observation: what one path (the provider's events, or the session transcript) said about one call. An observation is identified by its path and the ids that path carries: the request id for an event, the pair of message id and request id for a transcript. It also carries an id of its own, given when it is received. Observations are kept as received. A call is not a fact of its own: it is worked out from the observations that share a request id, and like anything worked out it can be rebuilt from them (ADR-38)"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02", "Reconciliation matches the calls of the two paths (REQ-30), and the provider deletes transcripts after about 30 days by default", "Review of the design of the first stage, 2026-12-02: whether a second observation with different content ever arrives has not been measured"]
rejected: ["One stored record per call, with the two paths merged when they are received"]
serves: ["REQ-2", "REQ-7", "REQ-27", "REQ-30"]
title: "The ledger's facts are observations, one per path a call was received by, and a call is put together from them"
---
## Grounds

- Reconciliation compares what the two paths said about the same call. If the paths were merged on receipt, one side would be thrown away and the comparison could not be made, or made again, later.
- What was counted has to stay when the source is gone (REQ-7). The transcript is deleted by the provider; an observation taken from it keeps that side of the comparison.
- A stored call would have to be rewritten each time the other path arrived. An observation is written once (ADR-38).
- A call is still counted once (REQ-2): a call is one request id, however many observations it has.

An observation named from its identity is found again when the same thing is received twice; its own id lets a later record name it without repeating that identity.

ADR-24's fact that a call was made is now held as one observation per path; what a prompt asked for is still not a fact. ADR-8's smallest record of the ledger is the observation; the call it describes is what tokens and cost are counted for.

Which of two observations is the fact, when a second one arrives with the same identity and different content, is left open in ADR-43. Until that is decided the second is not used: it is kept apart, whole, with the fields in which it differs, and the call is counted by the observation received first. The call, and every total that includes it, carries in what it rests on (REQ-27) that a differing observation was received.

One observation per path doubles the number of files for a call seen on both; that is part of what ADR-39 measures.
