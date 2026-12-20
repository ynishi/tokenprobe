---
id: "01a2318a-3c83-75ea-8d4c-ec49bf8d4d8f"
key: "ADR-10"
chosen: "Records: the commit in a provider event, a trailer read as a trailer in a message the user's own git wrote, a landing recorded by cvr, a pull request returned by the GitHub API for a commit. Estimates: tool output found in a transcript, a trailer found as text in a message body, a trailer read as a trailer in a message other than one the user's own git wrote (a commit made on the hosting service, for one; ADR-28), a time window, a subject line read for a number, equal trees, equal patch ids"
kind: "decision"
materials: ["Measured (git 2.53.0): after `merge --squash` the trailers of the squashed commits are in the body, indented, and are not read as trailers", "Measured (2026-12-13, public repositories, pull requests squashed on the hosting service, ADR-28): of the trailer lines of the branches' commits, a few were in the squash commit's trailer block, the rest were absent and none were only in the body; such a trailer is an estimate (ADR-28)"]
serves: ["REQ-10", "REQ-11", "REQ-21"]
title: "The kinds of evidence, and which are records and which are estimates"
---
## Grounds

The same characters differ in strength by how they were read: a trailer the trailer parser returns is a record, the same words found by searching a body are an estimate.

They also differ by which message they were read from. The message of a squash made on the hosting service is decided by a repository setting or by the person who merged, not by the user's git, and whether a trailer of the branch's commits lands in its trailer block depends on them; ADR-28 makes a trailer in any message the user's own git did not write an estimate.
