//! `tokenprobe`: every call of agent work is a line of a ledger, labelled with one account and any
//! number of tags. The rows are written for another tool to group and add up.
//!
//! ```text
//! tokenprobe setup install
//! tokenprobe import <directory of the session records> --repos <which directory is which repository>
//! tokenprobe chart copy mine
//! tokenprobe chart add review --under work --tag '#direct'
//! tokenprobe label --by me --prompt <id> --account review --tag '#commit:a1b2'
//! tokenprobe group set release '#commit:a1b2' '#refactor'
//! tokenprobe rows
//! ```
//!
//! # Words
//!
//! - **Call**: one request to the model and its answer, named by the provider's request id.
//! - **Tool call**: one use of a tool the model asked for. It has no tokens of its own; they are on
//!   the call that asked for it.
//! - **Commit a tool call made**: what the session record says the tool call made, on the row of the
//!   tool call: the hash, and how it came about. It is a fact of the record and not a label.
//! - **Account**: what a call is put to. A call has one at most.
//! - **Tag**: a word such as `#commit:a1b2`. A call has any number.
//! - **Chart**: the accounts to choose from, as a tree, with every version kept.
//! - **Group**: a name for some tags, made after the fact.
//! - **Label**: what someone said of a call, a tool call, a prompt, a subagent or a session: an
//!   account, tags, or that one of them is taken back. It is a record, made while the work
//!   happened, or an estimate. The account says what the work was meant to be; what is seen of it
//!   afterwards is added as tags (see [below](#which-account-holds)).
//! - **Rule**: what gives an account where no label does.
//! - **Line of cost**: what a call cost on one ground: `reported` by the provider, worked out from
//!   the public `list` prices of its day, or from a table you registered. A call has an amount or a
//!   reason why not on each. No line is filled from another, and none is a bill.
//!
//! # How it fits together
//!
//! ```text
//! records of before import ─┐
//! session records ─ listen ─┤
//! events ────────── listen ─┤
//! where it runs ─── listen ─┼─> the calls, the subagents ──┐
//! the clients ───── hook ───┘                              │
//! an agent ──────── mcp ────┐                              ├─> rows | spans | report
//! you ───────────── label ──┴─> the labels ────────────────┤
//!          chart, rules, group, prices ─> each its own ────┘
//!
//! the commands ──┬─> adapters ─┐
//!                ├─> store ────┼─> tokenprobe-core
//!                └─────────────┘
//! `import`, `listen` ─> records ─> adapters
//! ```
//!
//! | module | holds |
//! |---|---|
//! | `adapters` | what is known of each agent, Claude Code, Codex and the Antigravity CLI: a module for each, the list of them that the rest asks, and the values they share |
//! | `store` | how the ledger is kept |
//! | `records` | a session record, read whole or read on as it grows |
//! | `command` | the commands, one module each |
//! | `mcp` | labels, as an agent gives them |
//! | `listen` | the receiver of the events, and of the hooks that say where a tool call runs; after each it reads on in the session records |
//! | `branch` | the branch checked out in a directory, as git says it |
//! | `hook` | what has the agent label every message |
//! | `setup` | what Claude Code is set to, shown, put in and taken out; what Codex and the Antigravity CLI are set to, shown |
//! | `labelling` | the command an agent gives a label with, and the names of the MCP server and its tool |
//! | `view` | what the rows and the spans look like, and which fields of them are handed over |
//! | `settings` | what the user says each tool is handed, and which directory is which repository |
//! | `system` | the time, ids, and the places of the ledger and of the settings |
//! | `taking` | the way of what `listen` received into the calls and the subagents |
//! | `update` | the going over to a later version |
//!
//! The rules of all of it (which label holds, what a chart allows, how the records and the events
//! make one call) are in `tokenprobe-core`, which touches no file, no clock and no network. What
//! an agent writes, sends and reads is known to its module of `adapters` alone, and how the ledger
//! is kept to `store` alone; neither knows the other, nor the commands. For its words the rest of
//! the program asks `adapters::Agent`, for its session records `adapters::Recorded` and for its
//! hooks `adapters::Hooked`. `adapters` says what names a module itself. The values every agent
//! gives in one form stand in `adapters::shared`, which names no agent.
//!
//! There is one program for all of it, with every adapter in it and no feature to choose. This crate is
//! that program: what of it is public is so for its own tests, and changes without notice.
//!
//! The ledger is a directory with a file for each kind of thing: charts, rules, labels, calls,
//! subagents, prices and groups. Each is read, written, locked and damaged by itself. Giving a label
//! opens the charts and the labels and no more, so it takes as long with a long ledger as with a
//! short one, and does not wait for an import. The rows are made for the sessions that hang together,
//! one such family after the other, and are written as they are made.
//!
//! Beside them is an event log of what `listen` received. A delivery is answered once it is in there,
//! whatever else writes the calls at that time, and what it tells is taken into the calls and the
//! subagents a moment later: by `listen`, or by a command that is about to read them.
//!
//! After it kept something of a session, `listen` looks at the session records of that session, soon
//! and once more a little later, and reads the lines that were added. What they tell goes into the
//! calls and the subagents as an import has it, and how far each record was read is kept with it. When
//! it starts, it reads the records that changed while it did not run. `import` is for the records of
//! another machine, and for those from before a `listen` that reads them first ran for the ledger:
//! versions up to 0.4.1 read none, so one import is needed after an update from one of these.
//!
//! # Codex
//!
//! Of Codex the calls are read from its session records alone, by `listen` and by `import`: its
//! events are not received. A call is a response that the record names by an id, which earlier
//! versions of Codex do not write. Its agent labels its work with the tool `label`, when the MCP
//! server `tokenprobe mcp` is set in Codex. The calls of a client that is named are in tables of
//! their own, so an older tokenprobe shows none of them.
//!
//! `tokenprobe setup --for codex` writes what to set, and changes nothing. With its hooks set and
//! trusted, Codex runs `tokenprobe hook --for codex`: at a message and at the start of a subagent
//! the agent is told to label, as with Claude Code; before a tool call and at the end of a run the
//! ids and the directory are sent to `listen`, which asks git for the branch and reads on in the
//! records of that session. So the rows of a session at work come in, with their branch. It does not
//! hold the agent at its stop.
//!
//! # The Antigravity CLI
//!
//! Of the Antigravity CLI the events are received by `listen`, and no record is read: what it sends
//! while `listen` does not run is lost. No event says both which session a run belongs to and which
//! run of it this is, so that is put together from what the events say when the rows are made.
//! While it cannot be, the row says `untold` in `run` and why, its call stays in the conversation
//! its event names, and a label the session itself gave there waits. The label of a subagent is put
//! on the subagent its request names.
//!
//! `tokenprobe setup --for antigravity` writes what to set, and changes nothing. With the two hooks
//! it writes, the client runs `tokenprobe hook --for antigravity` before each call of a model and
//! after each tool call. Before a model call the two conversations, the number of the step to come
//! and the directory go to `listen`, which asks git for the branch; at the first one of a turn the
//! agent is told to label, and a subagent is while it has no account. After a tool call that started
//! a subagent or sent one a message the ids alone go to `listen`. A call has of the place what every
//! sighting of its run says alike, once as many model calls were seen as calls are told. What started
//! a subagent is an estimate, and so is every label that comes by it.
//!
//! The first go of a subagent serves the prompt it was started in, as an estimate. Which prompt a
//! later one served is not offered, since no id says it: its rows say `not_offered` in `serves`, and
//! take no label of a prompt. A label of the subagent covers all its goes. Where a row has no value
//! for a thing its agent does not offer, `not_offered` names it with why, on the rows of every
//! agent.
//!
//! Without the hooks its agent labels its work with the tool `label` and is not told to, the rows
//! have no branch, worktree or repository, and a label reaches the calls of its prompt or of its
//! subagent, not those of the subagents it started. Either way a label it gives its own work is an
//! estimate, and one it gives a subagent it names is a record.
//!
//! # Which account holds
//!
//! The account of a call says what was meant to be done when it was made. What came of it, as it is
//! seen afterwards, is added as a tag (`--tag '#reverted'`), and the account stays.
//!
//! So an account that was given while the work happened (`--record`, and all that an agent gives with
//! the tool) holds over an estimate that is given afterwards, also over one on something nearer to
//! the call: one on its prompt over an estimate on the call itself. An estimate gives an account where
//! nothing else does. Of two that weigh the same the nearest to the call holds, and of two on one
//! subject the later. An account that was given by mistake is put right with `--correct`, which weighs
//! as much as a record and says `corrects` in the `from` of the rows:
//!
//! ```text
//! tokenprobe label --by me --prompt <id> --account fix --correct
//! ```
//!
//! An estimate that does not hold is kept all the same, and `label` says so.
//!
//! # Calls no agent can label
//!
//! An agent labels its work because the hooks tell it to, and with the tool or the command it is given.
//! These calls have neither:
//!
//! - those of a program that starts Claude Code with the hooks and the tools turned off, such as
//!   `claude -p --safe-mode --tools ""`;
//! - the check Claude Code makes by itself when it starts (its purpose is `quota_check`).
//!
//! A rule can give the second kind an account, by the purpose (`rules set`). A program of the first
//! kind labels its own calls: it chooses the id of the session, gives the label for it, and starts
//! Claude Code with that id. A label waits for what it is on, so it can come first:
//!
//! ```sh
//! session=$(uuidgen)
//! tokenprobe label --by my-check --session "$session" --record --account test
//! claude -p --safe-mode --tools "" --session-id "$session" "…"
//! ```
//!
//! The label has to go to the ledger that `listen` keeps the events in. Where that is not the one at
//! the default place, name it in the program as `listen` was given it (`tokenprobe --ledger <FILE>
//! label …`, or `TOKENPROBE_LEDGER`).
//!
//! # Security
//!
//! The session records, the events and what an agent asks of `mcp` are not trusted: an input that
//! cannot be read is kept by its digest and never quoted. `listen` takes connections on the loopback
//! address alone, and refuses a request a page of a browser could have made; any program of this
//! machine can still send it events, and hooks that name any directory. No prompt text, tool input or tool output is kept: of the
//! result of a tool call, the hash of a commit it names and how that came about alone, and of the
//! members of its input that say a place (a path, or the command of a shell) the names of
//! worktrees and of repositories alone. The names of the branch and of the worktree a call was made
//! in are kept and written on its row. No path and no command is kept, and neither is what the
//! settings or the file of `import --repos` say of the directories: the name you give a repository
//! there is, and stands on the rows.
//!
//! Of the input of a hook that is sent to it, `listen` reads the name of the event, the ids of the
//! session, the prompt, the subagent and the tool call, and the directory. It starts `git`, the one
//! `PATH` leads to, to ask which branch is checked out in that directory, and asks it nothing else: no
//! commit, no remote and no history is read. The directory is used for that and to name the worktree
//! and the repository, and is not kept. The answer to a hook tells the agent nothing. Of a hook of
//! Codex it is sent the ids and the directory alone, by `tokenprobe hook`, and does the same with
//! them. That command reads of its input the name of the event, those ids and the directory: no
//! message, nothing a tool was given and no answer of the agent.
//!
//! The events of the Antigravity CLI hold the mail address and the account id of the user. Of them
//! `listen` reads the ids of the response, the conversation, the run and the tool call, the model,
//! the provider, the counts of the tokens, the name of the tool and the number of the step, and of
//! their resource the name of the service. Nothing else of them is read or kept.
//!
//! Of the input of a hook of the Antigravity CLI `tokenprobe hook` reads the name of the event, the
//! ids of the two conversations and of the tool call, the number of the model call and of the step,
//! the name of the tool, whether it failed and the directory; of the tool that sends a message the
//! receiver, and of the one that starts a subagent the id in its result. Nothing else is read: no
//! message, no argument and no other part of a result, and the text the id was in goes no further.
//! The directory goes to `listen` alone, which does with it what it does with that of the other
//! agents.
//!
//! `listen` also reads the session records of this machine, below the directory of Claude Code
//! (`CLAUDE_CONFIG_DIR`, else `.claude` in the home directory), and nothing else there but the meta
//! files beside those of subagents. It finds them by the id of the session, which has to be a UUID,
//! and opens no path that a hook or an event names. No path of a record is kept or said.
//!
//! Those of Codex are below `sessions` and `archived_sessions` of its directory (`CODEX_HOME`, else
//! `.codex` in the home directory): the files named `rollout-` with a time and ids, of each the first
//! line to tell whose it is. No line of the conversation is read, and nothing of the account of the
//! user. Of a command its directory is read for the names of the worktree and of the repository. The
//! name of a file, a time and ids, is kept to say how far it was read.
//!
//! The settings of the user say which fields of the rows a tool is handed (`rows --help`), and
//! `rows` and `spans` write no more than that. Settings that cannot be read, or that name a field or a
//! destination there is none of, stop them before the first line. It limits what these commands write
//! and nothing else: a program that reads the files of the ledger finds all of it, and so does one
//! that runs `rows` for another destination.
//!
//! `hook` reads of its input the ids of the session, the prompt, the subagent and the tool call and
//! whether an account was named, never the message, and keeps in the ledger which prompt a subagent
//! was started in and where a label was given, by these ids alone. At a message it reads the calls of
//! that session in the ledger, and tells the agent the ids of the messages before that have no account. `setup install` and
//! `setup uninstall` alone change what is Claude Code's, after they have shown it and asked. What
//! they let the agent do without asking is to label: the tool, and the command `label` for this
//! ledger.
//!
//! At each message of Claude Code `hook` connects to the port of `listen` on this machine's loopback
//! address, and `setup install` does so at its end, again for a moment while no one answers, to ask
//! which program listens and for which ledger (`GET /v1/who`). Nothing of the work is in it. `setup
//! uninstall` ends it. Before each tool call of Codex and at the end of each run `hook` sends the ids
//! and the directory to that port (`POST /v1/hooks/codex`); taking the hooks out of Codex ends that.
//! Before each call of a model by the Antigravity CLI `hook` sends to that port the ids of the two
//! conversations, the number of the step to come and the directory, and after a tool call that
//! started a subagent or sent one a message the ids alone (`POST /v1/hooks/antigravity`). Of an
//! input that lacks what is read of it, the name of that member alone is sent. Taking the member
//! `tokenprobe` out of `hooks.json` ends that.
//! What cannot be sent is not written to the ledger instead.
//!
//! `listen` starts the program that is put at the path it was started by, so who can write there
//! decides what runs, as at every start by that path.
//!
//! When `listen` or `mcp` starts and once a day while they run, one of them connects to the releases
//! of tokenprobe on GitHub (`github.com`, and where it leads on to) and looks for a later version;
//! `tokenprobe update` does so when it is run. After an update of a program that the installer did not
//! put in place, `listen` does so once more without waiting for the day, as long as what is known is
//! of another version. The request names tokenprobe and its version, and nothing of the ledger or of
//! the user. GitHub sees what it sees of every download, such as the address it comes from. A version
//! that is fetched is used only when the list of its release is signed by a key that this program
//! holds, and the file is the one of that list. `tokenprobe update --off` ends what is done by itself,
//! and a build from source does none of it.
//!
//! The environment is read for the place of the ledger, by `rows`, `spans`, `fields`, `listen` and
//! `import` for that of the settings (`XDG_CONFIG_HOME`, else the home directory), by `listen` to
//! find `git` (`PATH`), by `hook` for whether a person is there
//! (`CLAUDE_CODE_SESSION_ATTENDED`), by `setup install` and `setup uninstall` for the place of
//! the settings and of the MCP servers of Claude Code and by `listen` for that of its session
//! records (`CLAUDE_CONFIG_DIR`, else the home directory) and of those of Codex (`CODEX_HOME`,
//! else the home directory), by `listen`, `mcp`, `hook`, `setup` and `update` for the path of the program (`PATH`),
//! by `listen` for a socket that is handed to it (`LISTEN_FDS` and what goes with it), and by
//! `listen`, `mcp` and `update` for the home directory (`HOME`)
//! and, in a test, takes them from (`TOKENPROBE_RELEASES`). What `curl` reads of it, such as a proxy,
//! holds for a look for a new version too. Of the MCP servers of Claude Code the one named
//! `tokenprobe` alone is looked at.
//!
//! # Compatibility
//!
//! `--ledger` names the ledger as it always did. That of `ledger.jsonl` is in `ledger.store` beside
//! it, so what was set up with such a path goes on to work.
//!
//! Up to 0.3.0 the ledger was that one file of JSON lines. There is no command to move it: each file
//! of the ledger takes its own part of it in when it is first used, and what an older program that
//! still runs adds there is taken in the next time. The file itself is never changed and never
//! removed. An older program does not see what this one keeps. Taking in the calls of a long one
//! takes a while; `import`, `rows`, `spans` and `report` finish it before they go on, and a label
//! does not wait for it.
//!
//! Programs of several versions use one ledger. A newer one adds tables, and columns that may be
//! empty, and an older one goes on beside it. A file in a form it would misread it refuses, says how
//! to install the latest, and goes on with the others.
//!
//! An earlier version refuses settings that name repositories (`[[repos]]`), and its `rows` and
//! `spans` stop at them. What `setup install` of an earlier version put in has no hook that sends the
//! place to `listen`: run it again, and it adds them. These hooks were checked with Claude Code
//! 2.1.358; what an earlier one makes of them is not known.
//!
//! `import` without `--repos` reads the settings, which earlier versions did not. When they cannot be
//! used, or no directory for them can be told, it stops before it reads a record.
//!
//! After an update a `listen` that runs goes over to the new program by itself, with its port open,
//! and there is nothing to start again. It goes on as the older one, and says why, when the new one
//! cannot read the ledger or does not know its arguments, and tries that one again later. The `mcp`
//! of an open session stays the older program until the session ends. On Windows `listen` too has to
//! be started again.
//!
//! A program that the installer put in place updates itself. The versions before stay beside the new
//! one, and `sh install.sh <version>` goes back to one; while a later one is the latest, the next look
//! goes over to that again unless `tokenprobe update --off` is set.
//!
//! The first line of the rows carries the version of their form. The file that carries a chart to
//! another ledger is refused when it has a member this program does not know.
//!
//! # Limitations
//!
//! - Claude Code, Codex and the Antigravity CLI are the agents read. Codex does not tell what its
//!   calls cost, and tokenprobe reads a cost of no output of the Antigravity CLI.
//! - No row of a tool call of the Antigravity CLI says which call asked for it. Of the later goes of
//!   a subagent of it no prompt is told. Without its hooks no row of it has a branch, a worktree or a
//!   repository, and no subagent is tied to what started it.
//!   With them a run that lost a hook has no place, and when nothing receives what they send the
//!   user is not told.
//! - Without the hooks of Codex, or while the user does not trust them there, a session that is at
//!   work comes into the ledger at the next start of `listen` or by an import, its calls have no
//!   branch, and its agent is not told to label. With them, the branch of a run is told when the run
//!   ends: one that is interrupted has none, and so has one that lost a hook.
//! - The agent of Codex is not held at its stop, and `setup install` is not there for it.
//! - A response of a version of Codex that gives it no id is no call. `import` and `listen` say how
//!   many records hold such responses.
//! - The row of a tool call of Codex says the run and the prompt that asked for it, and not the call.
//! - Records of Codex that were compressed are not read.
//! - Of the commits tool calls made, those the session record names are known, and no other: one
//!   made with `--quiet`, or whose output was sent elsewhere, is not named, and of several made by
//!   one tool call the first alone is. A row that names none does not say that none was made.
//! - A call made in the main checkout has a branch and no worktree. The name of a worktree is that
//!   of the directory right inside the one that holds the worktrees: of a worktree kept a level
//!   deeper, it is the name of the level between.
//! - A branch or a worktree can be given a name that another had before. The rows do not tell the
//!   two apart.
//! - The skill of a call is the one the session record names on it. The record can stop naming one
//!   while its work goes on, so what a skill cost is at least what the calls that name it cost. The
//!   calls of a subagent name the skill it was started in, and no tool call that loaded it: that
//!   one is on the way over `started_by` of their `run`.
//! - The work a call served is an estimate. A worktree a tool call only read counts as worked on,
//!   and so does one whose path stands in quoted text of a command, where a name with a space is
//!   read up to the space. A path written with a variable or a pattern names none. What follows a `<<` in quoted text of a command is sometimes not
//!   read. A default branch of another name than `main` or `master` is taken for a piece of work.
//! - The repository of the work is told only of the directories the settings or `import --repos`
//!   name. A repository inside one of them counts as that one unless it is named itself. A repository
//!   that is given another name, and one inside another that is named later, is two from then on for
//!   the calls that were imported under both: none is chosen for them.
//! - A repository that was given a wrong name keeps it on the calls that were seen under it: what
//!   was seen counts before the record, so an import after the correction does not change it.
//! - What is seen of a place is what `listen` receives from the hooks. The record alone says where a
//!   call was made when the hooks of all its tool calls were lost, and where a call asks for no tool
//!   and a hook of its run was lost. Settings of Claude Code that limit where hooks may send, or a
//!   sandbox, can keep the hooks from `listen`.
//! - After a run changed its directory or its branch, its last response has no place until its record
//!   is read, and has no branch where the worktree was on several and the record names none of them.
//!   A response that asks for several tool calls, the first of which moves, has no place of its own.
//! - Where a stop that was held is followed by a tool call that changes the branch, and the run is
//!   then interrupted, the last response can have the branch of before. In a run that was on several
//!   branches of one worktree, a branch of the record that is one of them is taken as it is, and can
//!   be the one before.
//! - A path that a call only read names its repository all the same. A call that stands in a
//!   worktree and reads files of another repository alone is taken for work on that one.
//! - Of a relative path in a command, the repository is told where a `cd` or a `-C` goes and where the
//!   path names a worktree, and not of other words.
//! - `label --no-tag` takes back the tags a person or an agent gave, and not those tokenprobe gives
//!   of the work a call served and of its repository. These are told from them by what they rest on
//!   (`from`).
//! - A label on an id that nothing told of is kept and waits, also when the id is a slip. `label`
//!   names the calls (`--call`) it is so of, unless the label is a record (`--record`); of the other
//!   ids, `report` and the last line of the rows count the labels that wait.
//! - `rules set` puts the rules of the file in place of all those before, the ones tokenprobe
//!   provides too.
//! - The events sent while `listen` is not running do not come again: what only they say of a
//!   call is not recovered. Neither are the last few that `listen` received before the machine lost
//!   its power.
//! - The `list` line is what the tokens cost at the public prices for standard speed and global
//!   routing. What else changes a price (fast mode, a batch, a region, a fee for a search) is not in
//!   it, and neither is a discount or a subscription. A model that is not on the list, as
//!   those no longer offered are not, or a day before its first price there, has none.
//! - `spans` has the reported cost alone. The other lines of cost are on the rows.
//! - A name or an id you write into a tag, an account or a group yourself is of that field: denying
//!   `branch` does not take a branch out of a tag you gave. Where `call` is denied, a span still has an
//!   id made of that of the call: who knows the id of a call can tell its span.
//! - The reported cost and the purpose of a call come with the events only; the row of a call
//!   `listen` did not see has `null` for both.
//! - Until the record of a subagent is read, its calls are taken for work on the prompt it was
//!   started in, as the hook tells it, and `way` on their rows says so. One that answers a later
//!   message of the session is then under the wrong prompt until that. Without the hook they have no
//!   prompt before it. What a prompt that a finished tool call began goes on from, the records alone
//!   say. `listen` reads them a moment after an event of the session, and `import` when it is run.
//! - What is written to a record after the last event of its session, and later than `listen` looks a
//!   second time, waits for the next message of that session or the next start of `listen`.
//! - `listen` finds the records by its own `CLAUDE_CONFIG_DIR`. Those of a Claude Code that was given
//!   another directory it does not read: it counts at its stop the sessions that had events and no
//!   record.
//! - The calls of a session that sends no events come into the ledger too, when `listen` starts the
//!   next time.
//! - Of a subagent that begins with a copy of the conversation before it, and whose record does not
//!   hold the tool call that started it, no row says what its calls answer.
//! - `rows`, `spans` and `report` read all there is, so a long ledger makes them slower.
//! - A new version is looked for only while `listen` or `mcp` runs. It takes `sh`, `curl`, `tar` and
//!   the `ssh-keygen` of OpenSSH; `listen` says when one is missing, and `mcp` says nothing.
//! - A version that cannot read the ledger, while the one in use can, is not tried again by itself.
//!   Name it to the installer, or wait for the next one.
//! - tokenprobe does not update itself on Windows.
//! - Hooks are not offered on Windows: `setup` writes none there, and `setup install` refuses.
//! - Where no person is there, as in a run by a program, the agent is not held at its stop, so a
//!   message can be left without an account. Where one is, it is held once and no more.
//! - A version of Claude Code that does not take `additionalContext` at a stop yet does not hold the
//!   agent there.
//! - A message that is interrupted before its label is asked for again at the next message of the
//!   session: the last three without an account, of the last day. One that no other message follows
//!   stays without, and so does one whose calls came to the ledger by nothing yet.
//! - `label` says that an estimate does not hold where the other account is on the same subject. That
//!   one on a call gives way to the account of its prompt is seen on the rows alone.
//! - A file of the ledger that is damaged stops the commands that need it, which say what it held
//!   and what to do; the others go on. Calls come back when their record is imported again; labels,
//!   charts and rules do not.
//! - What of an older ledger of JSON lines cannot be read is passed over, and `rows`, `spans` and
//!   `report` name the line. A version of a chart that follows a lost one is passed over too.
//! - `report` shows what the ledger keeps. The files and directories that could not be read, the
//!   files that were gone, the lines still being written and what was passed over, such as a
//!   response without an id, are said only by the `import` that met them, and by `listen`, which
//!   counts them at its stop as each record was read last.
//! - The file and the line of a record that could not be read are said by `import` alone, on standard
//!   error: the ledger keeps no path, and `listen` says the reason without one.

pub mod adapters;
mod branch;
mod command;
mod hook;
mod labelling;
mod listen;
mod mcp;
pub mod records;
mod settings;
mod setup;
pub mod store;
mod system;
mod taking;
mod update;
mod view;

pub use view::rows::member_key;

use std::error::Error;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::LazyLock;

use clap::builder::PossibleValue;
use clap::{Parser, Subcommand, ValueEnum};
use tokenprobe_core::app::stopped::Stopped;

use adapters::{Agent, Hooked};

use command::chart::ChartArgs;
use command::group::GroupAction;
use command::label::LabelArgs;
use command::prices::PricesArgs;
use command::rules::RulesArgs;

type Outcome<T> = Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(
    name = "tokenprobe",
    version = system::VERSION,
    about = "Label every call with one account and any tags, and write the rows"
)]
struct Cli {
    /// The ledger. Without it, `tokenprobe/ledger.jsonl` where this platform keeps the data of
    /// programs. It is kept in the directory `ledger.store` beside that path.
    #[arg(long, env = "TOKENPROBE_LEDGER", value_name = "FILE")]
    ledger: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

/// An agent, as `--for` names it.
impl ValueEnum for Agent {
    fn value_variants<'a>() -> &'a [Agent] {
        &Agent::ALL
    }

    fn to_possible_value(&self) -> Option<PossibleValue> {
        Some(PossibleValue::new(self.typed()).help(self.title()))
    }
}

/// An agent that runs hooks, as `--for` of `hook` names it: as the agent it is.
impl ValueEnum for Hooked {
    fn value_variants<'a>() -> &'a [Hooked] {
        static ALL: LazyLock<Vec<Hooked>> =
            LazyLock::new(|| Agent::ALL.into_iter().filter_map(Agent::hooked).collect());
        &ALL
    }

    fn to_possible_value(&self) -> Option<PossibleValue> {
        self.agent().to_possible_value()
    }
}

#[derive(Subcommand)]
enum Command {
    /// Keep the calls of the session records below a path, those of Claude Code and of Codex.
    /// Doing it again adds nothing.
    ///
    /// While another process holds a file of the ledger it waits, and says nothing meanwhile. It
    /// gives up after some minutes; what it took in until then stays.
    Import {
        /// A session record (`.jsonl`), or a directory: every record below it is read.
        path: PathBuf,
        /// Which directory is which repository, for the rows to say which one a call worked for: a
        /// JSON list of `{"repo": "acme/demo", "path": "/work/demo"}`. It takes the place of the
        /// `[[repos]]` of the settings for this import alone; without it those are read. No path is
        /// kept. Importing again with it adds the repositories for the calls that are there.
        #[arg(long, value_name = "FILE")]
        repos: Option<PathBuf>,
    },
    /// Receive the events Claude Code and the Antigravity CLI send while they work, until it is
    /// stopped. Those of Claude Code say what a call was for and what it cost, which its session
    /// records do not. Of the Antigravity CLI no record is read.
    ///
    /// After an event of Claude Code it reads what was added to the session records of that
    /// session, and when it starts, what was added while it did not run. The records are those of
    /// this machine, in the directory `CLAUDE_CONFIG_DIR` names, else in `.claude` of the home
    /// directory. `import` is for
    /// those of before. At its start it reads the records of Codex in the same way, in the
    /// directory `CODEX_HOME` names, else in `.codex` of the home directory. With the hooks
    /// `setup --for codex` writes, it reads on in those of a session that is at work too.
    ///
    /// When another program is put at the path it was started by, as an update does, it goes over
    /// to that one by itself, once that one passed `--check`. One that fails it is tried again
    /// later. The process and the port stay the same. On Windows it has to be started again.
    Listen {
        /// The port of this machine to listen on; zero for any that is free. A socket handed on by
        /// a service manager (`LISTEN_FDS`) is used in its place.
        #[arg(long, default_value_t = listen::PORT)]
        port: u16,
        /// Only see whether it could start: read the ledger as a start does, and end. It receives
        /// nothing, and does not look at the port. A running `listen` asks a new program so.
        #[arg(long)]
        check: bool,
    },
    /// Write what to set so that Claude Code sends its events, has the tool `label` and has its
    /// agent label every message; or set it (`install`), or take it out again (`uninstall`). With
    /// `--for codex`, write what to set in Codex, and with `--for antigravity` what to set in the
    /// Antigravity CLI; `install` and `uninstall` are not there for these yet.
    Setup {
        /// The port `listen` is given.
        #[arg(long, default_value_t = listen::PORT)]
        port: u16,
        /// The agent that is set.
        #[arg(long = "for", value_enum, default_value_t = Agent::ClaudeCode, global = true)]
        agent: Agent,
        #[command(subcommand)]
        action: Option<setup::Action>,
    },
    /// Answer an event of Claude Code, of Codex or of the Antigravity CLI on standard input, so that
    /// its agent labels every message. The settings `setup` writes run it; it is not for hand use.
    Hook {
        /// The port `listen` is given, to say when it does not run, and to send it what the hooks of
        /// Codex and of the Antigravity CLI tell.
        #[arg(long, default_value_t = listen::PORT)]
        port: u16,
        /// The agent that runs it.
        #[arg(long = "for", value_enum, default_value_t = Hooked::ClaudeCode)]
        agent: Hooked,
    },
    /// Show, choose or change the charts of accounts. The one tokenprobe provides is used until
    /// another is chosen.
    Chart(ChartArgs),
    /// Show the groups, or say which tags one gathers.
    Group {
        #[command(subcommand)]
        action: GroupAction,
    },
    /// Show the rules that give an account where no label did, or put others in place. Those
    /// tokenprobe provides are asked until then.
    Rules(RulesArgs),
    /// Show the prices the lines of cost are worked out from, or register others as a line of
    /// their own. The public list prices are there from the start.
    Prices(PricesArgs),
    /// Put an account and tags on calls, tool calls, subagents, prompts and sessions, or take them back. All of it is
    /// kept, or none.
    Label(LabelArgs),
    /// Serve the tool `label`, which an agent labels its own work with while it works, over the
    /// Model Context Protocol on standard input and output. What it gives reaches the rows once
    /// the hook, an event `listen` receives, or the record of the session, when it is read, tells
    /// where the tool call that gave it was made.
    Mcp,
    /// Show the state of the intake: the calls and the inputs that could not be read, and what is
    /// left without an account. No token and no cost is added up. The files that could not
    /// be read or were gone, the lines still being written and what was passed over are said only by
    /// `import`, when it runs, and by `listen`, when it stops.
    Report,
    /// Write a JSON line for each call, with its tokens and its labels, and one for each tool call
    ///
    /// The first line says how to read the others, and the last how many there are. The calls of
    /// the sessions that hang together stand together, with their tool calls after them. Give the
    /// lines to the tools you choose. These are all the fields:
    ///
    /// - row, call, tool_call, session, prompt: what the row is of, by the ids the provider gave
    /// - client: the program that made the call, or asked for the tool call
    /// - at, model, purpose: when the call was made, with which model, and what for
    /// - serves: the `prompt` it was made for, the `way` that led to it (the `records`; the `start`
    ///   of the subagent while no record of its calls is read; or a `form` that is no record),
    ///   `through` which subagents, the prompts that one is `continued` from, and the `strength` of
    ///   that; or why it is not told (`stopped`), and `at` which subagent
    /// - run: main, or the subagent: its id (`agent`), its `name`, and the tool call it was
    ///   `started_by`, with `started_by_strength` when that only seems so; or why it cannot be said
    ///   which it is (`untold`)
    /// - asked_by, tool: the call that asked for the tool call, and the name of the tool
    /// - skill: its `name`, and the tool call it was `loaded_by`
    /// - branch, worktree, repo: the names of where the call was made, as seen while it was made,
    ///   else as the session record says; none where that is not told, or two that count the same
    ///   differ
    /// - work: the piece of work it served: `worktree` or `branch`, `repo`, what that `rests_on`, the
    ///   `prompt` that told of it, and its `strength`; or `several`
    /// - made: the hash of each `commit` the tool call made, and `how`
    /// - tokens: `input`, `output`, `cache_read`, `cache_write`, and `cache_write_split` by lifetime
    ///   (`five_minutes`, `one_hour`)
    /// - costs, reported_cost: on each line of cost the amount (`usd`), or why there is none
    ///   (`absent`); and what the provider reported
    /// - account: its `id`, the names on its `path`, whether it is `retired`, what was named when it
    ///   was given (`given_as`: `chart`, `version`, `account`), its `from` and its `strength`; or why
    ///   there is none (`unlabelled`), with the `chart`, the `rule` or the `field` that says so
    /// - tags, groups: each `tag` with its `from`, and the names of the groups
    /// - received: told of `by` events, records or both; whether records never tell of such a call
    ///   (`never_recorded`); the `differences`, each with its `field`, and what was `said` on which
    ///   `path`, with the `value`; and the other sessions it is `copied_in`
    /// - not_offered: by the member, why the agent of the row does not offer what the row has no
    ///   value for there: not_told, no_id or not_read; left out where there is nothing to say
    ///
    /// `from` is what gave an account or a tag, `by` whom and `at` what time: a `label`, with what it
    /// is `on` (`on_id`), the tool call it was `made_with`, and that it `corrects` an account that was
    /// given before (label --correct); a `rule` of the `rules`, and `when` it holds (`model`, `agent`,
    /// `purpose`); the account a tag is `of`; or the `work`.
    ///
    /// No text of a prompt, no command and no path of this machine is among them. What you write
    /// yourself, such as a tag, stands there as you wrote it.
    ///
    /// Which of the fields a tool is handed is yours to choose, for each destination, in the file
    /// `tokenprobe/settings.toml` where this platform keeps the settings of programs
    /// (`XDG_CONFIG_HOME` names the directory on Linux):
    ///
    ///     [export.default]
    ///     deny = ["worktree"]
    ///
    ///     [export.dashboard]
    ///     allow = ["call", "session", "at", "account", "cost*"]
    ///
    /// Without `allow` it is every field, and an empty one is none; `deny` is taken from that. A field
    /// that is left out is so wherever its value stands, also in `work` and in the tags tokenprobe
    /// makes of it, and the first line names it in `left_out`. `row` is always written. The command
    /// `fields` shows what would be handed over.
    #[command(verbatim_doc_comment)]
    Rows {
        /// The destination the rows are for, as the settings name it. Without it, `default` when they
        /// have one, else every field is handed over.
        #[arg(long = "for", value_name = "NAME")]
        destination: Option<String>,
    },
    /// Write a span of the OpenTelemetry GenAI conventions for each call, a JSON line of OTLP each,
    /// with its labels. It writes them to standard output, for a tool that sends them on. The settings
    /// that `rows --help` tells of say which fields they are made with; `at` has to be one.
    Spans {
        /// The destination the spans are for, as the settings name it. Without it, `default` when they
        /// have one, else every field is handed over.
        #[arg(long = "for", value_name = "NAME")]
        destination: Option<String>,
    },
    /// Show for each field of the rows whether the settings hand it over, and what it is.
    Fields {
        /// The destination, as the settings name it. Without it, `default` when they have one, else
        /// every field is handed over.
        #[arg(long = "for", value_name = "NAME")]
        destination: Option<String>,
    },
    /// Look for a later version now, and go over to it when the installer of tokenprobe put this one
    /// here
    ///
    /// `listen` and `mcp` do so by themselves, when they start and while they run, once a day. The
    /// version is fetched from the releases of tokenprobe on GitHub, and goes into use when it is
    /// signed by a key of tokenprobe, starts, and can read the ledger; else the one in use stays.
    /// The request names tokenprobe and its version, and nothing of the ledger or of you. Of a
    /// program that `cargo` installed, a later version is named and nothing is changed; for a build
    /// from source nothing is looked for. Not on Windows.
    Update {
        /// Have `listen` and `mcp` look for none by themselves from now on, and fetch none.
        #[arg(long, conflicts_with = "on")]
        off: bool,
        /// Have them look by themselves again.
        #[arg(long)]
        on: bool,
    },
}

/// What the program does: it reads its arguments and does what they say.
pub fn main() -> ExitCode {
    let cli = Cli::parse();
    let output_only = cli.command.only_writes_out();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of the output has what it wanted (`| head`).
        Err(error) if output_only && is_closed(error.as_ref()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tokenprobe: {error}");
            ExitCode::FAILURE
        }
    }
}

impl Command {
    /// Whether the command does nothing but write out, so that it is done when no one reads on. Each
    /// is named here and in the types of its actions: a new one says it before it compiles.
    fn only_writes_out(&self) -> bool {
        match self {
            Command::Rows { .. }
            | Command::Spans { .. }
            | Command::Fields { .. }
            | Command::Report => true,
            Command::Setup { action, .. } => action.is_none(),
            Command::Chart(args) => args.only_writes_out(),
            Command::Group { action } => action.only_writes_out(),
            Command::Rules(args) => args.only_writes_out(),
            Command::Prices(args) => args.only_writes_out(),
            Command::Import { .. }
            | Command::Listen { .. }
            | Command::Hook { .. }
            | Command::Label(_)
            | Command::Mcp
            | Command::Update { .. } => false,
        }
    }
}

/// Whether a command stopped because no one reads what it writes.
fn is_closed(error: &(dyn Error + 'static)) -> bool {
    let error = match error.downcast_ref::<Stopped>() {
        Some(Stopped::Output(failed)) => failed.0.downcast_ref::<io::Error>(),
        _ => error.downcast_ref::<io::Error>(),
    };
    error.is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe)
}

fn run(cli: Cli) -> Outcome<()> {
    let ledger = system::ledger_of(cli.ledger);
    // Before anything that can fail: the hook never fails the command.
    if let Command::Hook { port, agent } = cli.command {
        hook::run(ledger, port, agent);
        return Ok(());
    }
    let ledger = &ledger?;
    match cli.command {
        Command::Import { path, repos } => command::import::run(ledger, &path, repos.as_deref()),
        Command::Listen { check: true, .. } => listen::check(ledger),
        Command::Listen { port, check: false } => listen::run(ledger, port),
        Command::Setup {
            port,
            agent,
            action,
        } => setup::run(ledger, port, agent, action),
        // Answered above.
        Command::Hook { .. } => Ok(()),
        Command::Chart(args) => command::chart::run(ledger, args),
        Command::Group { action } => command::group::run(ledger, action),
        Command::Rules(args) => command::rules::run(ledger, args),
        Command::Prices(args) => command::prices::run(ledger, args),
        Command::Label(args) => command::label::run(ledger, args),
        Command::Mcp => {
            update::begin(ledger, None);
            Ok(mcp::serve(ledger, io::stdin().lock(), io::stdout().lock())?)
        }
        Command::Update { off, on } => update::run(
            ledger,
            match (off, on) {
                (true, _) => update::Action::Off,
                (false, true) => update::Action::On,
                (false, false) => update::Action::Update,
            },
        ),
        Command::Report => command::report::run(ledger),
        Command::Rows { destination } => command::rows::run(ledger, destination.as_deref()),
        Command::Spans { destination } => command::spans::run(ledger, destination.as_deref()),
        Command::Fields { destination } => command::fields::run(destination.as_deref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_says_whether_it_only_writes_out() {
        let of = |line: &str| {
            let words = ["tokenprobe"].into_iter().chain(line.split(' '));
            let cli = Cli::try_parse_from(words).expect("a command");
            cli.command.only_writes_out()
        };
        for line in [
            "rows",
            "spans",
            "rows --for a",
            "spans --for a",
            "fields",
            "report",
            "setup",
            "chart all",
            "chart list",
            "chart export",
            "group list",
            "rules list",
            "prices list",
            "prices show list",
        ] {
            assert!(of(line), "{line}");
        }
        for line in [
            "import a",
            "listen",
            "setup install",
            "setup uninstall",
            "hook",
            "mcp",
            "label --by me --call r1 --account fix",
            "chart copy mine",
            "chart add review",
            "group set a #b",
            "rules set a",
            "prices set a b",
        ] {
            assert!(!of(line), "{line}");
        }
    }
}
