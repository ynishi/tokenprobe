---
id: "01a23f1a-3432-7779-bf32-1edffcfbc708"
key: "ADR-60"
amends: ["ADR-9", "ADR-12"]
chosen: "When a tool call printed a short hash, the hook that runs after the call reads the short hashes in git's summary lines of the call's output, and asks the repository of the hook's working directory, at that moment, for every object whose name begins with each. Exactly one object, a commit, is the full hash; none, several or one that is not a commit leaves the short hash unresolved, and it is not linked, as an estimate or otherwise. A commit the output names no hash for takes its full hash from the journal entry that added it (ADR-63). The answer is kept as received; whether it links is decided when the ledger is read. A sighting is identified by its session and the id of its tool call; when the hook input has no id of the tool call, by what it holds other than the time it was seen, so that two tool calls of one run that saw the same are one sighting. ADR-43 holds for sightings identified by the id of their tool call: of two with one identity and different content, the first is the fact and the links drawn from it carry a mark"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-04", "ADR-31: the run of the commit is told by the hook's agent id; the hash is left to the design of links", "Measured: the hook input carries seven characters (REQ-10)", "Measured (2026-12-04, Claude Code v2.1.336, sessions without a person in a repository made for measuring, in nine scenes of commits, the measuring hooks added for that process and the agent started without leaving the user's own settings out): of 10 summary lines of git in the output of tool calls, 9 resolved to exactly one commit, 1 resolved to none (a printed line that only looked like one) and 0 to several", "Measured (the same measurement): the id of the tool call was in every PreToolUse and PostToolUse input of Bash measured (34 and 31)"]
rejected: ["Keep ADR-9's estimate for a short hash that does not resolve: REQ-12 does not link what is not one thing, and REQ-10 pairs a short hash only when it resolves", "Take the full hash from the provider's event only: it needs the telemetry path to be on (ADR-31)", "Take HEAD at the hook: another run may have committed in the same working tree since", "Resolve the short hash when the ledger is read: the repository may have changed, and the hook's directory is not kept"]
serves: ["REQ-10", "REQ-12"]
title: "When a tool call printed a short hash, the full hash of the commit it made is the one the repository gives, at the hook, for that short hash; a short hash that does not resolve is not linked"
---
## Decision

ADR-9 is amended in its last clause: a short hash that does not resolve is not linked (REQ-12), instead of being an estimate. ADR-12 is amended in its second sentence: without a trailer, the hash of a commit whose short hash the call printed comes from the repository's answer at the hook, and from the provider event when that path is on.

## Grounds

- The hook input carries seven characters. The repository is asked at the hook, while it is as the call left it; later it may have changed.
- Measured: 9 of 10 summary lines resolved to one commit. The one that resolved to none was a line printed by another command that only looked like a summary line, and it is not linked.
- The id of the tool call was in every PreToolUse and PostToolUse input of Bash measured, so a sighting is found again by it when the same input arrives twice.
