---
id: "01a2344f-95d6-7105-94c7-a068ef4769a5"
key: "ADR-38"
chosen: "Each fact received is one JSON file under one local directory, written once and never rewritten. A file is named from the identity of the fact it holds, so a fact received again is not stored twice. Storage sits behind a port of `app`, implemented in `infra`; files are the first implementation. What is worked out from the facts (classifications, judgements, any index or cache) can be rebuilt from them, and a rebuild replaces the old result only when the whole of it succeeded. Until the shape of the facts has settled, no database is the store of record; a database may hold a cache rebuilt from the files"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02: the shape of the facts is still moving, and it is carried into a database once it has settled", "The provider deletes transcripts after about 30 days by default", "Measured: two subagents ran overlapping for about 18 seconds"]
rejected: ["One SQLite file as the store of record", "One large JSON file holding every fact", "Keep nothing and read the sources again on every run", "A database server"]
replaces: ["ADR-18"]
serves: ["REQ-7", "REQ-14", "REQ-17", "REQ-34", "REQ-35"]
title: "The ledger's facts are kept as files, one JSON document per fact, and a database comes only once their shape has settled"
---
## Grounds

- The shape of the ledger's own facts is not settled and will change while intake, links and outcomes are built (ADR-20). In a database they would sit in one JSON column, and each change of shape would need an index on a field inside it and a migration. With files, only the code that reads them changes.
- A fact does not change once received, so writing is adding a file. Several sessions and subagents write at once; because each fact has a file of its own, named from the fact, writers of facts need no lock between them.
- A correction is a new fact that names the one it corrects, so correcting never rewrites a file (REQ-14).
- A damaged file costs one fact, not the store.
- Facts and what is worked out from them are apart (REQ-17). Keeping only the facts as the record makes everything else rebuildable.

Because storage is behind a port, a database as the main store changes the implementation of that port, not the use cases. A server for several users is a separate product (`tokenprobe-server`) and is decided on its own.

Whether reading the files is fast enough, and when the shape counts as settled, is left open in ADR-39.
