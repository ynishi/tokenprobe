---
id: "01a2842f-7ab7-7de3-b47a-b188abfe44c8"
key: "ADR-99"
amends: ["ADR-96"]
chosen: "Whether estimates count is one switch (ADR-11, ADR-81): the links, the replacements followed, the share, the parts and the evidence of outcomes are counted under it, and it is one value of the core. Every document that says it writes it with the words of the definition file: the member `estimates`, `excluded` when only a record counts and `counted` when an estimate counts too. `links` writes it so in place of `evidence`, at the same place in the document: the member `evidence` is renamed `estimates`, its value `records_only` is `excluded` and its value `with_estimates` is `counted`. `links` goes to version 5, because a member of version 4 is renamed and a reader that ignores what it does not know would lose the switch without an error. This decision changes nothing else those documents write. The text of each command keeps its own labels, `evidence: records only` in the text of `links` included"
kind: "decision"
materials: ["Issue #139: whether estimates count was written `evidence: records_only | with_estimates` in `links` and `estimates: excluded | counted` in `outcomes`, the sorted entries, `measure` and the definition file", "ADR-96: it named the two sets of words and did not decide them; it rejected changing the words of `outcomes` because they are the words of the definition file, an input, and changing them is a decision of its own", "ADR-81: `estimates` is the one switch of ADR-11: the links, the replacements followed and the evidence of outcomes are all counted under it", "ADR-11: a template uses records only, unless the definition turns estimates on", "The core holds the switch as one enum of two variants; `links` named it by one function and every other document by another, each mapping the same two variants", "Issue #134: `outcomes`, `measure` and the sorted entries hold the switch as the core's value and write it by the name of the definition file, through one type of the output", "The crate doc of `links` already read one as the other: `excluded` is `links` without `--estimates`", "In `links` the member `evidence` of the document shared its name with the member `evidence` of each link and claim, which is a kind of evidence and not the switch", "ADR-92 and ADR-93: a raise follows what changed, not which versions were released; ADR-96 raised `links` to version 4 for the same reason"]
rejected: ["Write `evidence: records_only | with_estimates` everywhere: the definition file, which users write, would change its words for a rename, and three documents would change where one does", "Keep the two sets of words and say in each document which word of the other means the same: one value would keep two names, and a reader joining `links` with `outcomes` would still map them", "Keep `links` at version 4 because no release carried version 4: a reader of version 4 would lose the switch without an error (ADR-92)", "Change the text of `links` too: the text is for a person, and its labels are its own (ADR-96)"]
serves: ["REQ-27", "REQ-39"]
title: "Whether estimates count is written `estimates: excluded | counted` in every document, `links` included, and `links` is version 5"
---
## Decision

Whether estimates count is one value, and every document writes it with one set of
words, those of the definition file: `estimates`, `excluded` or `counted`. `links`
renames its member `evidence` to `estimates`, with those values, and is version 5.
Nothing else is renamed.

## Grounds

- Under one ledger, one range and one switch, the `links` that wrote `records_only`
  is the `links` that `outcomes` reads under `excluded`, and `with_estimates` is
  `counted`: the same value of the core under two names. One value is one word
  (REQ-39, REQ-27).
- The definition file is an input; its words stay, and the documents take them.
  `outcomes`, the sorted entries and `measure` already do.
- `links` changes one member and two values, so its version is raised; the reader of
  version 4 is told by `v`.
- ADR-96 is amended in that `links` is version 5, not version 4, and in that the switch of
  estimates, which it left open, is decided.
