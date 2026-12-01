---
id: "01a2318a-3c83-75ea-8d4c-ec4dd12556b5"
key: "ADR-14"
chosen: "JSON, holding: id, version, the unit, the adapters used, the range of evidence, how a rewritten hash is followed, the conditions of the four states, and which cost is included"
kind: "decision"
materials: ["ADR-1"]
rejected: ["YAML", "TOML", "Definitions written as code inside the tool"]
serves: ["REQ-16", "REQ-17"]
title: "An outcome definition is a JSON document, and its format is published as a JSON Schema"
---
## Grounds

What an agent reads and writes should be checkable by a machine. The way conditions are written (`all`, `any`, `not`, and predicates an adapter provides) is a draft; each adapter lists its predicates.
