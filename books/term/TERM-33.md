---
id: "01a28767-d751-7692-972a-1500bca1e41f"
key: "TERM-33"
decided_by: ["ADR-109"]
definition: "What tokenprobe keeps of one tool call, named by its session and its id: the hook's tie, written just before the call (its run, the tool, the addressee of a message, and the prompt id the hook's input carried), or the transcript's tool use, kept by the import from the line that holds the call's `tool_use` in the file of the run that made it. Each says the run, the tool and the prompt of the call; for a tool call of the main run the two are compared, and when they name different prompts the call is in no prompt. It holds ids and short words only, never the tool's input"
related: ["TERM-29", "TERM-34", "TERM-35"]
scope: "outcome"
title: "tool call record"
---
