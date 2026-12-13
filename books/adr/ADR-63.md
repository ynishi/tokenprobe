---
id: "01a23f1a-3432-7779-bf32-1ee2bc1b3121"
key: "ADR-63"
chosen: "A commit added to a journal of HEAD in a tool call's span (ADR-61) for which the call's output gives no short hash, as for `git commit -q`, is linked to the call's run as an estimate, except when ADR-61's rules for two spans or two runs leave it unlinked. It is not a record, and it is not left unlinked for want of a hash. Like any estimate it counts only where a definition turns estimates on (ADR-11)"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-04", "Measured (2026-12-04, Claude Code v2.1.336, sessions without a person in a repository made for measuring, in nine scenes of commits, the measuring hooks added for that process and the agent started without leaving the user's own settings out): 1 entry was added in a call's span without a summary line of git in the output, and it was the quiet commit", "Not measured: two runs committing quietly at once in one working tree", "Measured (2026-12-13, Claude Code v2.1.346, the hooks `tokenprobe setup --print` gives, with `tokenprobe` built from 6fe376f, added for the measured process only; sessions without a person on Haiku in repositories made for measuring, with the user's own settings, CLAUDE.md, memory, MCP servers and plugins left out): the 2 quiet commits, one by the main run and one by a subagent, were linked as estimates, added and not named, to the run that made each, 2 of 2; under records only neither was counted"]
rejected: ["Leave it unlinked: the entry shows the commit was made in the repository while the call ran, which is evidence, though not of which call", "Count it as a record: nothing in the output ties the entry to this call, and another run in the same working tree makes the same entry (ADR-61)"]
serves: ["REQ-10", "REQ-11"]
title: "A commit added during a tool call whose output names no hash for it is an estimate"
---
## Decision

The hook sees no hash for a quiet commit. The entry added in the call's span is the only evidence, and it is kept as an estimate.

## Grounds

- The span says the commit was made while the call ran, not that the call made it, so it cannot be a record (REQ-11).
- Leaving it out would hide work that can be shown, apart, as an estimate; a definition that uses records only does not count it (ADR-11).
