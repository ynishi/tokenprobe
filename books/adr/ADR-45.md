---
id: "01a235d6-6a1c-70e9-ae5c-c75a4026f7d8"
key: "ADR-45"
chosen: "The price table is a file the user writes and passes with `--prices <FILE>` to each command that computes a cost; tokenprobe ships no prices and keeps no table in the ledger"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02: the user supplies the prices in a file; tokenprobe holds the table's shape, reading, checks and computation only", "Decision of the maintainer, 2026-12-02: the table is given as an argument only, with no environment variable"]
rejected: ["Keep tables in the ledger under prices/<version>.json, imported by a command", "A configuration file that names the table", "An environment variable that names the table", "Ship a table of prices with tokenprobe"]
serves: ["REQ-6", "REQ-17"]
title: "The price table is a file passed to each command that computes a cost, and tokenprobe ships no prices"
---
## Grounds

- A price table is a definition the user writes, not a fact received; keeping it out of the ledger keeps facts and definitions apart (REQ-17).
- An argument shows on the command line which table a figure came from; an environment variable or a configuration file would change figures without showing it.
- Prices change and belong to the provider; shipping them would make every release a price statement.
