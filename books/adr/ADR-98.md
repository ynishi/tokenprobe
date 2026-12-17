---
id: "01a2842f-7ab3-7c1d-a220-e5f09a5cabce"
key: "ADR-98"
amends: ["ADR-85"]
chosen: "A differing record is kept under its key and named from the digest of the fact received alone: not from the bytes of the record, which hold beside the fact the id it was received under, the time it was received, the adapter that received it, the id of the observation stored under its key and the fields that differ. The same fact received again, under another id or at another time, has the same name and finds the record that is there, which stays as it was first written; nothing is compared and nothing is refused. Everything else ADR-85 decided stands, and nothing ADR-97 decided changes: how a difference received again is counted when facts are taken in, and what a hook input that brings one comes to"
kind: "decision"
materials: ["Issue #139: ADR-85 says a differing record is named from the digest of its bytes, and the code names it from the bytes of the fact alone", "ADR-85: a differing record is named from the digest of its bytes, so the same difference received again is one file; the review it took found that a forked session imported again wrote a new differing record each time", "ADR-97: a hook input that brings a difference already set apart comes to differing again and the ledger keeps one file for that difference (ADR-85); the answer of the differing log follows from the name of the record, which is made from the fact received; ADR-85 is not amended", "The code of the ledger of files: the record of a key is named by the SHA-256 of the fact received, written without its id and its time of receipt; the record it writes holds the fact, the id, the time of receipt, the adapter, the id stored under the key and the fields that differ", "ADR-38: a file is named from the identity of the fact it holds, so a fact received again is not stored twice", "ADR-94: a differing record is named by the fact received, so a taken name is the same fact and nothing is compared; it quoted ADR-85 and the code and did not amend ADR-85"]
rejected: ["Name the record from the digest of all its bytes, as the words of ADR-85 say: the id and the time of receipt are among them, so the same fact received again would be a new record each time, the fault ADR-85 was taken to end", "Leave ADR-85 as it is because the code does what it meant, and ADR-94 and ADR-97 say what the name is made from: the decision that fixed the name would still say one thing and the ledger do another, and a later reader of ADR-85 could make the code follow its words", "Amend ADR-97 instead: ADR-97 decides how differences are compared, received and counted, and takes the name as given; the name is ADR-85's"]
serves: ["REQ-7", "REQ-34"]
title: "A differing record is named from the fact received alone, so the same fact received again is one record whatever its id and time of receipt"
---
## Decision

A differing record is named from the fact received, and from nothing else it holds.
The same fact received again is that record.

## Grounds

- ADR-85 was taken so that the same difference received again is one file. Its words,
  the digest of the record's bytes, would not give that: the record holds the id and
  the time of receipt, which differ each time the fact is received.
- The ledger names the record from the fact alone; this states what it does. No file
  of a ledger changes.
- What else the record holds is kept as first written, and is not part of its name.
- ADR-94 and ADR-97 already wrote that the name is made from the fact received: ADR-94 as
  why a taken name needs no comparison, ADR-97 as why the answer of the differing log is
  not a comparison. Both took ADR-85 as it was and left its words. This decision amends
  those words, so the three say one thing; it changes nothing ADR-94 or ADR-97 decides.
