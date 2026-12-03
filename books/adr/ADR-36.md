---
id: "01a2318a-3c83-75ea-8d4c-ec632b779e6b"
key: "ADR-36"
chosen: "A cvr run's id is the agent id the provider gives the subagent, the same value by which tokenprobe tells the run of that subagent's calls on both paths; a task is linked to its runs through cvr's records, and a run to its calls by that value, with no table of its own between them"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-03", "Read (2026-12-03, cvr's adapter for Claude Code): cvr takes a run's id as it is from the agent id in the stdin of its hooks (SubagentStop, and PreToolUse of the hand-back); at the hand-back it finds the run's transcript as agent-<agent id>.jsonl in the session's directory of subagents, and at SubagentStop the hook gives the transcript's path", "Measured (2026-12-03, a session without a person in which one subagent made one commit, hooks added for that process only; the version of Claude Code was not recorded in this run): the agent id received by the SubagentStop hook was the same value as the run of that subagent's calls from the events, the run from the transcript and the name of the subagent's transcript file; reconciliation agreed on all 5 calls", "Measured (2026-12-02, Claude Code v2.1.334, a session with two subagents at once, ADR-55): the two paths named no different run for any of the 21 calls they both held", "Not measured: the hook's agent id compared when several subagents run at once"]
rejected: ["Keep a table from cvr's run ids to the provider's agent ids: the two are one value, and a table would be a second copy of it, which could come to disagree", "Link a task to calls by the time its runs ran: order and time are not a record (REQ-9)"]
serves: ["REQ-8", "REQ-12"]
title: "A cvr run's id is the provider's agent id, and runs are linked to calls by it"
---
## Decision

cvr names a run by the agent id its hooks receive. tokenprobe tells the run of a subagent's call by the same agent id, from the events and from the transcript (ADR-21). So the links from a task to its runs are cvr's records, and from a run to its calls this one value; nothing is mapped in between.

This does not decide whether this repository moves under cvr (ADR-35): cvr's adapter has been read, its records have not.

## Grounds

- cvr's adapter reads the id as it is; the transcript file a subagent writes is named by its agent id.
- One run of a subagent, measured from four places at once (the hook, the events, the transcript, the file name), gave one value.
- A table would be a second copy of one value; if a later version of the provider gave them different values, the link would stop matching and be reported as unlinked (REQ-12), not guessed.
