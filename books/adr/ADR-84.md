---
id: "01a27c08-e21e-77c1-b0f8-ebe166844786"
key: "ADR-84"
amends: ["ADR-82"]
chosen: "An unreadable record that names its session counts against a measure of that session and of the whole ledger; one whose session cannot be told counts against a measure of the whole ledger only, and is reported beside a measure of a session without withholding it. A last piece of a transcript file with no line break after it is not complete yet: it is skipped and counted apart, not recorded as unreadable, and a later import reads it whole. A transcript file that is gone between being listed and being read is skipped and counted apart. The checks of classification (the share unclassified, agreement of classification) and the versions of the rules are outside bounds version 1: measure takes no rules and gives no yield by kind, and a later version of the bounds that does names them"
kind: "decision"
materials: ["Review before 0.1.0, 2026-12-15: one unreadable record anywhere in the ledger withheld every measure for good, and a transcript still being written left one for its half-written last line", "Decision of the maintainer, 2026-12-15: the proposals of the review are taken"]
rejected: ["A fact that acknowledges an unreadable record so a later check passes over it: what could not be counted stays in the range it belongs to, and acknowledging it hides it", "Counting every unreadable record against every range: one bad input of one session withholds the measures of all others for good"]
serves: ["REQ-25", "REQ-28", "REQ-29", "REQ-31"]
title: "An unreadable record withholds a measure only of the range it belongs to, and the checks of classification are outside bounds version 1"
---
## Decision

What could not be read withholds only the measures it could have changed. Classification is not judged by bounds version 1 because `measure` gives no yield by kind.
