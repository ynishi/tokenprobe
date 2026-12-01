---
id: "01a2318a-3c83-75ea-8d4c-ec57f38ed627"
key: "ADR-24"
chosen: "A fact is a call that was made or the result of a tool that ran. What a prompt asked for is not a fact"
kind: "decision"
materials: ["Measured: a subagent added words of its own to the command it was told to run, was refused, and ran it again without them"]
serves: ["REQ-8"]
title: "The ledger's facts are what ran, not what the instructions said"
---
## Grounds

What a subagent does is not always what it was told to do.
