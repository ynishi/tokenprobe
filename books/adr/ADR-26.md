---
id: "01a2318a-3c83-75ea-8d4c-ec598c003334"
key: "ADR-26"
kind: "open"
needs: "Enough records of real work to see how far the choice moves the figure"
title: "Which tokens, weighted how, a yield is computed over"
when: "The standard analysis"
---
## What there is

The same work gives a different yield over all tokens than over output tokens alone, because cache reads dominate the token count and are priced far lower.
