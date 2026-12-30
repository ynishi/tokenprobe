# Fixtures for the events adapter

These files were made here, by hand, from the measured shape (form only) of the
log export of the agent that the adapter reads. They hold no recorded data:
every id is made up in the right form, every number is small and invented, and
every attribute that would identify a person, an account, an organisation, a
repository, a terminal or a client, or hold content (a prompt, a tool's input),
holds placeholder text. A text that starts with `marker-` is there so that a
test can look for it and show that it was not kept.

Each file is one request body of the log export in the OTLP JSON encoding: one
`resourceLogs` with one `scopeLogs`, whose `logRecords` hold the records, one
line each.

| File | What it shows |
|------|---------------|
| `calls.json` | Records of kinds that are not a call (startup, a prompt, a tool's decision and result, the end of a subagent), a call of the main run, a call of a subagent with its name, and a call of a subagent that a subagent started. Every record carries identifying attributes with marker values. The calls carry both `cost_usd` and `cost_usd_micros`, with the same amount; one writes `cost_usd` as an `intValue`, as the provider does for a whole number. |
| `nested_events.json` | Four calls with the request ids, the session, the prompt, the runs, the models and the counts of the transcript case `nested` of `../claude_code/`, so that the two paths can be received into one ledger and joined. |
| `two_prompts_events.json` | Five calls of the transcript case `two_prompts` of `../claude_code/`, with its request ids, session, runs, models and counts: two under the first prompt (one of them a subagent's), one under the second, and two that carry no `prompt.id`, one of which the records hold too, with a prompt id the event does not carry. The third and the sixth call of the case have no event. Each event carries `cost_usd_micros`. |

The tests build the other bodies they need (a record that lacks a member, a
value of another encoding, a key twice) from these, by changing one record, so
that what a case shows is the one change.
