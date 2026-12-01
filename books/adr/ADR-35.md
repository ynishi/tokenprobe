---
id: "01a2318a-3c83-75ea-8d4c-ec6261199fc1"
key: "ADR-35"
chosen: "Work is an issue on the hosting service, with one branch and one pull request per issue (CONTRIBUTING.md). No book of tasks is declared. The repository is not developed under the cvr workflow for now"
kind: "decision"
materials: ["CONTRIBUTING.md already states the loop from issue to pull request", "Whether cvr is usable in a repository other than its own has not been checked"]
rejected: ["A book of tasks beside the requirements, decisions and terms", "The cvr workflow from the first change"]
title: "This repository is developed by issue, branch and pull request, with no book of tasks and not under the cvr workflow"
---
## Decision

A change starts from an issue and reaches `main` through one branch and one pull request. The books hold requirements, decisions and terms only; the state of the work is in the issues.

## Grounds

The loop is already written down and checked by the repository's own gates. A book of tasks would be a second place for the state of the work, and nothing asks for it yet.

ADR-3 stands: the figures are checked first against the authors' work under the cvr workflow, which need not be the development of this repository. Whether this repository moves under cvr is looked at again when the cvr adapter is built (stage 3 of ADR-20).
