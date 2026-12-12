---
id: "01a2698a-36e7-74c8-8873-1c1404ac2168"
key: "ADR-67"
amends: ["ADR-35"]
chosen: "Milestones on the hosting service cut the work by outcome and are worked in order; every issue but an umbrella has one. The gate of a hand-over, before a push and in CI, refuses a commit that names no issue, an issue that is closed, has no milestone or is a pull request, and a document a commit names that is not approved or whose approval no longer holds; on a push to main it asks the same of the pushed commits, except that the issue is not read: by then the merge may have closed it. Naming a document is asked only of a change that implements one. The decisions the work hangs on enter the books before the work; the rest of a design enters once per milestone, after the implementation has passed. The maintainer approves a document, or an agent the maintainer put in charge of the plan does so in the maintainer's name and is recorded as having run it; the agent that implements a change never approves, and that last rule is kept by the record, not by the gate"
kind: "decision"
materials: ["whyshelf 0.5.0, tried on this repository 2026-12-12: `gate --since` passes with the three books and no trailer; it lists the documents the commits name; a trailer that shares its paragraph with another line is not read; a named document that was never approved passes `gate`, so approval is read from `status`", "Decision of the maintainer, 2026-12-12: the order of work to 0.1.0 is kept as milestones; documents are approved by the agent in charge of the plan; a design is not entered whole before the work"]
rejected: ["A trailer naming a document on every change, with a list of paths that need none", "Every part of a design entered in the books before the work starts", "Approval by the maintainer's own hand only", "The rule in CONTRIBUTING.md alone, with no gate", "The gate refusing an approval run by the author of the branch's commits"]
title: "The order of the work is in the milestones of the hosting service, a commit names an open issue that has one, and a document of the books is approved by the maintainer or by an agent put in charge of the plan"
---
## Decision

The order of the work is the milestones of the hosting service, worked in order. A milestone is an outcome, and an issue has one unless it is an umbrella, as PUBLIC_DEVELOPMENT.md describes it. What does not belong to the current plan is in a milestone of its own for later.

A commit names the issue it serves on a line of its own, and the issue must be open, have a milestone and not be a pull request. An umbrella has no milestone, so a commit that names it is refused. A commit that implements a document of the books names the document in a trailer, and the document and what it stands on, a document it replaces apart, must be approved with the approval holding. The gate checks this before a hand-over and in CI, and on a push to `main` it checks the pushed commits the same way, except that the issue is not read: by then the merge may have closed it.

A decision the work hangs on is written into the books before the work. The rest of a design is written once per milestone, after the implementation has passed.

A document is approved by the maintainer. An agent that the maintainer put in charge of the plan may approve in the maintainer's name, and records itself as the one who ran the command, when the document is what the issue and the decisions already made say. A document that changes or adds a requirement is handed to the maintainer. The agent that implements a change, and its helpers, do not approve.

It amends ADR-35 where that decision says how the work is ordered and checked; the merge by squash on a recorded local review, with no second approval and no book of tasks, stands.

## Grounds

- Where nobody has the next piece of work in mind, an agent does not go on. The order in the milestones is where it reads it.
- An approved document no longer holds after the thing it stands on is edited, so writing the whole of a design first would mean approving it again at every edit. Deciding what the work hangs on first and the rest after the implementation keeps the approvals few and what they pin close to what is built.
- A rule that no gate checks is kept as long as someone remembers it. The ones a machine can read from the commit, the issue and the approvals are checked.
- The rule that the agent which implements a change does not approve is left out of the gate on purpose. A commit has one author whoever made it, so the record cannot tell the one who implemented from the one who approved. It is kept by the record of who ran the approval and by the local review in the pull request body (ADR-35), where a reader can judge it.
- A change that implements no document names none. Requiring a trailer on every change would need a list of paths that need no document, a second place that decides the same thing as the gate does.
