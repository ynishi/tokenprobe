---
id: "01a2318a-3c83-75ea-8d4c-ec443eaf0ef5"
key: "ADR-5"
chosen: "The request id. In a transcript, the pair (`message.id`, `requestId`)"
kind: "decision"
materials: ["Measured: short runs of a few calls each, all four kinds of tokens agree between the two paths"]
serves: ["REQ-2", "REQ-30"]
title: "Calls are deduplicated by request id; in a transcript, by the pair of message id and request id"
---
## Grounds

The `api_request` event carries no message id (that belongs to another event, emitted only when raw bodies are logged). The request id is what both paths share.
