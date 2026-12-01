---
id: "01a2318a-3c83-75ea-8d4c-ec4bfff1b39e"
key: "ADR-12"
chosen: "Off by default. Without it the commit's hash still comes from the provider event. The trailer is for keeping the link after the hash changes"
kind: "decision"
materials: ["ADR-1", "Measured: the session id is in the environment of the tool's subprocesses", "Measured (git 2.53.0): a trailer survives rebase, cherry-pick and an amend that keeps the message"]
serves: ["REQ-11", "REQ-38"]
title: "Commits are not marked with a trailer unless the user turns it on"
---
## Grounds

Writing into commit messages changes the user's history. What it buys was measured: the trailer survives rebase, cherry-pick and an amend with the message kept; it does not survive a reworded amend, and after a squash it is no longer a trailer.
