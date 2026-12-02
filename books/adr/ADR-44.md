---
id: "01a234a5-8609-7316-9b8e-1da44b22b9ba"
key: "ADR-44"
amends: ["ADR-8"]
chosen: "The prompt id of a call read from a transcript is the one on the line that started its turn: from the first line of the call's response, the transcript's parent links are followed to the first line that carries a prompt id. A call whose links do not lead to such a line has no prompt id, and the number of such calls is reported"
kind: "decision"
materials: ["Measured (Claude Code v2.1.333, 19 transcript files, 113 lines of responses): every line of a response led by its parent links to one line carrying a prompt id, and to one prompt id only; so did the lines of subagent transcripts, and those of a turn started by the notice of a finished background subagent", "Measured: the first line of a subagent's transcript carries the prompt id of the turn of the main session that started it", "Not measured: resumed, compacted or forked sessions"]
rejected: ["Leave the prompt id of such a call absent", "Take the prompt id of the nearest earlier user line in the file, without following the links"]
serves: ["REQ-8"]
title: "A call known only from the transcript gets the id of its prompt by following the transcript's parent links"
---
## Decision

A transcript does not put the prompt id on the lines of a response; it puts it on the lines of a user. Each line names its parent, and the lines of a response lead back, through the lines between, to the line that started the turn. That line's prompt id is the call's.

## Grounds

- REQ-8 asks that every call hold the id of its prompt, and ADR-8 that the ledger's record always carry it. With this, a call known only from the transcript holds it too, wherever the links are whole.
- The links were whole for every line measured. Where they are not, the call has no prompt id rather than a guessed one: the nearest earlier user line is not a record of which turn a call belongs to when turns interleave, as they do when a background subagent finishes.
- For such a call REQ-8 does not hold. It is counted and reported, so the gap is a figure and not a silence.
