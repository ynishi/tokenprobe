---
id: "01a28147-122c-7028-9e13-9990b9746357"
key: "ADR-92"
amends: ["ADR-90", "ADR-89"]
chosen: "Every time a JSON document of tokenprobe's own form writes is a moment in RFC 3339 in UTC, `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, the fraction of up to nine digits written only when there is one, the text the export writes for the time of a call. `links` writes so the time an unidentified sighting was seen (`seen_at`) and the time a correction was made (`made_at`), and `correct` the time of the correction it kept, which is the correction `links` writes. Neither keeps a count of nanoseconds beside it: the text holds every nanosecond the ledger holds, and two sightings seen a nanosecond apart keep two texts. Both documents state the form in `conventions.time`, the sentence of the export header. `links` goes to version 3 and `correct` to version 2, because the meaning of a member changed and a reader of the earlier version would read a string of either form without an error. Neither time can be absent: the ledger holds each as a time, and a file that does not is damaged and is not counted. The text of `links` writes the same moment for an unidentified sighting; the text of `correct` does not change. `export --format otel-genai` and the ledger's own files keep their counts"
kind: "decision"
materials: ["Issue #128: `links --json` wrote two times as counts of nanoseconds while the export and the sorted entries wrote moments", "ADR-90: the time of a call in the export and the sorted entries is RFC 3339 in UTC, and each document states it", "ADR-89: `links` is version 2", "ADR-78: a correction holds the time it was made", "ADR-91: a version is raised when a document changes, even one no release carried", "`CorrectionOutput`, 0.1.0: one correction is written the same in `correct` and in `links`", "`infra::rfc3339::time_text`, 0.1.0: two different times are two different texts", "Compatibility in the crate doc: a member's meaning changes only with `v` raised"]
rejected: ["Keep the counts beside the moments: the text loses none of them, and two members of one fact must be kept equal", "Write the two times as pairs of a value and a reason of absence: neither can be absent, and the pair would differ in shape from every other time that cannot be absent", "Keep `links` at version 2 because no release carried version 2: a reader of version 2 would read a count and a moment as strings without an error", "Give `correct` a correction of its own written as a count: one correction would have two texts for its time", "Add the moments as new members without raising `v`: one fact in two forms", "Change the ledger's files: they are the storage format, versioned by `ledger.json`, and are not documents a reader is given"]
serves: ["REQ-56", "REQ-48"]
title: "Every time in a JSON document of tokenprobe's own form is RFC 3339 in UTC, `links` and `correct` included, and the documents that changed state it"
---
## Decision

The documents of tokenprobe's own JSON form write every time in one form, RFC 3339
in UTC, and the documents that change for it, `links` and `correct`, say in
`conventions.time` which form it is. The spans of `export --format otel-genai` and
the ledger's own files keep the count of nanoseconds, the forms OTLP and the store
give it.

## Grounds

- A reader of JSON reads a moment without knowing a unit (REQ-39, REQ-27).
- One correction is written in two documents, and both now write the same text for
  it.
- Nothing is lost: the fraction keeps the nanoseconds, so an unidentified sighting,
  which is named by its run and the time it was seen, is still told apart from
  another.
- ADR-90 is amended in that its rule is not only for the time of a call. ADR-89 is
  amended in that `links` is version 3.
- The text is a moment and not a key to sort by: two times whose fractions differ in
  length do not sort as text.
