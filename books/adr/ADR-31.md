---
id: "01a2318a-3c83-75ea-8d4c-ec5e3f513afe"
key: "ADR-31"
kind: "open"
needs: "A trial of tying the agent id to the commit in the PostToolUse hook"
title: "How a commit is tied to the subagent that made it"
when: "Links"
---
## What there is

The environment of a tool's subprocess has the session id and no agent id. The provider event of the commit carries the agent id.
