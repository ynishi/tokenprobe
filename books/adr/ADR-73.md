---
id: "01a26b37-87eb-76ca-9662-14bccaceffcb"
key: "ADR-73"
chosen: "The share of REQ-11 is taken over the commits that the sightings claim, each commit once: by record, by estimate, not linked. A short hash that resolved to no commit, or whose answer could not be read, is not in it; it is counted apart, by why it did not resolve (ADR-60): each sighting's printed short hash counts once, and one printed by two calls counts twice, as the claim of each call"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-12: the share is over commits", "REQ-10: a link to a commit is a pair of a run and a full hash", "ADR-60: of 10 summary lines measured, 1 resolved to none, a printed line that only looked like one", "Reasoned, 2026-12-12: a short hash a call's output printed is that call's claim, so one printed by two calls is two claims, as a commit named by two calls is claimed by each", "Measured (2026-12-13, Claude Code v2.1.346, the hooks `tokenprobe setup --print` gives, with `tokenprobe` built from 6fe376f, added for the measured process only; sessions without a person on Haiku in repositories made for measuring, with the user's own settings, CLAUDE.md, memory, MCP servers and plugins left out): the 1 line that only looked like a summary line was counted apart, as a short hash not found, and the share was taken over the 9 commits the sightings of the one-at-a-time scenes claimed"]
rejected: ["Take the share over commits and unresolved short hashes together: a short hash that is no commit would count as a commit not linked, and one commit could count twice, by its full hash and by a short hash that did not resolve elsewhere"]
serves: ["REQ-11", "REQ-12", "REQ-31"]
title: "The share linked is a share of the commits seen; a short hash that resolved to no commit is counted apart, by its reason"
---
## Decision

The share linked is the share of commits. What could not be named as a commit is reported beside it, not inside it.

## Grounds

- A short hash that does not resolve may name no commit at all, as measured; counting it as a commit left unlinked would report a part of the share that is not of commits.
- Reported apart, by reason, it is still seen (REQ-12, REQ-31).
