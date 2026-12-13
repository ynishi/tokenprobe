---
id: "01a26d18-df98-7113-85c0-1ee3bff65185"
key: "ADR-77"
chosen: "`links --session <ID>` works out the links by the one rule over every call and every sighting of the ledger, as without `--session`, and then keeps the commits that a sighting of the session claims, each with the judgement the whole ledger gave it and every sighting that claims it, the short hashes printed in the session's sightings, and the counts of what its sightings could not read. A commit two sessions claim is in the range of each, with one judgement. The calls whose cost is split into runs with and without a link are the calls of the session's range (ADR-57). The shares of the sessions do not add up to the share of the whole ledger"
kind: "decision"
materials: ["ADR-57: the calls of a range are put together from the whole ledger first, so a call is the same in the whole and in its session's range", "ADR-61: the claims of two runs, as a record or as an estimate, leave a commit unlinked, and an entry in two spans leaves its commit unlinked", "ADR-73: the share is over the commits the sightings claim"]
rejected: ["Work the links out from the session's sightings and calls only: a commit another session also claims, or an entry another session's span holds, would be linked in the session's range and unlinked in the whole, and the same commit would have two judgements", "Keep a commit in the range of the sessions of the sightings its judgement names: a commit a session claims by its output only, whose entry two calls of another session share, is unlinked for the shared entry and names only the other session, and would leave the range of the session that claimed it", "Keep a commit in the range of the session of its linked run only: an unlinked commit has no run, and would be in no session's range"]
serves: ["REQ-11", "REQ-12", "REQ-31"]
title: "The links of one session are worked out over the whole ledger and then chosen: a commit is in the range of a session when a sighting of that session claims it"
---
## Decision

A range of one session is chosen after the links are worked out, not before. The links are worked out over every call and every sighting of the ledger, and a commit is in the range of a session when a sighting of that session claims it, whatever the strength of the claim and whatever the judgement. The judgement is the whole ledger's, so one commit has one judgement in every range it is in.

## Grounds

- ADR-61 judges a commit by what other runs claim and by what other calls' spans hold. Cutting the range first changes what is seen, and so changes the answer.
- The key of the range is the claim of a sighting, the same value that the share's population is made of (ADR-73), so a commit does not leave the session that claimed it.
- Two sessions that claim one commit both have it in their range; the shares of the sessions therefore do not add up to the share of the whole ledger, and the one commit counts in each.
- The calls of the session's range are chosen as ADR-57 says, from the calls put together over the whole ledger, so the cost of a run is the same in the range and in the whole.
