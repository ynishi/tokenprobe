---
id: "01a281bb-417f-73d5-a71f-8a03f48e86bd"
key: "ADR-93"
amends: ["ADR-92"]
chosen: "Every JSON document of tokenprobe's own form that writes a time says in the document which form it is, in a member `conventions` whose member `time` is the sentence the header of `export` carries: a document of one object holds it among its own members, and a document of lines in its header. `label` (the time a label was made), `measure` and `outcomes` (the time of the judgement) gain it, as `links` and `correct` have it; `conventions` closes the members that say what the document was made under, after `kept` in `label` and after `github` in `measure` and `outcomes`. No time changes its text: the three already write RFC 3339 in UTC. No version is raised: `label` and `measure` stay at version 1 and `outcomes` at version 2. The Compatibility rule of the crate doc says a member may be added without raising `v` only when a reader that ignores members it does not know stays correct; it does not forbid this addition, since that condition holds, and this decision is that the condition is enough for a member that only states what already held and changes the meaning, the type and the text of no member the document had. A raise for added members, as the sorted entries had (ADR-91), is made for a reason of its own, and adding a member does not by itself raise `v`. `outcomes` stays at version 2 though no release carried version 2, by the same decision as the other two: nothing a reader reads changed. `export --format otel-genai` keeps the form OTLP gives it and states none"
kind: "decision"
materials: ["Issue #132: `label`, `measure` and `outcomes` wrote times as RFC 3339 moments in UTC and did not say so in the document, while `export`, the sorted entries, `links` and `correct` did; the issue asks that the version follow the Compatibility rule", "ADR-92: every time of a document of tokenprobe's own form is RFC 3339 in UTC, and the documents that changed state it", "ADR-92: its materials read ADR-91 as 'a version is raised when a document changes, even one no release carried'", "ADR-91: the sorted entries went to version 2, which only adds members, because the issue asked that the version say the lines changed and no release carried version 1", "ADR-90: the documents of calls state the form of their times in the header", "`label` and `measure` version 1, 0.1.0: their times are RFC 3339 in UTC", "Compatibility in the crate doc: a member may be added without raising `v` only when a reader that ignores members it does not know stays correct; a member's meaning or type changes only with `v` raised", "The crate doc on `made_by` of `links`: a reader that does not know a value reads the link as not drawn from a sighting and stays correct, so a value added later does not raise `v`", "The crate doc on the sorted entries: version 2 only adds members, so a reader of version 1 that ignores them stays correct; `v` is raised to mark that the lines changed"]
rejected: ["State the form only in the crate doc: a reader of a document has to know where the program's documentation is, and the other documents say it in the document", "Write the form beside each time, as an object of the time and its form or a member of its own: the type of the time changes, the version of every one of the three is raised, and the sentence is repeated for every time", "A member `time` at the top of the document: a second path for the same statement, and a member named `time` reads as a time", "Raise the version of the three, as the sorted entries were raised for added members: the Compatibility rule does not forbid the addition without a raise, since a reader that ignores the member stays correct, and `made_by` of `links` is added to without a raise by the same test; the member states what already held and changes no member, so a raise would tell a reader that something it reads changed when nothing did, and would make a reader that checks `v` refuse a `label` or `measure` of 0.1.0's form that it reads correctly", "Raise only `outcomes`, whose version 2 no release carried: the reason not to raise is what the change is, not which versions were released, and one change would raise one document and not the other two", "State it only in the documents an issue touches: that is how three documents were left without it"]
serves: ["REQ-39", "REQ-27", "REQ-20", "REQ-22"]
title: "Every JSON document of tokenprobe's own form that writes a time states its form in `conventions.time`, `label`, `measure` and `outcomes` included, and no version is raised for it"
---
## Decision

Each document of tokenprobe's own JSON form that writes a time says which form it
is, in one place and with one sentence, `conventions.time`, so that a reader finds
it in the document whatever command printed it. A member added only to state what
already held does not raise the version.

## Grounds

- A reader given one document reads its times without the program's documentation
  (REQ-39, REQ-27).
- The time of a judgement (REQ-20) and the time a label was made (REQ-22) are read
  as the other times are.
- One path in every document: a reader that knows `conventions.time` in `export`
  knows it everywhere.
- No raise. The Compatibility rule of the crate doc says a member may be added
  without raising `v` only when a reader that ignores members it does not know stays
  correct. The rule does not forbid this addition, because the condition holds: a
  reader of the earlier version that ignores `conventions` reads every other member,
  its meaning, type and text, as before. This decision is that the condition is
  enough for a member that only states what already held. The crate doc already
  applies the same test to `made_by` of `links`, to which a value is added without a
  raise.
- The precedents disagreed: ADR-91 raised a version for added members only, ADR-92's
  materials restated that as "a version is raised when a document changes, even one
  no release carried", and the crate doc records of the sorted entries that `v` was
  raised to mark that the lines changed. This decision settles it: an added member
  that only states what already held, and changes the meaning, type and text of no
  existing member, does not raise `v`. ADR-91's raise stands as decided: its issue
  asked that the version mark that the lines changed.
- `outcomes` stays at version 2 though version 2 is unreleased: one decision for
  the three documents,
  the issue defers to the Compatibility rule, and a raise would say that something a
  reader reads changed when nothing did.
- ADR-92 is amended in that its statement of the form is not only for the documents
  whose times changed.
