---
id: "01a23452-7e2f-776b-96ed-8bbe234c5ad7"
key: "ADR-39"
amends: ["ADR-38"]
chosen: "The first release keeps one file per fact. The limit is the size of ledger at which a command that reads the calls, with the files cached, no longer answers in about 2 seconds; the time grows in step with the files. The facts move to a database when a ledger people hold passes the limit. The shape of the facts counts as settled for that move: the form of the fact file (version 1) did not change while the stages were built"
kind: "decision"
materials: ["Measured (2026-12-15, release build, synthetic sessions with a main run and one subagent, every call observed by both paths; each command timed several times right after the ledger was written, so with its files cached; median): `report`, `reconcile` and `links` on ledgers of growing size, up to the largest measured, stayed quick, and their time grew in step with the number of files", "Measured (same run): importing the transcripts, one file per call, and receiving the events took far longer than reading, each file written being synced to the disk", "Measured (same run): the reconciliation found every call agreeing on both paths", "Not measured: reading with a cold cache, a ledger holding marks, sightings, corrections or labels, and `report` over a range (ADR-57)", "Measured (2026-12-02, earlier): one long session of this project's own work; the largest size measured on 2026-12-15 holds many such sessions", "Decision of the maintainer, 2026-12-04: the design of links adds two kinds of fact (the mark kept before a tool call, and the commit sighting), each kind in a directory of its own, and one kind of record (a correction of a link)", "Decision of the maintainer, 2026-12-20: values measured on the maintainer's machine are not written in the public repository; what was checked and what was found are"]
rejected: ["A database before the first release: one long session of this project's own work is a small part of the limit, so reading is quick at the sizes measured, and a database would add a store and its migration for no measured need", "No stated limit: the time grows with the number of files, so a user must know by what measure a ledger counts as past the limit", "Write the size as a number: it follows from values measured on the maintainer's machine, and the public repository holds no measured figures (the maintainer's decision of 2026-12-20)"]
title: "One file per fact for the first release, with the size at which a command stops answering in about 2 seconds kept as its limit"
when: "Intake, ledger and reconciliation"
---
## Decision

The first release keeps one file per fact. The limit is the size of ledger at which a command that reads the calls, with the files cached, no longer answers in about 2 seconds. The time grows in step with the files.

## Grounds

- Reading grows in step with the number of files. No break was seen up to the largest size.
- The size of the limit follows from values measured on the maintainer's machine, and the public repository holds no measured figures (the maintainer's decision of 2026-12-20), so no number is written.
- Writing a file costs far more than reading it, because each file is synced to the disk before it counts as stored. That bounds an import of many sessions at once, not the work of a session as it happens.
- What was not measured is named in the materials: a cold cache, the link facts that `links` also reads, and a range.
- The form of the fact file (version 1) did not change through the stages. What changed is how a call and a run are put together from the facts (a run came to hold its session, TERM-3), a record of an input that could not be read was added, links, corrections and labels came as new kinds each in a directory of its own, and a subagent's type came as an attribute. None of them changed a stored fact, so the shape counts as settled for a database.
- The decision is looked at again when a ledger people hold passes the limit.
