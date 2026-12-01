---
id: "01a2318a-3c40-77c8-8dbf-9aa936c81202"
key: "REQ-10"
area: "link"
basis: ["Measured: the telemetry event of a commit carries the full hash; the transcript and the hook input carry seven characters, and nothing for a quiet commit"]
title: "A commit is linked as a pair of run and full hash, with the kind of evidence kept"
---
## Requirement

- A link to a commit is a pair: the run, and the full (40-character) hash.
- Each pair keeps the kind of evidence it rests on.
- A hash known only by a short prefix is paired only when the repository resolves it to one full hash.
