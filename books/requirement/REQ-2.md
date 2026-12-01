---
id: "01a2318a-3c40-77c8-8dbf-9aa1558615df"
key: "REQ-2"
area: "count"
basis: ["Measured: five runs of 6 to 10 calls, the two paths agree on all four kinds of tokens", "A session transcript repeats one response's usage on several lines"]
title: "A call is identified by its request id and counted once, even when it arrives by two paths"
---
## Requirement

- A call is identified by the provider's request id.
- A call received both as a telemetry event and in the session transcript is counted once.
- In a transcript, one pair of message id and request id is counted once.

## Why

One response is written as several transcript lines, each repeating the same usage. Summing lines counts a response two or three times.
