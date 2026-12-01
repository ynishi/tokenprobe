---
id: "01a2318a-3c83-75ea-8d4c-ec61e6d71f83"
key: "ADR-34"
chosen: "MIT OR Apache-2.0, at the user's option. The whole source is public on GitHub from 2026-12-01, with the specification and the history"
kind: "decision"
materials: ["The repository starts from a template licensed MIT OR Apache-2.0", "PUBLIC_DEVELOPMENT.md: development is public wherever the information is ours to disclose"]
rejected: ["Keep the repository private until a first release"]
serves: ["REQ-36"]
title: "The license is MIT OR Apache-2.0, and the source is public from the start"
---
## Decision

The source of everything distributed is published under MIT OR Apache-2.0, and development happens in the public repository from its first commit.

## Grounds

A figure nobody can recompute has to be taken on trust (REQ-36). Publishing from the start keeps the way a figure is computed readable at every stage, not only after a release.

When the crates are published to a registry is a separate question, left open in ADR-37.
