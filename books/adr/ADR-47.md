---
id: "01a235d6-6a1c-70e9-ae5c-c75cfd78fa8f"
key: "ADR-47"
chosen: "Every result of pricing — the computed cost of a call, a call left unpriced, and the computed cost of a total — carries a reference to the table it came from, made of the table's version, date and currency and the SHA-256 of the file it was read from, and every machine-readable output writes that reference with each such result"
kind: "decision"
materials: ["REQ-27: a figure and what it rests on are one type that cannot be taken apart"]
rejected: ["Name the table once in a machine-readable output, apart from the results", "Name the table by its version alone"]
serves: ["REQ-27", "REQ-6"]
title: "A computed cost names the table it came from"
---
## Grounds

A cost that carries its table cannot be separated from what it rests on, even when one line or one figure is taken out of an output (REQ-27). The digest tells two files with the same version name apart. The text for a person names the table once, beside the costs (REQ-27 leaves what a person's first screen shows to a separate choice).
