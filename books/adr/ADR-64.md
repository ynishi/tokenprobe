---
id: "01a23f1a-3432-7779-bf32-1ee38b80f5b1"
key: "ADR-64"
chosen: "`tokenprobe hook` is run by the agent's hooks PreToolUse, PostToolUse and PostToolUseFailure of the Bash tool. It reads the hook input on stdin, writes nothing on stdout and exits 0 whatever happens; an input it cannot read is an unreadable input (ADR-42). Of the input it keeps the session id, the agent id, the id of the tool call, the short hashes found, the repository's answers, for each journal an identifier that is not a path (a digest) and its position, for each entry added its old and new value and whether it is an amend, and the time it saw them. The command line, the output, the branch names and subjects in git's summary lines and journal, the authors in the journal, the transcript path and the working directory are read and not kept. Nothing is written to the settings of the agent: `setup --print` prints the hooks to add and how to remove them"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-04", "ADR-42: an input that cannot be read is recorded without its bytes unless the user asks to keep them", "Measured (2026-12-04, Claude Code v2.1.336, sessions without a person in a repository made for measuring, in nine scenes of commits, the measuring hooks added for that process and the agent started without leaving the user's own settings out): the input of PostToolUse of Bash held the call's output, as standard output and standard error, in 31 of 31", "Measured (2026-12-04, the hook process run directly, not through the agent, 30 times each): a hook that records, written in an interpreted language, took about 31 ms per call at the median (31.0 ms before the call, 31.7 ms after it), and a hook that does nothing 0.6 ms; the program's own hook is to be measured when it is built"]
rejected: ["Exit with an error when the input cannot be read, to tell the user: a hook that fails can stop or disturb the agent; an unreadable input is reported by the ledger instead (REQ-31)", "Write the hooks into the agent's settings when installing: what installing changes is stated with how to undo it (REQ-38), and printing leaves the change to the user", "Keep the output, to read it again later: it is the content of the work and may hold what identifies the user (ADR-42)"]
serves: ["REQ-7", "REQ-31", "REQ-35", "REQ-37", "REQ-38"]
title: "The hook takes in what it can and never stops the agent; it keeps hashes and ids, not what it read to find them"
---
## Decision

The hook is a way in for facts, not a gate. It never changes what the agent does, and it keeps the least it needs to draw a link.

## Grounds

- A hook runs inside every tool call of the agent. If it failed or waited, the user's work would stop for a record.
- The output is read only to find short hashes; what is kept is the hashes, the repository's answers and the commits of the journals, with each journal named by a digest rather than its path. The rest is the content of the work and is not the ledger's to keep.
- The time a hook takes is paid on every call, so it is measured; the figure measured is of a stand-in, not of the program's hook.
