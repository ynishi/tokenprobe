---
id: "01a23769-d5a3-7158-afa1-2d2bfde820b8"
key: "ADR-53"
chosen: "An exported span starts and ends at the time the call happened, and a call with no time is not exported as a span but counted, the count written on every exported line and, when it is not 0, once on the standard error of the command"
kind: "decision"
materials: ["Trace definition of opentelemetry-proto (https://raw.githubusercontent.com/open-telemetry/opentelemetry-proto/main/opentelemetry/proto/trace/v1/trace.proto), read 2026-12-02: the start and end times are 'semantically required and it is expected that end_time >= start_time'; nothing is said of a time of 0; the file of the main branch carries no version tag", "REQ-4: a value that could not be counted is absent, not 0", "Decision of the maintainer, 2026-12-02: a call with no time is not made a span, and the number left out is told"]
rejected: ["Write 0 as the time of a call with no time", "Invent a duration", "Leave out the calls with no time without saying how many", "Refuse to export when a call has no time"]
serves: ["REQ-39", "REQ-4", "REQ-31"]
title: "An exported span has the call's time, and a call with no time is counted, not exported"
---
## Grounds

- The ledger knows when a call happened and not how long it took, so a span that starts and ends at that time says so instead of inventing a duration. A time of 0 would be read as a real moment (REQ-4).
- A call left out is counted and the count is said, so what was not exported is a figure and not a silence (REQ-31); the JSON export (ADR-50) carries every call.
- Which path gives a call's time when the two paths differ is open (ADR-51); the span takes the time the call carries.
- A time before 1970 is present but cannot be the time of a span; it stops the export with an error naming the call, as a count that does not fit does, and is not counted with the calls that have no time, which would show a present value as absent (REQ-4).
