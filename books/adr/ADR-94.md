---
id: "01a28242-eca3-749c-a2b1-346ca7f2687a"
key: "ADR-94"
amends: ["ADR-27"]
chosen: "When another command kept a label after the same label of its session first (or a correction after the same correction of its commit), one that says the same is that one already kept and nothing is written; one that says otherwise is refused, to be given again after it. What it says is compared, never its time. The result of keeping a label or a correction is one of two: it was kept new, or it was already kept; with it comes the record as it is kept, which for one already kept is the first, with its own key and time"
kind: "decision"
materials: ["Issue #138: `label` and `correct` each had an enum of the same two results, and their outputs wrote `new` and `already` by hand, one comparing the word and one keeping a flag beside it", "ADR-78: when another command recorded a correction after the same one first, a correction that says the same is that correction already kept, and one that says otherwise is refused, to be made again after it; read so, the first correction under a name is the one kept. The time is used for neither order, name nor comparison; ADR-71 says the same of sightings and marks. This decision changes nothing in ADR-78 and extends its rule to labels", "ADR-27: a session's labels are one chain, the last of which holds; the rule for two labels at once was stated only in the code and the crate doc (`Labels are kept as corrections are`)", "ADR-38: a file is named from the identity of the fact it holds, so a fact received again is not stored twice", "The code docs of the stores (`app/ports.rs`, `CorrectionStore` and `LabelStore`): a store never compares; the use case does, with `against`", "ADR-85: a differing record is named from the digest of its bytes, so the same difference received again is one file; the code names it by the digest of the fact received (`DifferingLog::record`), so a taken name is the same fact and nothing is compared"]
rejected: ["Refuse a label or a correction given at once after the same one whatever it says: the command that asked for what is already kept would fail for what was done", "Leave the rule for labels to the code and the crate doc: the promise the crate doc makes would rest on no approved decision", "Let `label` and `correct` each tell in words of its own what keeping came to: one rule would be told two ways", "Give the record of a differing observation the same result: it is named by the fact received, so a taken name is the same fact, nothing is compared or refused, and what it comes to is counted with the facts received the same, which is a result of three, not of two"]
serves: ["REQ-48", "REQ-50", "REQ-56"]
title: "A label or a correction given at once after the same one is already kept when it says the same and refused when it says otherwise, and keeping either is new or already"
---
## Decision

A label given at once after the same label of its session is kept by the rule ADR-78
gives a correction: one that says the same is that label already kept, and one that says
otherwise is refused. Keeping a label or a correction comes to one of two results, new or
already, with the record as it is kept.

## Grounds

- ADR-78 states the rule for a correction and is not changed by this. Labels have
  followed it since they came (the crate doc: "Labels are kept as corrections are"), but
  no approved decision states it for them. This extends ADR-78's rule to labels, and
  amends ADR-27 in that a label given at once after the same one is already kept when its
  text is the same and refused when it is another.
- A command is told the same thing in both cases: exit 0, the record as kept, `new` or
  `already`. Nothing is counted.
- A differing record is named by the fact received, so a taken name is the same fact:
  nothing is compared and nothing refused, and its result goes into the counts of facts
  received; it stays apart.
