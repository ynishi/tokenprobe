---
id: "01a23452-7e2f-776b-96ed-8bbe234c5ad7"
key: "ADR-39"
amends: ["ADR-38"]
chosen: "The first release keeps one file per fact. A command that reads the calls is quick while it answers in about 2 seconds; with the files cached by the system, that holds up to about 100,000 fact files (50,000 calls observed by both paths), the largest size measured, and the time grows in step with the files, about 19 microseconds each, beyond it. That size is the stated limit. The facts move to a database when ledgers people hold pass it. The shape of the facts counts as settled for that move: the form of the fact file (version 1) did not change while the stages were built"
kind: "decision"
materials: ["Measured (2026-12-15, release build, synthetic sessions of 100 calls, 80 in the main run and 20 in one subagent, every call observed by both paths; each command timed 3 times right after the ledger was written, so with its files cached; median): 2,000 calls (4,000 files, 2.8 MB): report 0.077 s, reconcile 0.071 s, links 0.072 s; 10,000 calls (20,000 files, 13.8 MB): 0.376 s, 0.361 s, 0.368 s; 50,000 calls (100,000 files, 69.2 MB): 1.893 s, 1.851 s, 1.876 s", "Measured (same run): importing the transcripts, one file per call, took 36.2 s, 42.0 s and 221.0 s, and receiving the events 12.9 s, 40.7 s and 216.7 s; at 10,000 and 50,000 calls about 4 ms for each file written, each synced to the disk", "Measured (same run): the reconciliation found every call agreeing on both paths", "Not measured: reading with a cold cache, a ledger holding marks, sightings, corrections or labels, and `report` over a range (ADR-57)", "Measured (2026-12-02, earlier): one long session of this project's own work gave 2,108 observations; 50,000 calls is about 24 such sessions", "Decision of the maintainer, 2026-12-04: the design of links adds two kinds of fact (the mark kept before a tool call, and the commit sighting), each kind in a directory of its own, and one kind of record (a correction of a link)"]
rejected: ["A database before the first release: one long session of this project's own work is about a twenty-fourth of the limit, so reading is quick at the sizes measured, and a database would add a store and its migration for no measured need", "No stated limit: the time grows with the number of files, so a user must know at which size a command stops being quick"]
title: "One file per fact for the first release, with the size up to which reading it stays quick stated as a limit"
when: "Intake, ledger and reconciliation"
---
## Decision

The first release keeps one file per fact. A command that reads the calls counts as quick while it answers in about 2 seconds. The limit stated in the crate docs is about 50,000 calls observed by both paths (100,000 files), the largest size measured, at which `report`, `reconcile` and `links` each took about 1.9 seconds with the files cached.

## Grounds

- Reading grows in step with the number of files: about 19 microseconds a file, from 0.07 seconds at 4,000 files to 1.9 seconds at 100,000. No break was seen up to the largest size.
- Writing costs about 4 milliseconds a file at 10,000 calls and above, because each file is synced to the disk before it counts as stored. That bounds an import of many sessions at once, not the work of a session as it happens.
- What was not measured is named in the materials: a cold cache, the link facts that `links` also reads, and a range.
- The form of the fact file (version 1) did not change through the stages. What changed is how a call and a run are put together from the facts (a run came to hold its session, TERM-3), a record of an input that could not be read was added, links, corrections and labels came as new kinds each in a directory of its own, and a subagent's type came as an attribute. None of them changed a stored fact, so the shape counts as settled for a database.
- The decision is looked at again when a ledger people hold passes the limit.
