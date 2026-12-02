---
id: "01a23496-2d3b-73e5-8bf2-9692fad136b9"
key: "ADR-41"
chosen: "A call's tokens are the event observation's when there is one, and the transcript observation's when there is not; the two are never added. When both are there and differ, the event's values are used, and the call, and every total that includes it, carries in what it rests on (REQ-27) that the paths disagree; reconciliation reports the difference. Several transcript observations for one request id are a difference that reconciliation reports; when there is no event for that call and their tokens, or the split of their cache writes, differ, none of them is chosen: the call's tokens are absent, and it is reported among the calls that could not be counted"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02", "ADR-4: the provider's events are the main path", "Review of the design of the first stage, 2026-12-02: the case of several transcript observations and no event"]
rejected: ["Leave a call whose paths disagree out of the totals", "Use the larger value"]
serves: ["REQ-2", "REQ-4", "REQ-27", "REQ-30", "REQ-31"]
title: "When the observations of a call disagree, the event's values are used and the call is marked"
---
## Grounds

- A total has to be one number, and it has to say what it rests on (REQ-27). Using the main path and marking the call does both; leaving the call out would make every total incomplete as soon as one call disagreed.
- The mark is what keeps the figure from being read as more certain than it is. Whether figures with such marks are offered for decisions is the business of the measures of the measurement (REQ-28), not of this rule.
- Among several transcript observations of one request id whose tokens differ, nothing says which to take, and adding them could count one call twice. When they are equal there is nothing to choose. A value that could not be counted is absent, not 0 (REQ-4). This is not the rejected option: that one drops a call whose two paths disagree, where the main path still gives a value. No such call has been seen in the runs measured; the rule is looked at again when ADR-30 is decided.
