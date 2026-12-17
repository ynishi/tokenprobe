---
id: "01a283c2-6fab-7aa2-8fcb-127cbe5b6681"
key: "ADR-97"
amends: ["ADR-43", "ADR-71"]
chosen: "Two values of one kind, two observations of one identity, two marks kept before one tool call or two commit sightings of one tool call, are compared by one rule with one result: the same, or different in the fields of what they say, at least one field, each once, in the order of the fields of that kind; a different key is a field like any other. What tells two values apart and is not what they say (the id and the time of receipt of an observation, the time a sighting was seen, the adapter that read it) is not a field, so two values that differ only there are the same, and the comparison has no third result. That a transcript observation which differs from another only in the session, or only in the session and the prompt, is a copy of one response (ADR-56) is a reading of the fields that differ, made after the comparison and made of observations only; it is not a result of the comparison. Receiving a mark and receiving a sighting are one rule with one result: the name was free and the value is kept under it, or a value was found under it, with the comparison of the two; a differing one is set apart whole with the fields in which it differs, and the first stays. A hook input that brings a difference already set apart comes to differing again, and the ledger keeps one file for that difference (ADR-85). Taking in facts counts a difference already kept as the same, so the count of differing facts does not grow when the same input is taken in again; the receipt of an observation therefore keeps a result of its own and is not the receipt of a mark or a sighting. The answer of the differing log, whether its record was there already, follows from the name of the record, which is made from the fact received: it is not a comparison, not a name found taken by a value that may say otherwise, and not a record already kept (ADR-94). This decision changes nothing a command writes or counts"
kind: "decision"
materials: ["Issue #145: three enums of the core held the comparison of the three kinds of fact, the results of the two hooks wrote its two cases again, and the answer of the differing log was counted beside the same", "ADR-43: the first observation of an identity stays the fact, and a later one with different content is kept apart whole with the fields in which it differs; it says nothing of a difference received again", "ADR-71: ADR-43 holds for sightings, whose time seen is not compared, and a mark kept before a tool call is received the same way", "ADR-40: the id and the time of receipt are not fields of a fact", "ADR-56: transcript observations of one identity that differ only in the session, or only in the session and the prompt, are one response written in the transcripts of several sessions", "ADR-85: a differing record is named from the digest of its bytes, so the same difference received again is one file; it decides the file, not how the difference is counted", "The module doc of `app::ingest`: a difference that was kept already is the same, and the report counts it as `same`, so `differing` does not grow with every import; the rule was written there and in the code only, since #119", "The code of the hook since it came (#99): the stores of marks and sightings name what is set apart by its content and answer nothing, so the result of the hook says differing for a difference received again", "ADR-94: a label or a correction found already kept is kept once, and the record of a differing observation was not given that result", "The code: `Fact::compare`, `HeadMark::compare` and `SightingContent::compare` each answer the same or the fields that differ, in the order of the fields; `is_copy` in `domain::call` reads the fields of a difference of two facts"]
rejected: ["Keep a comparison of its own for each kind: one rule would be written three times, and the order of the fields would be a line of doc in each", "One comparison that does not name the kind of its fields: a difference of marks could be given where the fields of a fact are written", "Give the comparison a third result, the same but for what may differ: what may differ is not a field, so there is nothing for a third result to hold; a copy is read from the fields that differ, and only of observations", "One receipt for observations, marks and sightings: taking in facts counts a difference already kept as the same, which a hook neither asks nor tells; making them one would change the counts that import and listen write, or give the hook an answer that nothing reads", "Tell a difference received again in a hook as the same, as taking in facts counts it: it changes what the stores of the hook answer, for no requirement, and nothing counts what a hook input came to", "One result for the two hooks as a whole: a hook input without the id of its call takes no mark, while a sighting without one is kept by its content (ADR-60), and only a sighting can be worth nothing to keep (ADR-75)", "Make the answer of the differing log a comparison, a name found taken, or a record already kept: nothing is compared, a taken name is the same record, and ADR-94 gave it none of these"]
serves: ["REQ-7", "REQ-27"]
title: "Facts of the three kinds are compared by one rule with one result, marks and sightings are received by one rule, and the receipt of an observation keeps its own"
---
## Decision

Comparing two observations, two marks or two sightings has one result: the same,
or the fields in which what they say differs. A copy of one response is read from
those fields after the comparison, and is not a result of it. Receiving a mark or
a sighting has one result: kept, or found, with that comparison. A difference
received again comes to differing again in a hook and is counted as the same when
facts are taken in. The answer of the differing log is the answer of a store, not
a comparison.

## Grounds

- ADR-43 is the rule, and ADR-71 applies it to sightings and marks: they are
  compared, and received, the same way. One rule has one result.
- What may differ between two receipts of one thing is not what they say, so it
  is not compared, and "the same but for the time" is the same. A copy (ADR-56)
  is a difference in the session, or in the session and the prompt, read so
  because of what a fork writes; it is a reading of a difference of facts, and
  marks and sightings have none.
- The kinds differ only in their fields. The result names the fields of its kind,
  so it is never taken for another kind's.
- No approved decision stated how a difference received again is counted when
  facts are taken in. ADR-85 decided that it is one file; that it is counted as
  the same was written only in the module doc of `app::ingest` and in its code.
  This decision records that rule, and amends ADR-43 in that a later observation
  whose difference was kept already is counted with those that are the same.
- No approved decision stated what a hook input that brings a difference already
  set apart comes to. The program has told it as differing since the hook came:
  the store keeps one file for it and does not say that it had one. This decision
  records that, and amends ADR-71 in that marks and sightings are received the
  same way as each other, and not as observations are in what a difference
  received again comes to.
- The two consequences differ, so the receipt of an observation and the receipt
  of a mark or a sighting are not one. Whether a hook should be told that a
  difference was set apart already is a decision of its own, for a requirement
  that asks for it; nothing counts what a hook input came to.
- ADR-85 is not amended: one file for the same difference holds for both. ADR-56
  is not amended: its copy is read as before.
- Nothing written changes: no document, no text and no file of the ledger.
