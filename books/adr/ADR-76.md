---
id: "01a26d18-b8a1-71a3-bc46-3d1aadf8bebb"
key: "ADR-76"
amends: ["ADR-61"]
chosen: "The hook after a Bash call is PostToolUse, or PostToolUseFailure when the call failed, as ADR-61 says; a PostToolUse of the Bash tool whose `tool_response` is a text, not an object, is also the hook after a call that failed. Its span ends there, and its output, the text, is not read, so the commits added in its span are estimates (ADR-61). A PostToolUse whose `tool_response` is an object without `stdout` and `stderr` as texts, or is neither an object nor a text, is an unreadable input (ADR-42)"
kind: "decision"
materials: ["Provider documentation of hooks, read 2026-12-13 through a summary: the result of a failed call is the text of its error, and the example of a failed Bash call is PostToolUseFailure", "ADR-61: a call that failed (a commit with nothing staged) reached PostToolUseFailure, as measured; whether the input of PostToolUseFailure holds the output was not measured", "Not measured: which hook a Bash call that exits with a nonzero code reaches", "Measured (2026-12-13, Claude Code v2.1.346, the hooks `tokenprobe setup --print` gives, with `tokenprobe` built from 6fe376f, added for the measured process only; sessions without a person on Haiku in repositories made for measuring, with the user's own settings, CLAUDE.md, memory, MCP servers and plugins left out): every Bash call that exited with a nonzero code reached PostToolUseFailure, whose input held no `tool_response`, and none reached PostToolUse with a text"]
rejected: ["Record a PostToolUse whose result is a text as an unreadable input: its mark would pair with no hook after it, the call would have no span, and every commit made in it would lose the call that bounds it", "Read the text for git's summary lines: ADR-61 does not read the output of a failed call", "Read it as a call that succeeded and printed nothing: a failed call would be told as one that named no commit (REQ-31)"]
serves: ["REQ-54", "REQ-37"]
title: "A PostToolUse of Bash whose result is a text is the hook after a failed call"
---
## Decision

ADR-61 is amended in which hook ends a failed call's span: a PostToolUse whose result is the text of an error ends it, as PostToolUseFailure does, and its output is not read. Which of the two the agent sends is the adapter's to read (REQ-37).

## Grounds

- The provider's documentation says that the result of a failed call is the text of its error, and gives PostToolUseFailure as the example. Which hook a Bash call that exits with a nonzero code reaches has not been measured, so the reading has to be right for both.
- Read as failed, the call's span ends either way, as ADR-61 requires of a failed call, and nothing of the output is read.
- Read as unreadable, the mark would pair with no hook after it: the call would have no span, and the record of the unreadable input would be the only trace (ADR-61: a mark no hook after it is paired with never becomes a sighting).
