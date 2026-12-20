---
id: "01a2318a-3c83-75ea-8d4c-ec4bfff1b39e"
key: "ADR-12"
chosen: "Off by default. Without it the commit's hash still comes from the provider event. The trailer is for keeping the link after the hash changes"
kind: "decision"
materials: ["ADR-1", "Measured: the session id is in the environment of the tool's subprocesses", "Measured (git 2.53.0): a trailer survives rebase, cherry-pick and an amend that keeps the message", "Measured (2026-12-13, public repositories, pull requests squashed on the hosting service, ADR-28): of the trailer lines of the branches' commits, a few were in the squash commit's trailer block, the rest were absent and none were only in the body; such a trailer is an estimate (ADR-28)"]
serves: ["REQ-46", "REQ-38"]
title: "Commits are not marked with a trailer unless the user turns it on"
---
## Grounds

Writing into commit messages changes the user's history. What it buys was measured: the trailer survives rebase, cherry-pick and an amend with the message kept; it does not survive a reworded amend, and after a squash made with the local git it is no longer a trailer. After a squash made on the hosting service it can remain in the trailer block, and it is then an estimate (ADR-28).
