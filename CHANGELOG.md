# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-16

The first release: a ledger of what agent work in Claude Code cost, traced to
the commits it produced and to what became of them, with every number carrying
its evidence.

### Added

- `tokenprobe import`: reads Claude Code session transcripts, subagents
  included, into a local ledger of facts.
- `tokenprobe listen` and `tokenprobe setup --print`: receive Claude Code's
  telemetry events on the loopback address; `setup` prints the settings to
  turn them and the hooks on, and changes nothing.
- `tokenprobe report`: calls, tokens and reported cost, in all and run by run;
  with `--prices`, the cost computed from a price table you write.
- `tokenprobe reconcile`: whether the calls received as events and the calls
  read from transcripts agree, and each one that does not, with why.
- `tokenprobe export`: the calls as JSON Lines, or as OpenTelemetry GenAI
  spans.
- `tokenprobe hook`: run by Claude Code before and after each Bash call; it
  keeps a mark and a commit sighting, so that the commits a run made are seen
  as they happen, and it never stops the agent.
- `tokenprobe links` and `tokenprobe correct`: which run made which commit, on
  what evidence, what is left unlinked and why; a correction is a new fact.
- `tokenprobe outcomes`: each linked commit judged yield, loss, pending or
  unknown under a definition you write or a template (`default-branch`, `tag`,
  `merged-pull-request`), and the cost split by those states; with `--rules`
  or `--rules-template`, also by the kind of work of each run.
- `tokenprobe classes` and `tokenprobe label`: each call put in a kind of work
  under versioned rules you write or the template `conventional`, without
  reading the content of the work.
- `tokenprobe measure`: the yield over the reported cost, offered only when the
  figures are within versioned bounds of trust, with every failing reason
  otherwise.
- `tokenprobe-core`: the domain, use cases and adapters behind the command, as
  a library; `tokenprobe` with `default-features = false` re-exports it.

[Unreleased]: https://github.com/ynishi/tokenprobe/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/ynishi/tokenprobe/releases/tag/v0.1.0
