---
id: "01a28653-999e-73ca-8694-07f7f9c1186f"
key: "TERM-32"
decided_by: ["ADR-106", "ADR-112"]
definition: "The fact a `work` command or one of tokenprobe's tools writes: that a piece of work is started, continued or stopped in a work scope. It follows the last mark of its scope, so the marks of a scope are one chain, and it reaches the prompts of the scope submitted after it. A mark a tool writes carries the id of the tool call that made it and also reaches, as a whole, the prompt that call reaches by its route"
related: ["TERM-29", "TERM-31"]
scope: "ledger"
title: "work mark"
---
