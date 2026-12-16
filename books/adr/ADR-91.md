---
id: "01a27ff3-561f-7019-b456-5f646ac165b5"
key: "ADR-91"
amends: ["ADR-88"]
chosen: "A line of `outcomes --rules --sorted` names, in `outcome.links`, the commits counted as linked to the run of the call under the switch of estimates of the definition, each by the full hash `links` writes as the `commit` of a link, in the order of the hashes: `{\"kind\":\"linked\",\"commits\":[…]}`, never empty. A run with no counted link is `{\"kind\":\"no_link\"}` when the ledger holds a commit sighting of its session and `{\"kind\":\"not_observed\"}` when it holds none, as its part says (ADR-89); neither holds a list, so that a run of which nothing was observed and a run counted with no commit are told apart and neither reads as commits left out. A claim the definition does not count is not named: it is no link, and `links` lists it among the commits not linked. The state of each commit is not written beside it: the part of the run is the state of its commits when they share one, and `mixed` otherwise, and `outcomes` prints the state of each commit with what it rests on. A run linked to several commits has each of its calls under every one of them, its tokens not split (ADR-81); the header says so in a convention `links`, so that a reader that sums the lines of several commits knows a run is counted once for each. A line never names a commit for a run whose part says it has none, and never says `no_link` of a run with a counted link; the part, the commits and the totals of one output agree. The lines of `classes --sorted` are unchanged. The document `tokenprobe.sorted_entries` goes to version 2, which only adds members"
kind: "decision"
materials: ["Issue #125: a reader that wanted the spending of each commit had to run `links` and join the two documents by run", "ADR-88: the sorted entries are written from the value the totals are made from", "ADR-81: the cost of a run is never split among its commits; a run whose commits differ in state is `mixed`", "ADR-89: a run with no counted link is `no_link` or `not_observed`, decided once where the links are worked out", "ADR-11: one switch of estimates decides the links, the replacements and the evidence", "`domain::outcome`, main at 3664483: the part of a run was kept per run without its commits, an entry could reach no commit, and a run with no judged commit was given its part from a value that could also say it had a link", "`links` and `outcomes` name a commit by its full hash, `commit`, and where its replacements lead apart, `now`"]
rejected: ["Name also the commits whose claim the definition does not count, marked: a line would name a commit for a run whose part says it has no link, and the output would rebuild which links count", "Write each commit with its state: a reader summing the lines of yield commits would put the tokens of a mixed run under two states, the split ADR-81 refused, and the figure would disagree with the parts of `outcomes`", "Write `now`, where the replacements lead, as the commit: it is not the identity `links` names the link by", "An empty list or `null` for a run with no link: it does not say why, and an empty list reads as commits left out or counted as none", "The names of the parts of `links` (`with_link`, `without_link`) for the kinds: the entry is a line of `outcomes`, whose part already says `no_link`", "Split the tokens of a run among its commits on the line: no fact says which commit the tokens of a call went to (ADR-81)", "Keep version 1 and add the members: the issue asks that the version says the lines changed, and no release carried version 1"]
serves: ["REQ-13", "REQ-26", "REQ-11", "REQ-12", "REQ-27", "REQ-31", "REQ-33", "REQ-39"]
title: "A sorted entry of `outcomes` names the commits counted as linked to its run, or says that the run has none or was not observed, in agreement with its part"
---
## Decision

A sorted entry of `outcomes` says which commits the cost of its run is counted under,
as `links` names them, so that the lines of one commit are taken out of the one
document. It names nothing the account did not count, and splits nothing.

## Grounds

- The entry is what another tool is given; a join by run with `links` is a second
  place for what tokenprobe worked out (REQ-39).
- The commits named are those whose state gives the run its part, so the lines of
  a commit and the parts of `outcomes` rest on the same links (REQ-13, REQ-27).
- A line never names a commit for a run whose part says it has none, and never
  says `no_link` of a run with a counted link; the part, the commits and the
  totals of one output agree.
- A run of which nothing was observed and a run counted with no commit are told
  apart, and neither is an empty list (REQ-31).
- The state of a commit is left to `outcomes`: beside the commit it would invite a
  split of the cost of a mixed run (ADR-81, REQ-33); the header says how the lines
  of several commits add up.
- ADR-88 is amended in what a line holds: the outcome part of its run and the
  commits its run is linked to.
