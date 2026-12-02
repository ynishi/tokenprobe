---
id: "01a235d6-6a1c-70e9-ae5c-c75f1656cb4f"
key: "ADR-50"
chosen: "`tokenprobe export --format json` writes one JSON Lines document: a header line that carries the document's version and states the tokens' conventions, one line per call that carries the call's values, each absent value with its reason, each result of pricing with its table, and the marks the call carries, and an end line with the number of calls; the ledger's path is not written"
kind: "decision"
materials: ["REQ-39: the ledger can be exported as JSON first", "Decision of the maintainer, 2026-12-02: the unit of export is the call"]
rejected: ["One JSON array holding every call", "Export the observations rather than the calls", "Export the totals of report", "Write the ledger's path in the header", "A flag `--json` on export, which would clash with the global `--json` that every command reads"]
serves: ["REQ-39", "REQ-27", "REQ-5", "REQ-4"]
title: "Export writes the calls as JSON lines, each with what it rests on"
---
## Grounds

- The call is what is counted (TERM-1); another tool needs the counted unit and what it rests on (REQ-27). The ledger is read as calls; its observations are files already, and are copied as they are.
- Totals are what report gives; an export hands over the counted unit so that another tool can total it.
- One line per call can be written as it is formed and read line by line; the end line tells a whole export from a cut one.
- An export is handed to other tools; the ledger's path can hold a user name and is left out.
