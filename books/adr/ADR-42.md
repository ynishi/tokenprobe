---
id: "01a23496-2ded-7279-b8e0-f7aa97e825ae"
key: "ADR-42"
chosen: "When something received cannot be turned into an observation, the ledger keeps a record of it: a digest, its size, why it could not be read, and when. The bytes themselves are kept only when the user turned that on"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-02", "Measured: the data received from the provider includes fields that identify the user"]
rejected: ["Always keep the bytes, so that they can be read again after the adapter is corrected", "Drop unreadable input without a record"]
serves: ["REQ-54", "REQ-62"]
title: "Input that cannot be read as a fact is recorded without its bytes, unless the user asks to keep them"
---
## Grounds

- What could not be read has to be reported, not dropped in silence: what could not be counted is reported apart from what was counted as zero (REQ-31).
- The raw input carries fields that identify the user. Files of a ledger are attached to reports and copied, and what is made of it is handed on (REQ-72); the default keeps identifying data out of them.
- The cost is that an event that could not be read is lost for good, because the provider does not send it again. Turning the option on is how a format change is investigated.
