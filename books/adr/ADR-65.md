---
id: "01a23f1a-3432-7779-bf32-1ee4cbb95e94"
key: "ADR-65"
amends: ["ADR-21"]
chosen: "The place of the hook's run is read by ADR-21's rule with the parent left unsaid: no agent id is the main run; an agent id is that agent. It is matched to the ledger's run of the same session and the same agent id, whatever its parent. A link whose run has no calls in the ledger is kept and counted as such"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-04", "ADR-36: runs are linked to calls by the provider's agent id", "Measured (2026-12-04, Claude Code v2.1.336, sessions without a person in a repository made for measuring, in nine scenes of commits, the measuring hooks added for that process and the agent started without leaving the user's own settings out): no hook input had a member naming a parent (0), a grandchild subagent's included, whose input carried its own agent id", "Measured (the same measurement): the commit of the main session had no agent id (1 of 1); a subagent's inputs carried its agent id (20 of 20 inputs of PostToolUse of Bash)"]
rejected: ["Read an agent id without a parent in the hook input as a subagent the main session started, as ADR-21 reads an event: a grandchild would be placed under the main session, and its link would not meet the ledger's run of it", "Wait for the hook input to carry the parent agent id: nothing says it will"]
serves: ["REQ-8", "REQ-10", "REQ-12"]
title: "The run of a hook is its agent id, or the main run when it has none, matched to the ledger's run of the same session and agent id whatever its parent"
---
## Decision

ADR-21 is amended in how it is applied to the hook input. There, an agent id without a parent agent id does not say that the main session started the run, since the input carried none for any run in what was measured. ADR-21 holds as it is for the events and the transcript.

## Grounds

- The hook input of a grandchild carried its own agent id and no parent. Read by ADR-21 as it is, it would be a child of the main session.
- An agent id names one run in a session (ADR-36), so the match needs no parent.
- A link whose run has no calls in the ledger is not dropped; it is counted, so what is not matched is seen.
