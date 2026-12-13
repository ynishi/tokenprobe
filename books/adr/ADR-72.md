---
id: "01a26b37-80e9-70de-8e84-09b877c0175c"
key: "ADR-72"
amends: ["ADR-61"]
chosen: "When the hook after a call finds that the worktree of a journal that had a position kept is gone, that the journal is turned off, or that the journal cannot be read, the call has no span in that journal, as when its position was lost (ADR-61): no entry is read as added from it, so a commit the output names is claimed as named and not added, and the journal holds no entry of the call when the spans of other calls are judged. A call's span in a journal is the entries read as added there and nothing else. The outcomes stay apart from one another in the sighting (ADR-68), and the number of journals of each outcome is counted and reported with the links, apart from journals read with no entry added"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-12: such a journal gives the call no span, as a lost position does, and the three are counted apart", "ADR-61: a journal whose position was lost, or that had none kept, cannot say what was added during the call, so it gives the call no span there", "ADR-68: whether a call has a span in a journal that had a position kept and is found gone, turned off or unreadable after the call was left to the rule that works out links", "ADR-61: not measured, a journal turned off, a position lost, and whether calls truly overlapped in time", "Reasoned, 2026-12-12: holding such a journal as a span of unknown content needs the time each span began, and an overlap judged by the clocks of two hook processes, for an outcome that says no more than a lost position does", "Measured (2026-12-13, Claude Code v2.1.346, the hooks `tokenprobe setup --print` gives, with `tokenprobe` built from 6fe376f, added for the measured process only; sessions without a person on Haiku in repositories made for measuring, with the user's own settings, CLAUDE.md, memory, MCP servers and plugins left out; 10 sessions): 38 journals were read and 0 gave no span, for every reason counted"]
rejected: ["Hold the journal as a span of unknown content, leaving unlinked the entries of calls that overlapped it in time after its position: a lost position, which says as little, gives no span (ADR-61), so the rarer outcome would be judged more strictly, and the time each span began would have to be kept and compared", "Give no span when the worktree is gone and a span of unknown content when the journal is off or unreadable: entries added before the worktree was removed are as unknown as those of a journal turned off", "Give no span and mark the links of overlapping calls: the overlap needs the same times, and the mark would be a new kind beside ADR-43's"]
serves: ["REQ-10", "REQ-11", "REQ-12", "REQ-31"]
title: "A call has no span in a journal that had a position kept and is found gone, turned off or unreadable after the call, as when the position was lost"
---
## Decision

ADR-61 is amended in which journals give a call no span: besides a journal whose position was lost or that had none kept, a journal that had a position kept and is found gone, turned off or unreadable after the call. One rule holds for every journal: only a journal read from its position, whose entry at the position held, gives the call a span, and the span is the entries read as added.

## Grounds

- None of the three can say what was added to the journal during the call, which is ADR-61's ground for a lost position.
- Kept apart in the sighting, the outcomes can be counted and reported, so what could not be read is seen apart from what was read and held nothing (REQ-31) rather than judged by a time no hook measured.
- The cost is that an entry the call held, unread, does not stop another call's record, as with a lost position.
