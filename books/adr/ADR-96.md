---
id: "01a282e8-af4d-7462-bbfd-9d5f58bc04de"
key: "ADR-96"
amends: ["ADR-89", "ADR-92"]
chosen: "A run with no counted link has one place, known to have none when the ledger holds a commit sighting of its session and not observed when it holds none (ADR-89), and the account of links and the account of outcomes hold that one value: the part of a run in `links` is with a link or that place, and the part of a run in `outcomes` is a state, mixed or that place. Under one ledger, one range (the same `--session`, or none) and one switch of estimates the two accounts put the same runs there, because the outcomes are judged over the links the account of links works out; the parts of `outcomes` split the part with a link by the states of its commits and nothing else. The three places of the split of runs by links are written with one set of words in every document that writes them: `linked` for a run with a counted link, `no_link` for a run with none in a session the ledger holds a sighting of, and `not_observed` for the rest. `links` writes the three in `parts` and in a run's `part`; `outcomes` writes the two places with no link in `parts`, in a run's `part` and in `calls_by_kind`; in the sorted entries, `outcome.part` has the two places of a run with no link and `outcome.links.kind` has all three, and `outcome.part` never writes `linked`. `links` goes to version 4, because two members and two values of version 3 are renamed (`parts.with_link` to `parts.linked`, `parts.without_link` to `parts.no_link`, and the same two values of `runs[].part`) and a reader that ignores what it does not know would lose a part. `outcomes` and the sorted entries keep their versions: nothing they write changes. This decision is about the places of the split of runs by links only. It does not decide the switch of estimates, still written `evidence: records_only | with_estimates` in `links` and `estimates: excluded | counted` in `outcomes` and in the definition file, nor the text of each command, which keeps its own labels"
kind: "decision"
materials: ["Issue #137: three enums of the core held the place of a run with no link, two functions mapped between them, and `links` wrote `without_link` where `outcomes` and the sorted entries wrote `no_link`", "ADR-89: a run with no counted link is told apart once, where the links are worked out, and `links` and `outcomes` read it; it fixed `links` at version 2 and named `without_link`", "ADR-92: it fixed `links` at version 3", "ADR-91: the sorted entries chose `no_link` and `linked` because the entry is a line of `outcomes`; the names of the parts of `links` were rejected for that reason only", "`git log -S`: `without_link` came with `links` (#107) and `no_link` with `outcomes` (#112); neither commit, ADR nor TERM gives a reason for two words", "`domain::outcome::OutcomeAccount::of`: the outcomes are judged over `LinkAccount::of` under the definition's switch, the runs judged are the runs `Links::linked_runs` gives, and the place of every other run is `Linkage::unlinked`", "`tests/outcomes.rs` `assert_the_lines_name_what_links_names`: the program's own join of `links` with the sorted entries mapped `with_link` to `linked` and `without_link` to `no_link` by hand", "`infra::wire_names`: a name is the same wherever it is written", "v0.1.0: `links` version 1 wrote `with_link` and `without_link`, `outcomes` version 1 wrote `no_link`; the next release already raises `links` to version 3", "Compatibility in the crate doc: a member's meaning or type changes only with `v` raised; ADR-92 and ADR-93: a raise follows what changed, not which versions were released"]
rejected: ["Keep two words for each place and state in each document which word of the other means the same place: the place is one, the naming module would keep two written exceptions to its rule, and a reader joining the documents would still map them", "Write `no_link` everywhere and keep `with_link`: the place with a link would stay two words, `with_link` in `links` and `linked` in the sorted entries, for the same runs, and renaming it later would raise `links` again", "Write `without_link` everywhere: two documents change, `outcomes`, which was released, and the sorted entries, and the choice ADR-91 made for the line that joins them is undone", "Keep three enums and say in the docs that they agree: the place would stay in three types with two mappings between them", "Give `links` the parts of `outcomes`, or nest the part of `links` in the part of `outcomes`: `links` judges no commit, and a part with a link is not a state", "Keep `links` at version 3 because no release carried version 3: a reader of version 3 would lose a part without an error (ADR-92)", "Change the words of the switch of estimates in the same decision: the word of `outcomes` is the word of the definition file, an input, and changing it is a decision of its own"]
serves: ["REQ-13", "REQ-27", "REQ-31", "REQ-39", "REQ-12"]
title: "The places of the split of runs by links are one value of the core and one set of words, `linked`, `no_link` and `not_observed`, in every document"
---
## Decision

The place of a run that no counted link names is one value of the core, and both
accounts hold it beside what is their own: a link, for `links`; a state or mixed,
for `outcomes`. Under one ledger, one range (the same `--session`, or none) and
one switch of estimates they put the same runs there. The three places of the
split of runs by links are written `linked`, `no_link` and `not_observed`
wherever a document writes them. Nothing
else is renamed: the words of the switch of estimates and the text of each command
keep theirs.

## Grounds

- Under one ledger, one range (the same `--session`, or none) and one switch of
  estimates, each pair of words names the same runs: the runs `links` version 3
  put in `without_link` are the runs `outcomes` puts in `no_link`, and the runs
  in `not_observed` are the same. A run is `linked` in `links` exactly when its sorted entries say `kind: linked`, which
  are the runs whose part in `outcomes` is a state or `mixed` (the account of
  outcomes has no part named `linked`). One place is one word (REQ-39, REQ-27).
- That `links` is raised once, and not again later, is a consequence of writing the
  two places together, not the reason for it.
- Where the documents differ, the switch of estimates differs, and each document
  writes it: a run linked only by an estimate has a link under one switch and none
  under the other.
- No reason was ever recorded for two words; each came with its command.
- `outcomes` and the sorted entries keep what they write; only `links` changes.
- ADR-89 is amended in the words of the parts of `links`, which it fixed at
  version 2 and named `without_link`, and ADR-92 in that `links` is version 4, not
  version 3.
  ADR-91 is not amended: its words for the sorted entries are kept.
- What stays written with two sets of words is not decided here: the switch of
  estimates (`evidence: records_only | with_estimates` in `links`, `estimates:
  excluded | counted` in `outcomes` and the definition file), and the text labels,
  which are for a person.
