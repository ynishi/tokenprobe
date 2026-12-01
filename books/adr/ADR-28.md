---
id: "01a2318a-3c83-75ea-8d4c-ec5b62ec8b8a"
key: "ADR-28"
kind: "open"
needs: "A measurement on GitHub itself; a local git cannot show it"
title: "What a squash merge made on the hosting service leaves in the message, and how a link is followed through it"
when: "The GitHub adapter"
---
## What there is

Measured locally (git 2.53.0): after `merge --squash` no trailer is read; after an interactive rebase's squash only the last commit's trailer is read; after a fixup only the first commit's remains.
