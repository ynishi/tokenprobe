---
id: "01a2318a-3c83-75ea-8d4c-ec5e3f513afe"
key: "ADR-31"
chosen: "The run of a commit made by a subagent is told by the agent id in the stdin of the PostToolUse hook of the tool call that made it. Where the commit's full hash comes from, and how a tool call is known to have made a commit, are left to REQ-10 and the design of links"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-03", "Measured (2026-12-03, a session without a person in which one subagent ran git add and git commit, hooks added for that process only; the version of Claude Code was not recorded in this run): the PostToolUse hook of both tool calls received an agent id, the same value as the SubagentStop hook's and as the run of that subagent's calls on both paths; no hook of a commit lacked one", "Measured (same run): the names of the hook process's environment variables that contain AGENT were AI_AGENT, CLAUDE_CODE_SUBAGENT_MODEL and GPG_AGENT_INFO; their values were not read", "Observed before 2026-12-02 (the open question as first written; how it was observed was not recorded): the environment of a tool's subprocess has the session id and no agent id", "Not measured: the values of those variables; several subagents committing at once; a commit made by the main session; how the hook's tool call is tied to a full hash, and a quiet commit"]
rejected: ["Read the agent from an environment variable: no variable is known to name the agent, and the hook's stdin does, as measured", "Have the agent write the run into the commit, as a trailer: it would rest on the agent doing so, and what nothing guarantees is an estimate (REQ-21)", "Take the agent only from the provider's event of the tool call: that event carries the agent id and the full hash, but needs the telemetry path to be on; for the run, the hook needs nothing more"]
serves: ["REQ-10", "REQ-11"]
title: "The subagent that made a commit is told by the agent id in the PostToolUse hook"
---
## Decision

The hook that runs after a tool call receives, in its stdin, the agent id of the run that made the call. When that call made a commit, that agent id is the run of the pair that links the commit (REQ-10), and it is a record, not an estimate (REQ-11).

This decides the run side of the pair only. The full hash comes as REQ-10 says: from a source that carries it, or from a short hash the repository resolves to one. How a tool call is known to have made a commit, and a commit that prints no hash, are left to the design of links.

## Grounds

- Measured: the hook of a commit made by a subagent received the subagent's agent id, the same value as the run tokenprobe gives its calls (ADR-36).
- No environment variable is known to name the agent, so the hook's stdin is where the agent is known.
