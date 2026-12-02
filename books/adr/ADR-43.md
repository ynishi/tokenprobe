---
id: "01a234a5-85dc-730c-ba31-e0ed5f0b4bcf"
key: "ADR-43"
amends: ["ADR-38", "ADR-40"]
kind: "open"
needs: "A measurement of whether it happens: whether the lines of one response in a transcript ever carry different usage, and whether importing a transcript again ever changes a value"
title: "Which observation is the fact when a second one arrives with the same identity and different content"
when: "Intake, ledger and reconciliation"
---
## What there is

One response is written as several transcript lines that repeat the same usage; over the short runs measured the values were equal on every line. ADR-38 says a correction is a new fact that names the one it corrects, and does not say when a second observation is a correction and when it is an error of the source.

Until this is decided, ADR-40 says what is done with such an observation.
