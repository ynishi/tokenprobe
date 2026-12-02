---
id: "01a23769-d5a3-7158-afa1-2d2c2e2f7055"
key: "ADR-54"
chosen: "The trace id of an exported span is the first 16 bytes of the SHA-256 of the text `tokenprobe trace`, a line break and the session id, its span id the first 8 bytes of the SHA-256 of the text `tokenprobe span`, a line break and the request id, and an id that comes out all zero has its last byte set to 1"
kind: "decision"
materials: ["Trace definition of opentelemetry-proto (https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/main/opentelemetry/proto/trace/v1/trace.proto), read 2026-12-02: a trace id is 16 bytes, a span id 8 bytes, and an id of all zero bytes or of another length is invalid; the file of the main branch carries no version tag", "Decision of the maintainer, 2026-12-02: the trace id is made from the session id and the span id from the request id, each by SHA-256, with no random source"]
rejected: ["Random ids", "One trace for each call", "One trace for the whole ledger"]
serves: ["REQ-39"]
title: "Trace and span ids are derived from the session id and the request id"
---
## Grounds

Derived ids make the same ledger export the same ids, and put the calls of one session in one trace, with no random source in the export. An id of all zero bytes is invalid in OTLP; a digest that begins with that many zero bytes is not expected, but the rule keeps every exported id valid without a way for the export to fail.
