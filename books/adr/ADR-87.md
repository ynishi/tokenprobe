---
id: "01a27c08-e21e-77c1-b0f8-ebe4c330a3f7"
key: "ADR-87"
kind: "open"
needs: "A way to name the reader of a sighting that the hook writes"
title: "Which version of the reader made a commit sighting"
when: "After 0.1.0"
---
## What there is

REQ-27 and ADR-68 ask that every figure name the version of the reader that made it. A commit sighting keeps no reader version; the crate docs name it as a limit.
