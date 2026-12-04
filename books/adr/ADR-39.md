---
id: "01a23452-7e2f-776b-96ed-8bbe234c5ad7"
key: "ADR-39"
amends: ["ADR-38"]
kind: "open"
materials: ["Decision of the maintainer, 2026-12-04: the design of links adds two kinds of fact (the mark kept before a tool call, and the commit sighting), each kind in a directory of its own, and one kind of record (a correction of a link)"]
needs: "The time to read the files of a ledger many times larger than the one measured (2,108 observations), including calls observed by both paths; and a statement of which changes of shape still came up while the stages were built"
title: "Whether reading the fact files is fast enough, and when the shape of the facts counts as settled for a database"
when: "Intake, ledger and reconciliation"
---
## What there is

One file per fact means the number of files grows with the number of calls.

## Measured

On 2026-12-02, on one long session of this project's own work, with several compactions, read through the transcript path only:

- The session was 73 transcript files, 107,008,028 bytes, 18,501 lines.
- Importing them took 4.78 seconds and stored 2,108 observations, one file each and one for each call, 2,557,013 bytes in all. Importing them again took 4.66 seconds and stored none.
- The report and the reconciliation each took about 0.05 seconds, and an export in each of its two forms about 0.05 to 0.06 seconds.

At this size each command that reads the whole ledger took about 0.05 seconds. No call of this session was observed by both paths, which would give it two files (ADR-40).

## The shape

The form of the stored fact file (version 1) is the one first written, and it did not change during the first stage. What changed is how a call and a run are put together from the facts: a run came to hold its session (TERM-3).
