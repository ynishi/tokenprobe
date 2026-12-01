---
id: "01a2318a-3c83-75ea-8d4c-ec458180c654"
key: "ADR-6"
chosen: "Input excludes cache. Cache writes also carry their split by lifetime"
kind: "decision"
materials: ["Measured: this is the form the provider returns"]
rejected: ["Hold input as the total including cache, as the OpenTelemetry GenAI conventions define it"]
serves: ["REQ-1", "REQ-5", "REQ-39"]
title: "Tokens are held as four kinds that do not overlap, and converted to the other side's convention on export"
---
## Grounds

The provider returns four kinds that do not overlap. Held as a total with parts, the parts invite being added to it.
