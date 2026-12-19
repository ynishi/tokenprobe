---
id: "01a28fb6-ff0e-72ad-b87d-cb0a30b5f699"
key: "REQ-51"
after: ["REQ-41"]
area: "label"
basis: ["Decision of the maintainer, 2026-12-19: tokenprobe labels each call and tool call (an account from a chart the user defines, with its tags, and the piece of work it served), keeps the evidence of each label and every relabelling, and adds nothing up"]
replaces: ["REQ-23"]
title: "Labels are held apart from facts, and a changed rule or chart is applied again"
---
## Requirement

- Labelling rules and the chart of accounts have a version.
- Labels are a judgement held apart from the facts: when a rule or the chart changes, labels are given again from the facts, and the labels of an earlier version can be kept with their version.
- A label given by hand stays over what a rule gives, and the row says which gave it.
