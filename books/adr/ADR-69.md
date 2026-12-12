---
id: "01a26a73-0b87-72c2-bdb9-24858aa9b3d4"
key: "ADR-69"
amends: ["ADR-61"]
chosen: "The mark of a journal keeps, as its position, the number of its entries and its newest entry: its old value, its new value and whether it is an amend. The hook after the call reads the journal from that position, the entry kept first. When the journal no longer reaches the position, or the entry there differs from the one kept in any of the three, the position of that journal is lost"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-12: the position is compared on the entry whole, not on its commit alone", "ADR-61: a commit alone is not a position; measured, the newest commit at a mark appeared twice in the journal", "Reasoned, 2026-12-12: a reading that starts one entry late after an entry that moved HEAD to the commit it was on (`checkout -b`), or one entry early when such an entry is the one kept, passes a comparison of the commit; the early one then counts the kept entry as added. Compared whole, both are a lost position", "Reasoned, 2026-12-12: neither comparison tells a reading one entry off when two equal entries lie next to each other, as after two checkouts of one branch, nor a journal whose older entries expired so that an equal entry came to the position kept"]
rejected: ["Compare the commit only, as ADR-61 first said: a reading one entry off next to an entry whose old and new value are one commit passes, and an entry kept before the call is then taken as added", "Keep and compare the two newest entries: the mark doubles, the first entry of a journal needs a case of its own, and three equal entries next to each other still pass"]
serves: ["REQ-10", "REQ-11", "REQ-12"]
title: "The position kept in a journal of HEAD is the number of its entries and its newest entry whole, and a position whose entry is not that entry is lost"
---
## Decision

ADR-61 is amended in what a position is and when it is lost: the newest entry is kept and compared whole, not its commit alone. ADR-64's words do not change; the position it keeps for each journal is this position.

## Grounds

- An entry whose old and new value are one commit (`checkout -b`, a reset to the commit HEAD is on) is next to an entry with the same new value. A reading that starts one entry off there finds the commit it expects and does not see that it is off.
- Read one entry early, the entry kept before the call is counted as added during it. When the new value of an entry added is claimed as a commit made during the call, and another run made that commit, two runs claim it and it is not linked (ADR-61), so the error would remove a link that holds.
- Compared whole, such a reading is a lost position: the call has no span in that journal, which claims less, not more.
- What is still not told apart, two equal entries next to each other and an equal entry brought to the position by an expiry, is stated where the rule is defined.
- A journal that is on and no longer reaches the position, because its file is gone or empty or older entries expired, has lost the position too.
