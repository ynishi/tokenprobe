---
id: "01a27c08-e21e-77c1-b0f8-ebe22b5ff441"
key: "ADR-85"
amends: ["ADR-38", "ADR-42"]
chosen: "A ledger is a directory holding `ledger.json`, which names the version of its format, written by the first command that writes to it (import, listen, hook). A command that only reads lays out nothing, refuses a ledger of a newer version than its own, and refuses a directory without `ledger.json`. The marker is written before the directories are laid out, so a directory left half made is never read as a ledger without one. A differing record is named from the digest of its bytes, so the same difference received again is one file. A correction or a label that cannot be read costs itself and those that follow it in its chain, which are counted with it. A file of the ledger that cannot be read costs the fact it held: it is counted and reported beside the figures as an unreadable input is, and the read goes on. Files a system leaves in a directory (`.DS_Store`, names beginning with `._`, `Thumbs.db`) are passed over. The bytes of an unreadable input are never kept"
kind: "decision"
materials: ["Review before 0.1.0, 2026-12-15: any directory was read as an empty ledger, read commands laid out directories in it, a later format was not refused, a forked session imported again wrote a new differing record each time, and one damaged or system file stopped every read", "Decision of the maintainer, 2026-12-15: the proposals of the review are taken"]
rejected: ["Reading a directory without `ledger.json` as a ledger when it holds the layout: any directory that happens to hold it would be read, and the version could not be told", "Stopping every read at a damaged file: one file left by a crash or an editor stops the whole ledger until someone removes it", "Building the option to keep an unreadable input's bytes: it was never built, and the raw input carries fields that identify the user"]
serves: ["REQ-7", "REQ-14", "REQ-17", "REQ-31", "REQ-34", "REQ-35"]
title: "A ledger is marked with its format, a damaged file costs the fact it held, and the bytes of an unreadable input are not kept"
---
## Decision

The format a ledger is written in is stated once, at its root, so a later version is refused instead of read short. What cannot be read costs what it held and is counted, as ADR-38 meant.
