---
id: "01a2318a-3c83-75ea-8d4c-ec49bf8d4d8f"
key: "ADR-10"
chosen: "Records: the commit in a provider event, a trailer read as a trailer, a landing recorded by cvr, a pull request returned by the GitHub API for a commit. Estimates: tool output found in a transcript, a trailer found as text in a message body, a time window, a subject line read for a number, equal trees, equal patch ids"
kind: "decision"
materials: ["Measured (git 2.53.0): after `merge --squash` the trailers of the squashed commits are in the body, indented, and are not read as trailers"]
serves: ["REQ-10", "REQ-11", "REQ-21"]
title: "The kinds of evidence, and which are records and which are estimates"
---
## Grounds

The same characters differ in strength by how they were read: a trailer the trailer parser returns is a record, the same words found by searching a body are an estimate.
