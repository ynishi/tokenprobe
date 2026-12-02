---
id: "01a234a5-8609-7316-9b8e-1da44b22b9ba"
key: "ADR-44"
amends: ["ADR-8"]
kind: "open"
needs: "A measurement of whether the prompt id on a transcript's user lines can be tied to the calls that follow, in a subagent's transcript and when the notice of a finished background subagent arrives as a prompt of its own"
serves: ["REQ-8"]
title: "How a call known only from the transcript gets the id of its prompt"
when: "Intake, ledger and reconciliation"
---
## What there is

REQ-8 asks that every call hold the id of its prompt. An event carries it. In a transcript the prompt id is on the user lines only; the lines of a response do not carry it.

Until this is decided, REQ-8 and ADR-8 do not hold for a call known only from the transcript: it holds its session and its run and no prompt id; the number of such calls is reported. A call that has an event is not affected. The gap shows when a past transcript is imported for a time when no events were received.
