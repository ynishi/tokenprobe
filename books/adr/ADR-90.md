---
id: "01a27fea-603d-7023-9801-4e27576d8ff2"
key: "ADR-90"
amends: ["ADR-50"]
chosen: "`export --format json` writes the time of a call (`occurred_at`) as RFC 3339 in UTC, `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, the fraction of up to nine digits written only when there is one: the same text as the sorted entries write for the same call. The header states the form in `conventions.time`, the sentence the sorted entries' header carries. No count of nanoseconds is written beside it: the text holds every nanosecond the ledger holds. The document `tokenprobe.calls` is version 2, because the meaning of `occurred_at` changed and a reader of version 1 would read a string of either form without an error. `export --format otel-genai` is not changed: an exported span starts and ends at the call's time (ADR-53), and that time is given as nanoseconds since the Unix epoch, as the OTLP trace definition has it"
kind: "decision"
materials: ["Issue #123: two documents of one ledger wrote the same moment in two forms, and a reader of the export had to know the unit", "ADR-88: the sorted entries write the time RFC 3339 in UTC and state the form in their header", "ADR-53: an exported span starts and ends at the call's time", "The OTLP trace definition (opentelemetry-proto, trace.proto): the start and end times of a span are given as nanoseconds since the Unix epoch", "`infra::rfc3339::time_text`, 0.1.0: the whole seconds and a fraction of up to nine digits, so two different times are two different texts", "`ExportCall::of`, 0.1.0: the nanoseconds as a string so that a reader whose numbers are floats loses none", "Compatibility in the crate doc: a member's meaning changes only with `v` raised"]
rejected: ["Keep the count of nanoseconds beside the moment: the text loses none of it, and two members of one fact must be kept equal", "Keep `occurred_at` as nanoseconds and add a member for the moment without raising `v`: the same call would still have two texts for its time in the two documents", "Make the value an object of both forms: the pair would no longer have the form of the other values, nor of the sorted entries", "Raise the version of the sorted entries too: nothing of them changes", "Write the spans of `otel-genai` with RFC 3339 times: the OTLP trace definition gives the time of a span as nanoseconds since the Unix epoch"]
serves: ["REQ-39", "REQ-27"]
title: "The time of a call in an export is RFC 3339 in UTC, the text the sorted entries write, and the export header states it"
---
## Decision

The documents that write a call in the JSON form of this project, `tokenprobe.calls` and `tokenprobe.sorted_entries`, write the time of a call in one form, RFC 3339 in UTC, and each says in its header which form it is. The spans of `export --format otel-genai` start and end at the call's time (ADR-53) and keep the form the OTLP trace definition gives it, nanoseconds since the Unix epoch.

## Grounds

- A reader of JSON reads a moment without knowing a unit (REQ-39, REQ-27).
- The two documents write the same text for the same call, so they cannot disagree.
- Nothing is lost: the fraction keeps the nanoseconds, and the form covers every time the ledger holds, the times before 1970 included. A reader that needs the count takes the seconds since the epoch times 10^9 and adds the fraction padded to nine digits.
- ADR-50 is amended in that the header states the convention of the time beside that of the tokens, and in that the document is version 2.
- The text is a moment and not a key to sort by: two times whose fractions have different lengths do not sort as text.
