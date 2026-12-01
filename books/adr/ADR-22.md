---
id: "01a2318a-3c83-75ea-8d4c-ec55a8f4cd13"
key: "ADR-22"
chosen: "When the commit is of kind amended, the hash of the same run's previous commit is the before and the hash in the event is the after; the chain of replacements is kept"
kind: "decision"
materials: ["Measured: the amend's event carries the new hash only; the transcript and the hook input say `amended`", "Measured (git 2.53.0): a reworded amend drops the trailer"]
serves: ["REQ-10", "REQ-14"]
title: "An amend is recorded as the fact that one commit replaced another"
---
## Grounds

Held as a fact, the replacement can be followed even where the trailer is gone.
