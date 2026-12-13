---
id: "01a2318a-3c83-75ea-8d4c-ec6261199fc1"
key: "ADR-35"
amends: ["ADR-3"]
chosen: "Work is an issue on the hosting service, with one branch per issue that reaches `main` by pull request (CONTRIBUTING.md). A pull request is merged by squash once its checks pass and its body records the local review it had; no approval by a second person is asked for. No book of tasks is declared. The repository is not developed under the cvr workflow for now"
kind: "decision"
materials: ["CONTRIBUTING.md states the loop from issue to pull request", "Whether cvr is usable in a repository other than its own was not checked when this was decided", "GitHub does not accept the approval of a pull request from its author (GitHub documentation, read 2026-12); the project has one maintainer (SECURITY.md)", "CodeRabbit, the review service looked at, asks for write access to code, pull requests, issues and workflows (its documentation, read 2026-12)", "Decision of the maintainer, 2026-12-04: the links stage reads no record of cvr; whether this repository moves under cvr is looked at again when tokenprobe's adapter for cvr's records is built (ADR-3)"]
rejected: ["A book of tasks beside the requirements, decisions and terms", "The cvr workflow from the first change", "An automated review service as a condition of merging"]
title: "This repository is developed by issue, branch and pull request, merged on a recorded local review, with no book of tasks and not under the cvr workflow"
---
## Decision

This repository follows the loop of CONTRIBUTING.md. The books hold requirements, decisions and terms only; the state of the work is in the issues.

A pull request is merged when its checks pass and its body says who or what reviewed the change locally, what was found and what was done about it, or that nobody reviewed it. A check fails a pull request whose body has no such record.

It serves no requirement: it decides how the work is done, not what tokenprobe must do.

## Grounds

The loop is written down in CONTRIBUTING.md, and `just branch-check` keeps work off `main`. A book of tasks would be a second place for the state of the work.

When this was decided the project had one maintainer, so there was no second person to approve a change, and the hosting service does not accept the author's own approval. What can be required is that the change went through the checks and that the review it had is written where a reader can judge it. The check on the record sees that it is there, not that the review was good.

An automated review service was looked at and not made a condition: its review is one more automated check, not a second person, and the one looked at asks for write access to the repository. One can be added as advice without changing this decision.

Squash cuts the evidence each commit of a branch carried; ADR-28 decides how a link is followed through it. That costs nothing here, by the reading of ADR-3 below.

This reads ADR-3 narrowly: the authors' own development that the figures are first checked against is their work under the cvr workflow, which need not be the development of this repository. Whether this repository moves under cvr is looked at again when tokenprobe's adapter for cvr's records is built.
