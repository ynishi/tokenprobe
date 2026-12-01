---
id: "01a2318a-3c83-75ea-8d4c-ec51f92b8df6"
key: "ADR-18"
chosen: "One SQLite file. Nothing is stored twice. A re-import or a re-run of rules replaces the old result only when the whole of it succeeded"
kind: "decision"
materials: ["The provider deletes transcripts after about 30 days by default"]
rejected: ["Keep nothing and read the sources again on every run", "Several databases or a server"]
serves: ["REQ-7", "REQ-34", "REQ-35"]
title: "Storage is one local SQLite file, and a rebuild replaces it only when all of it succeeded"
---
## Grounds

Without a ledger the history goes when the provider deletes its records. The setup stays light so that running it is nobody's burden.
