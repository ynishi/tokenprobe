---
id: "01a2318a-3c83-75ea-8d4c-ec42bc85ea08"
key: "ADR-3"
chosen: "The template that links by the cvr workflow's records is settled first. The GitHub adapter comes later"
kind: "decision"
materials: ["Figures are checked first against records whose history is known"]
rejected: ["Small teams working by pull request first", "Individual developers first"]
serves: ["REQ-18", "REQ-19"]
title: "The first use is the project's own development under the cvr workflow"
---
## Decision

tokenprobe is used on its authors' own development first, so that its figures are checked against records they know. The templates are built in this order: a task landed by cvr, a commit on the default branch, a commit in a tag, a merged pull request.
