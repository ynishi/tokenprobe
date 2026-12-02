---
id: "01a2318a-3c83-75ea-8d4c-ec6261199fc1"
key: "ADR-35"
amends: ["ADR-3"]
chosen: "Work is an issue on the hosting service, with one branch per issue that reaches `main` by pull request (CONTRIBUTING.md). No book of tasks is declared. The repository is not developed under the cvr workflow for now"
kind: "decision"
materials: ["CONTRIBUTING.md states the loop from issue to pull request", "Whether cvr is usable in a repository other than its own was not checked when this was decided"]
rejected: ["A book of tasks beside the requirements, decisions and terms", "The cvr workflow from the first change"]
title: "This repository is developed by issue, branch and pull request, with no book of tasks and not under the cvr workflow"
---
## Decision

This repository follows the loop of CONTRIBUTING.md. The books hold requirements, decisions and terms only; the state of the work is in the issues.

It serves no requirement: it decides how the work is done, not what tokenprobe must do.

## Grounds

The loop is written down in CONTRIBUTING.md, and `just branch-check` keeps work off `main`. A book of tasks would be a second place for the state of the work.

This reads ADR-3 narrowly: the authors' own development that the figures are first checked against is their work under the cvr workflow, which need not be the development of this repository. Whether this repository moves under cvr is looked at again when cvr's records are first read, at the start of links (ADR-36).
