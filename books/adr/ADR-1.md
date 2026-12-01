---
id: "01a2318a-3c83-75ea-8d4c-ec409b911da4"
key: "ADR-1"
chosen: "What counts as an outcome is definable. The format of a definition is published as an intermediate representation. Git and GitHub each get an adapter; evidence is taken from tags, branch names, merge commits and the like"
kind: "decision"
materials: ["A yield or a cost per pull request means nothing without the definition behind it", "Work that leaves no pull request has outcomes too"]
rejected: ["Fix the outcome as one thing, such as a commit on the default branch"]
serves: ["REQ-15", "REQ-16", "REQ-17", "REQ-18", "REQ-19"]
title: "The tool does not decide what an outcome is: the user defines it, the format is published, and evidence comes through adapters"
---
## Decision

The tool does not decide on its own what an outcome is. With the format published, an agent can write the definition a team's way of working needs. Whether commits are marked with a trailer is the user's choice as well.
