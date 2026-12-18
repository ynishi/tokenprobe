# Fixtures for the transcript adapter

These files were made here, by hand, from the measured shape (form only) of the
session records of the agent that the adapter reads. They hold no recorded
data: every id is made up in the right form, every number is small and
invented, and every member that would hold content, a prompt, a path or an
account holds placeholder text. A text that starts with `marker-` is there so
that a test can look for it and show that it was not kept.

Each directory is one case, laid out like the real tree: `<session id>.jsonl`,
and below `<session id>/subagents/` the files `agent-<agent id>.jsonl` and
`agent-<agent id>.meta.json`.

| Directory | What it shows |
|-----------|---------------|
| `dedupe` | One response written as three lines with the same usage: one fact. |
| `nested` | A main session, a subagent it started, and a subagent that one started: three runs, one session. |
| `two_sessions` | Two sessions in one project directory, each with a main run and one subagent, the two subagents with different agent ids: four runs, two of them main runs, which must stay apart. |
| `prompts` | The prompt id reached through an attachment line and a tool-result line; a second turn; a chain with an unknown parent; a chain that loops; a subagent's own root line. |
| `differing` | One response with two different usages, the first one repeated afterwards. |
| `unreadable` | A line that is not JSON, a line with a negative count, a line with a time that is not a time, and valid lines around them. |
| `ignored` | Lines of kinds that carry no call, and response lines with no request id or no usage. |
| `nometa` | A subagent's record with no meta file beside it. |
| `split` | A response with the cache write split, one without it, one with a split of zeros and no time. |
| `attributes` | Every kept attribute on one line; members of the wrong type on another (an unreadable line); a line with one attribute only; members that must not be kept (a working directory, a branch, content, an account, an organisation, the last prompt). |
| `two_prompts` | One session with two prompts and seven calls: under the first prompt a call of the main run and a call of a subagent, under the second two calls of the main run, and three calls with no prompt id, one of each way (a response in the records only, whose chain of `parentUuid` ends before it reaches a prompt id; a call in the events only, whose event has no prompt id; a call in both, whose event has no prompt id and whose record reaches the second prompt). One call has a model that no price table lists. The records hold six of the seven calls; the events of five are in `../claude_code_events/two_prompts_events.json`, so that four calls are on both paths, two only in the records and one only in the events. |
