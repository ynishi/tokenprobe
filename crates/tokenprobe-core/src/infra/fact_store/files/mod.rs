//! The ledger as files: one JSON document per observation, mark, sighting,
//! correction, session label and prompt submission, in one directory.
//!
//! [`FileLedger`] implements the eight storage ports of the ledger,
//! [`FactStore`], [`DifferingLog`], [`UnreadableLog`],
//! [`MarkStore`](crate::app::ports::hook::MarkStore),
//! [`SightingStore`](crate::app::ports::hook::SightingStore),
//! [`CorrectionStore`](crate::app::ports::CorrectionStore),
//! [`LabelStore`](crate::app::ports::LabelStore) and
//! [`SubmissionStore`](crate::app::ports::SubmissionStore), over a directory
//! that holds nothing else of the ledger's: the observations are the record, and
//! everything worked out from them can be rebuilt (REQ-7, REQ-34, ADR-38,
//! ADR-40). Nothing is sent anywhere (REQ-35). It implements the ports of work
//! ([`WorkStore`](crate::app::ports::work::WorkStore)) and of the records of tool
//! calls, run starts and instructions
//! ([`ToolCallStore`](crate::app::ports::tie::ToolCallStore),
//! [`RunStartStore`](crate::app::ports::tie::RunStartStore),
//! [`InstructionStore`](crate::app::ports::tie::InstructionStore)), and the port
//! of work placements and declarations
//! ([`PlacementStore`](crate::app::ports::placement::PlacementStore)) and that of
//! charts of accounts ([`ChartStore`](crate::app::ports::chart::ChartStore)) as
//! well.
//!
//! # Layout
//!
//! ```text
//! <dir>/
//!   ledger.json                                   the marker: {"v":1}, {"v":2} once a prompt
//!                                                 submission is kept, or {"v":3} once a
//!                                                 chart is; see Format
//!   raise.lock                                    made by the first raise of the marker;
//!                                                 empty, and never removed
//!   facts/v1/<path>/<hh>/<digest>.json            one observation, written once
//!   differing/v1/<path>/<digest>/<fact digest>.json
//!                                                 one differing observation
//!   unreadable/v1/<input digest>.json             one unreadable input, written once
//!   marks/v1/first/<hh>/<key digest>.json         the first mark of a key, written once
//!   marks/v1/apart/<key digest>/<mark digest>.json
//!                                                 a later mark of the key, set apart
//!   sightings/v1/first/<hh>/<identity digest>.json
//!                                                 the first sighting of an identity
//!   sightings/v1/apart/<identity digest>/<content digest>.json
//!                                                 a later sighting of the identity
//!   corrections/v1/<hh>/<key>.json               one correction of a link, written once
//!   labels/v1/<hh>/<key>.json                    one label of a session, written once
//!   prompts/v1/<hh>/<name>.json                  one prompt submission, written once
//!   stamps/v1/<hh>/<name>.json                   one prompt stamp, written once
//!   work_marks/v1/<hh>/<key>.json                one work mark of a scope, written once
//!   tool_call_ties/v1/<hh>/<name>.json           the hook's tie of a tool call, written once
//!   tie_disputes/v1/<hh>/<dispute>.json          a later tie of the key that is not equal
//!   transcript_tool_uses/v1/<hh>/<name>.json     a transcript's line of a tool call
//!   tool_use_disputes/v1/<hh>/<dispute>.json     a later one of the key that is not equal
//!   run_starts/v1/<hh>/<name>.json               the start of a subagent's run
//!   run_start_disputes/v1/<hh>/<dispute>.json    a later one of the key that is not equal
//!   call_instructions/v1/<hh>/<name>.json        the instruction a call answers
//!   call_instruction_disputes/v1/<hh>/<dispute>.json
//!                                                a later one of the key that is not equal
//!   work_placements/v1/<subject>/<key>.json      one work placement of a prompt or a call,
//!                                                written once
//!   work_placement_keys/v1/<hh>/<name>.json      the key a sender gave a placement, written once
//!   work_declarations/v1/<hh>/<name>.json        one declaration of a piece of work, written once
//!   work_tool_calls/v1/<hh>/<name>.json          the session of a call of tokenprobe's tools,
//!                                                named by the id of the call alone (ADR-112)
//!   work_tool_call_disputes/v1/<hh>/<dispute>.json
//!                                                a later one of the id that is not equal
//!   charts/v1/<chart>/<key>.json                 one version of a chart of accounts, written
//!                                                once, in the directory of the chart's id
//!   chart_uses/v1/<key>.json                     one choice of the chart that is used
//!   workspace/v1/workspace.json                  the workspace the charts made here belong to
//!
//!   <path>    "event" or "transcript": the path the observation came from
//!   <digest>  lowercase hex SHA-256 of ObservationKey::canonical() (UTF-8)
//!   <name>    lowercase hex SHA-256 of the session id, a line break and the prompt id
//!   <hh>      the first two characters of the digest in the name
//!   <fact digest>   lowercase hex SHA-256 of the bytes of the `fact` member of the
//!             record, as it is written (the id, the time and the adapter of the
//!             receipt are not in it)
//!   <input digest>  lowercase hex SHA-256 of the bytes of the input
//! ```
//!
//! The digests of a mark and of a sighting are defined under
//! [Marks and sightings](#marks-and-sightings), the key of a correction under
//! [Corrections](#corrections), the key of a label under [Labels](#labels), the
//! name of a prompt submission under [Prompt submissions](#prompt-submissions),
//! and the names of the records of tool calls, run starts and instructions and
//! of their disputes under
//! [Records of tool calls, run starts and instructions](#records-of-tool-calls-run-starts-and-instructions),
//! and the names of the work placements, their keys and the work declarations
//! under
//! [Work placements, their keys and work declarations](#work-placements-their-keys-and-work-declarations),
//! and those of the charts under
//! [Charts, their choices and the workspace](#charts-their-choices-and-the-workspace).
//!
//! `ledger.json` is the marker of the ledger. It holds the format of the ledger
//! and nothing else (see [Format](#format) and [Opening](#opening)); a directory
//! is a ledger when it has the marker. `raise.lock` sits beside it at the root,
//! which no walk lists: every walk starts at the root of one kind.
//!
//! Inside `facts/v1`, `differing/v1`, `unreadable/v1`, `sightings/v1`,
//! `corrections/v1`, `labels/v1` and `prompts/v1` nothing
//! is skipped silently. At the two directory levels of the first two every entry
//! must be a directory (`unreadable/v1` has only the file level, and
//! `corrections/v1`, `labels/v1` and `prompts/v1` one directory level, `<hh>`);
//! `sightings/v1`
//! has the two directories `first` and `apart` and the two levels below them. At
//! the file level every entry must be a regular file named `*.json` (a document),
//! or a regular file named `.tmp-*` (a write in flight, or what a crash left:
//! readers ignore it, and nothing in the ledger removes it). The files a file
//! manager or an archive tool leaves in a directory are passed over in every
//! one, as a temporary file is, whatever kind of entry they are: `.DS_Store`,
//! any name that begins with `._` and `Thumbs.db` (one function names them). Anything else (a
//! symlink, another kind of file, any other name, a name that is not UTF-8) is
//! reported as [`StoreError::Unreadable`] naming it, because a ledger that
//! quietly walked past an entry could give a figure without a fact it should have
//! counted. A directory of the layout that is not there has no entry: a reader
//! finds nothing in it and does not fail. `marks/v1` is not walked: a mark is
//! looked for by its name.
//!
//! # Write path
//!
//! ```text
//! put(observation, envelope)
//!   create the slot's directories, syncing the parent of each new one
//!   serialize ──> .tmp-<name> in the destination directory
//!                   write_all, sync_all
//!                       │
//!                 hard_link(.tmp-<name>, <digest>.json)
//!                       │
//!        ┌──────────────┴───────────────┐
//!   linked: sync the directory     AlreadyExists: remove .tmp-<name>
//!           remove .tmp-<name>             sync the directory
//!           ──> Created                    read the file there
//!                                          ──> Exists(stored)
//! ```
//!
//! The name of a temporary file is new to each write: it begins with the digest
//! of the document (the digest of the fact for a differing record),
//! and goes on with the process id and a counter of the process. A file of that
//! name that is already there, left by a process of the same id that crashed, is
//! not the writer's own and is left as it is; the counter goes on until a name is
//! free. So only the last hard link decides whether a document is already there:
//! no other writer's temporary file, and none a crash left, is ever taken for it,
//! and a temporary file that stays is never read and stops no write.
//!
//! A `.tmp-<name>` that is already gone when it is removed was removed from
//! outside the ledger: the document is in place, so that is what was asked and it
//! is not an error. The directory is synced in both branches so that a writer
//! that lost the race never reports a fact that is not durable.
//!
//! `record` follows the same sequence for a file under `differing/`. The name of
//! the final file is the digest of the received observation's fact (ADR-98), so
//! the same difference received again (a session forked twice, a transcript
//! imported again) is a success that keeps one record: one link creates it, and
//! every other finds it there and is told [`RecordOutcome::AlreadyThere`], which
//! the use case counts as the same (ADR-85, ADR-97). Two differences in one key
//! are two records, as their facts are.
//!
//! `record` of an unreadable input follows it too, with the digest of the input
//! as the name of the final file. Only a final file that is already there means
//! the input was recorded: the same input recorded twice keeps the first record
//! and is a success (ADR-42).
//!
//! The marker `ledger.json` is written the same way, once, by a writing open. It
//! is rewritten only to raise it, by the first write of a kind of a later format;
//! [Format](#format) says how, and the write path of that kind has one step more
//! before its file:
//!
//! ```text
//! put_submission(submission, adapter)
//!   marker below the format of the kind? ─ no ─> (nothing more)
//!                          yes ─> raise the marker under the lock of raise.lock
//!                                 (a refused lock fails the put: nothing is written)
//!   write the file as above
//! ```
//!
//! # Read path
//!
//! ```text
//! all()       walk facts/v1 ──> read, map every document, whatever its session
//!                           ──> order by canonical key
//!                           ──> the observations, and the damaged files beside
//! received()  walk differing/v1 ──> read, map and check EVERY record
//!                           ──> the observations, each record once, and the
//!                               damaged files beside
//! count()     list unreadable/v1 ──> read, map and check EVERY record
//!                           ──> the number of records of each session, and of
//!                               no session that could be told
//! mark(key)   look at the one name of the key ──> none | not a file | read and check
//! sightings() walk sightings/v1 ──> read, map and check EVERY first and later one
//!                           ──> each first one with the later ones of its identity,
//!                               and the damaged files beside
//! corrections() walk corrections/v1 ──> read, map and check EVERY correction
//!                           ──> each with its key, and the damaged files beside;
//!                               whether they make one chain is not the store's
//!                               to say
//! labels()    walk labels/v1 ──> read, map and check EVERY label, in the same way
//! submissions() walk prompts/v1 ──> read, map and check EVERY submission, in the same
//!                           way; a ledger of format 1 has none
//! tool_call_records(), run_starts(), call_instructions()
//!             walk the records and their disputes ──> read, map and check EVERY
//!                           file ──> the records by key, the keys disputed, and the
//!                               damaged files beside; a ledger of format 1 has none
//! placements() walk work_placements/v1 ──> read, map and check EVERY placement
//!                           ──> each with its key, and each file that could not be
//!                               read with the name of its subject's directory
//! sent_key(key) look at the one name of the key ──> none | not a file | read and check
//! declarations() walk work_declarations/v1 ──> read, map and check EVERY
//!                           declaration ──> the declarations, and the damaged files
//! chart(id)   list charts/v1/<id> ──> read, map and check EVERY version ──> none | the
//!                           chart | an error when one of them cannot be read
//! uses()      list chart_uses/v1 ──> every choice, or an error when one cannot be read
//! workspace() look at the one name ──> none | not a file | read and check
//! ```
//!
//! A document is accepted only under the name of what it holds: a fact file
//! under the directory and digest of its key, a differing record under the
//! directory of its key and the name `<the digest of its fact>.json`, an
//! unreadable-input record under `<its digest>.json`, and the files of marks and
//! sightings under the names [Marks and sightings](#marks-and-sightings) gives,
//! a correction under the name [Corrections](#corrections) gives, and a prompt
//! submission under the name [Prompt submissions](#prompt-submissions) gives.
//!
//! A file that cannot be read (cut short, not JSON, of an unknown version, a
//! value the domain refuses, under another name, or one the system refuses to
//! read) costs the one fact, differing record, sighting, correction or label it
//! held, and not the read: it is returned beside what was read as a
//! [`DamagedFile`], by its path below the ledger and the reason, and the walk
//! goes on (ADR-85, REQ-31). A stray entry and a directory that cannot be listed
//! still fail the read. A damaged record of an unreadable input is counted as an
//! unreadable input of no session that could be told.
//!
//! # Invariants
//!
//! - A fact file is written once and never rewritten: it appears under its name
//!   by a hard link of a complete, synced file, and no step renames or opens an
//!   existing fact file for writing. A reader sees a complete file or none.
//! - There is one fact file per key. Of several writers of the same key, the
//!   file system lets exactly one link succeed, so no lock is needed between
//!   them or between processes (ADR-38). The others get [`PutOutcome::Exists`].
//!   The one lock of the ledger, `raise.lock`, is taken to raise the marker and
//!   for nothing else: writing a fact takes none.
//! - The digest is only a file name, there so that ids of any length and
//!   characters make a name every file system accepts. It never decides whether
//!   two facts are the same: [`FactStore`] says where that is decided (REQ-2).
//! - A differing observation is kept whole, apart from the facts, with the id of
//!   the observation it differs from and the fields in which it differs. It is
//!   never merged into a fact file (ADR-40, ADR-43). There is one record per
//!   fact: the same difference received again is the record that is there, with
//!   the id and the time of the first receipt (ADR-85, ADR-98).
//! - An unreadable input is kept as a record of its digest, its size, why it was
//!   refused, when, and the session it belonged to when that could be told, and
//!   never as its bytes (ADR-42); there is one record per digest, whichever copy
//!   was recorded first.
//! - The marker is written by a writing open and rewritten only to raise it,
//!   under the lock of `raise.lock`, before the first fact of a kind of the
//!   raised format. A raise never lowers it, and a writer that finds the marker
//!   at or above the format of its kind takes no lock.
//! - The marker is the highest format among the kinds this build reads, and a
//!   ledger of a later format is refused, never read short (ADR-85, ADR-101).
//! - A mark and a sighting are written once and never rewritten, in the same way,
//!   and a later one that differs is kept whole beside the first, never in its
//!   place (ADR-38, ADR-43, ADR-71). The store never compares two of them: it
//!   names a file by what the domain says identifies the value, and that is all.
//! - A correction is written once and never rewritten, in the same way, under a
//!   name made from its commit and the correction it follows, so of two writers
//!   that follow one correction the file system lets one succeed and the other is
//!   returned the one kept. The store never compares them, and does not say
//!   whether the corrections of a commit are one chain (ADR-38, ADR-78). A
//!   session label is written and read in the same way, named by its session
//!   and the label it follows.
//! - Every file is read back through checked mappers, and a file that cannot be
//!   read is never skipped silently: it is returned as a damaged file beside what
//!   was read, so that the figures made from it say what they lack.
//!
//! # File format, version 1
//!
//! A file is one UTF-8 JSON object. `v` is the version of the format; a file of
//! another version is reported, never guessed at. An object refuses members it
//! does not list, and an attribute name that appears twice is refused. A count
//! is an unsigned 64-bit JSON integer (a reader that holds JSON numbers as
//! doubles loses precision above 2^53, so such a reader must not be used to
//! rewrite these files), a time is a signed 64-bit integer count of nanoseconds
//! since the Unix epoch, and an id is a string. An observation id is written and
//! read only in its canonical form: hyphenated, lowercase.
//!
//! A fact file:
//!
//! ```text
//! {"v":1, "id":"<uuid>", "received_at":<i64>,
//!  "adapter":{"name":"…","version":"…"},
//!  "fact":{…}}
//! ```
//!
//! A differing record has the same members, with `id`, `received_at`, `adapter`
//! and `fact` describing the received observation, and two more:
//! `"stored_id":"<uuid>"`, the id of the observation it differs from, and
//! `"differing_fields":["tokens",…]`, at least one of `key`, `session`, `run`,
//! `prompt`, `model`, `occurred_at`, `tokens`, `cache_write_split`,
//! `reported_cost`, `attributes`, in the order the fields are declared. Its file
//! is named by the SHA-256 of the bytes of its `fact` member, as written.
//!
//! An unreadable-input record is
//!
//! ```text
//! {"v":1, "digest":"<64 lowercase hex>", "size":<u64>, "reason":"…",
//!  "received_at":<i64>, "adapter":{"name":"…","version":"…"},
//!  "session_id":"…"}
//! ```
//!
//! where `digest` is the SHA-256 of the input's bytes, `size` their number and
//! `reason` says what was wrong with the input without quoting it. Nothing of
//! the input itself is written. `session_id`, the last member, is written only
//! when the session the input belonged to could be told (the session of the file
//! a line was read from, or the session a hook input or an event still names);
//! a record without it, and every record written before it existed, is of no
//! session that could be told, and is read as such.
//!
//! The marker file `ledger.json` is `{"v":1}`, `{"v":2}` once a prompt
//! submission is kept, or `{"v":3}` once a chart is: the format of the ledger (see [Format](#format)) and
//! nothing else. Its `v` is not the `v` of the files of the kinds, which stays 1
//! for every kind. The files `ledger-v1.json`, `ledger-v2.json` and `ledger-v3.json` under the
//! crate's `tests/golden/` hold them, and a test compares each with what the code
//! writes.
//!
//! The members of `fact`, in this order:
//!
//! ```text
//! "key"                {"path":"event","request_id":"…"}
//!                      {"path":"transcript","message_id":"…","request_id":"…"}
//! "session_id"         "…"
//! "run"                {"kind":"main"}
//!                      {"kind":"agent","id":"…","parent":{"kind":"main"}}
//!                      {"kind":"agent","id":"…","parent":{"kind":"agent","id":"…"}}
//! "prompt_id"          a value that may be absent, holding a string
//! "occurred_at"        a value that may be absent, holding a time
//! "cache_write_split"  a value that may be absent, holding
//!                      {"five_minutes":<u64>,"one_hour":<u64>}
//! "reported_cost"      a value that may be absent, holding
//!                      {"currency":"usd","amount":"<decimal text>"}
//! "model"              "…"
//! "tokens"             {"input":<u64>,"output":<u64>,"cache_read":<u64>,"cache_write":<u64>}
//! "attributes"         {"<name>":{"text":"…"} | {"integer":<i64>} | {"boolean":<bool>}, …}
//!                      in name order
//! ```
//!
//! A value that may be absent is `{"present":<value>}`, or `{"absent":"not_carried"}`
//! (the path has no such field), or `{"absent":"ambiguous_transcript"}` (several
//! transcript observations disagreed and none was chosen). Absent is never
//! written as zero (REQ-4). The amount is plain decimal text, never a number, so
//! it never passes through a float (REQ-6). A run's parent can only be given
//! with an agent id: there is no way to write a parent for the main run.
//!
//! The file `observation-v1.json` under the crate's `tests/golden/` holds one
//! fully populated fact file; a test compares it with what the code writes, so
//! a change to these bytes is a change of the format.
//!
//! # Marks and sightings
//!
//! A mark is what the hook before a tool call kept: where each journal of HEAD of
//! the repository stood. A sighting is what the hook after the call saw (TERM-4,
//! TERM-24). Each is one file, and it says which reader made it and with which
//! version (ADR-38). The rules below are the rules of the facts' files, with the
//! names made as follows.
//!
//! ## Where a file goes
//!
//! - The key of a mark is the session and the id of the tool call. Its text is the
//!   session id, a line break and the tool call id; one function makes it, and an
//!   id has no control character, so the text cannot be read two ways. The key
//!   digest is the SHA-256 of that text.
//! - What identifies a sighting is the domain's to say, by
//!   [`SightingContent::identity`](crate::domain::link::sighting::SightingContent::identity):
//!   the key of its call when the hook input carried the id of the tool call,
//!   else its content. The identity digest is the SHA-256 of `call`, a line break
//!   and the text of the key in the first case, and of `content`, a line break
//!   and the bytes of the content in the second. The bytes of the content are
//!   the bytes of the member that holds it in the file, as they are written.
//! - A digest is only a name. It never decides whether two values are the same,
//!   and the store compares nothing: the use case does, with
//!   [`HeadMark::compare`](crate::domain::link::sighting::HeadMark::compare) and
//!   [`SightingContent::compare`](crate::domain::link::sighting::SightingContent::compare).
//! - The first mark of a key is under `marks/v1/first/`, and the first sighting
//!   of an identity under `sightings/v1/first/`, in the directory of the first two
//!   characters of the digest. A later one that differs is kept whole under
//!   `apart/`, in the directory of the digest of the first one and under the
//!   digest of its own bytes: of the bytes of the marks of its journals for a
//!   mark, and of the bytes of its content for a sighting. The time seen and the
//!   reader are not in those bytes, so the same later value set apart twice is
//!   one file. A later sighting is put under this rule whether it was identified
//!   by its call or by its content.
//!
//! ## How it is written
//!
//! - A file is written once, as a fact's is: a hard link of a complete, synced
//!   file, never rewritten (see the write path above).
//! - The name of the temporary file is new to each write (see the write path
//!   above). Writers of one key at once, in one process or in several, are told
//!   apart only by the link: one creates the file, and the others are returned
//!   the one stored. A temporary file left by a crash therefore never makes a
//!   later write say that a file was written when it was not.
//! - The directories of marks and of sightings are not made by opening the
//!   ledger: the first write that needs one makes it. Before that there is
//!   nothing to read: `mark` finds no mark and `sightings` returns none.
//! - A later one is set apart only where a first one is. The store looks for the
//!   first file before it writes, and when there is none it writes nothing, makes
//!   no directory and returns [`StoreError::NoFirst`]. The use cases set a value
//!   apart only after a put returned the first one.
//!
//! ## How it is read
//!
//! - The version is read first. Every object refuses a member it does not list,
//!   and every member is written, so a file that lacks one is refused and nothing
//!   is filled in. A value that has one of several forms is written under the
//!   name of its form, never told by which members are there, and no member is
//!   `null`.
//! - A value is built with the constructors of the domain, so a value no hook
//!   could have made is refused: a hash that is not 40 lowercase hexadecimal
//!   characters, a short hash of fewer than 4 or more than 40, a journal id that
//!   is not 64, a place that is 0, an answer that lists an object not beginning
//!   with the short hash asked, a journal in two places, a sighting that read the
//!   journals and marked none.
//! - A list is written in a fixed order, and is read only in it, each item once.
//!   The journals of a mark, and the marked and the unmarked journals of a
//!   sighting, are in the order of their ids. The fields in which a later value
//!   differs are at least one, in the order the comparison lists them; for a
//!   mark that is the key, if it is named, then the journals. A mark is kept under
//!   its key, so the key is never what a mark set apart differs in, but the form
//!   can say it, as the type of the comparison can. A list
//!   that is its own order is read as written: the objects a short hash names, in
//!   the order the repository listed them, the short hashes in the order the
//!   output printed them, the entries added, oldest first.
//! - A file is accepted only under the name of what it holds: the digest of its
//!   key, of its identity, of its content, and for a later one the digest of the
//!   first one it is apart from. So what a put or `mark` returns has the key
//!   asked, and a later sighting has the identity of its first.
//! - `mark` finds no mark when nothing is under the name of the key, and reports
//!   a name that is not a regular file (a symlink, a directory) as unreadable. A
//!   put that finds its name taken reads the first one back the same way.
//! - `sightings` returns each first sighting with the later ones of its identity,
//!   in the order of the names. A directory that is neither `first` nor `apart`
//!   and any other entry the layout does not allow are unreadable; a temporary
//!   file is skipped. A file that cannot be read, and a later one with no first
//!   one, are returned beside the sightings as damaged files.
//!
//! ## Examples
//!
//! Each example is a file under the crate's `tests/golden/`, shown as it is. A
//! test writes the same value and compares the bytes, and reads the file back, so
//! a change to these bytes is a change of the format.
//!
//! A mark:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/mark-v1.json")]
#![doc = "```"]
//!
//! This mark was kept before the tool call `toolu_01` of the session `sess_01`,
//! by the reader `hook-reader` in its version 1.0.0. The repository had three
//! worktrees, each named by a digest that is not a path, in the order of their
//! ids. The first journal stood at its third entry, which moved HEAD from one
//! commit to another and was neither an amend nor a move to a commit that was
//! there. The second stood at its first entry, which moved HEAD from nothing: that
//! is written as the first entry, not left out. The third kept no position,
//! because its journal is turned off; a journal that has no entry yet or could
//! not be read says so in the same place.
//!
//! A mark set apart, from the first mark above:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/mark-apart-v1.json")]
#![doc = "```"]
//!
//! A mark that differs from the first of its key has the same members and says in
//! what it differs, in the order the comparison lists them. This one differs in
//! the first journal only, which stood a place further on, at an amend. The key
//! is the same, as it is for every mark set apart: it is the name the mark is
//! kept under. The list can name the key all the same, before the journals, as
//! the comparison of two marks can, so that every mark has a form.
//!
//! A sighting of a call that had the id of its tool call and found no mark:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/sighting-no-mark-v1.json")]
#![doc = "```"]
//!
//! The hook saw this call at the time the file gives, in nanoseconds since the
//! Unix epoch. That time is not part of what is compared: two sightings of one
//! call that differ in it only are the same (ADR-71). What is compared is the
//! run (the session, and the agent when the call was an agent's), and the call: it
//! succeeded, its output printed one short hash, and the repository could not be
//! asked about it, which is kept as unanswered and not dropped (ADR-75). The call
//! found no mark, so no journal was read for it. The same is said, for the other
//! two reasons a call with the id of its tool call reads no journal, by
//! `sighting-mark-elsewhere-v1.json` (the mark found was taken in another
//! repository) and `sighting-repository-unread-v1.json` (a mark was found, and
//! the repository could not be read after the call).
//!
//! A sighting that read the journals:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/sighting-journals-v1.json")]
#![doc = "```"]
//!
//! This call succeeded and its output printed two short hashes. For the first the
//! repository named two objects, a commit and an object of another kind, so the
//! short hash names no one commit; for the second it could not be asked. The call
//! found its mark in this repository, and the journals said, in the order of
//! their ids: the first held its position (the third entry) and two entries were
//! added after it, an amend and a move of HEAD to a commit that was there; the
//! second held a position that was lost, because the journal ends before it; the
//! third had had no position, so nothing was read from it. Two more journals had
//! no mark; they are listed with whether they are on now or could not be told.
//!
//! A sighting of a call that had no id of its tool call:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/sighting-unidentified-v1.json")]
#![doc = "```"]
//!
//! With no id there is no mark to find, so such a call says nothing of the
//! journals, and the sighting is identified by its content. This one was an
//! agent's call, and it failed, so its output was not read.
//!
//! A sighting set apart, from the first sighting of the call above that found no
//! mark:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/sighting-apart-v1.json")]
#![doc = "```"]
//!
//! The same call was seen again, and it says something else: that it failed, and
//! that the repository could not be read after it. It is kept whole beside the
//! first sighting, with what it differs in, in the order the comparison lists
//! them, and it is read back as one of the later sightings of the first one.
//!
//! # Corrections
//!
//! A correction says that a run made a commit, or did not, and follows the last
//! correction of the same commit (REQ-14, ADR-78). It is one file, and it says
//! which command made it, in which version, and no name of a person. The rules
//! are the rules of the facts' files, with the name made as follows.
//!
//! - The key of a correction is the lowercase hexadecimal SHA-256 of the text
//!   `commit`, a line break, the 40 characters of its commit, a line break, and
//!   either the 64 characters of the key of the correction it follows or
//!   `first`. One function makes it, and neither a hash nor a key has a line
//!   break, so the text cannot be read two ways. What the correction says (the
//!   run, and whether it made the commit) and the time are not in it.
//! - The file is `corrections/v1/<hh>/<key>.json`, `<hh>` being the first two
//!   characters of the key. Only one correction can follow another: a second
//!   writer of the same name finds the file there and is returned the one kept.
//!   The store compares nothing: the use case does (ADR-78).
//! - A file is accepted only under the name its own `commit` and `follows` give;
//!   one that is not is a damaged file. The store does not look at whether the corrections of a commit make one
//!   chain; that is the domain's, and a correction that follows none kept is an
//!   error of reading the corrections, not a file skipped.
//! - The directory is made by the first write that needs it. Before that
//!   `corrections` finds none.
//! - The time of the correction is a member of the file outside `correction`, as
//!   the time seen is outside the content of a sighting. The correction the file
//!   follows is a form of its own, `"first"` or `{"after":"<key>"}`, and no
//!   member is `null`.
//!
//! The first correction of a commit, which says that the agent `agent_01` of the
//! session `sess_01` made it:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/correction-first-v1.json")]
#![doc = "```"]
//!
//! A correction made after another one, which says that the main run of the
//! session did not make the commit. `after` is the key of the correction it
//! follows (here a made-up key, as the example holds one file alone):
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/correction-after-v1.json")]
#![doc = "```"]
//!
//! # Labels
//!
//! A label is a word the user gives a session, which the rules of classification
//! can read (REQ-22, REQ-23; ADR-27); it follows the last label of the same
//! session, and the last one is the one the session has. The rules are the rules
//! of corrections, with these differences.
//!
//! - The key of a label is the lowercase hexadecimal SHA-256 of the text
//!   `label`, a line break, the session id, a line break, and either the 64
//!   characters of the key of the label it follows or `first`. A session id has
//!   no control character, so the text cannot be read two ways. The word and the
//!   time are not in it.
//! - The file is `labels/v1/<hh>/<key>.json`, accepted only under the name its
//!   own `session_id` and `follows` give. Whether the labels of a session make one
//!   chain is the domain's.
//!
//! The first label of a session:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/label-first-v1.json")]
#![doc = "```"]
//!
//! A label given after another one (here after a made-up key):
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/label-after-v1.json")]
#![doc = "```"]
//!
//! Each example is a file under the crate's `tests/golden/`: a test writes the
//! same value and compares the bytes, and reads the file back, so a change to
//! these bytes is a change of the format.
//!
//! # Prompt submissions
//!
//! A prompt submission is what the hook keeps when a prompt is submitted: the
//! session and the prompt id, and nothing else (TERM-28, ADR-101). It is one
//! file, and it says which reader kept it and with which version. The rules are
//! the rules of the facts' files, with the name made as follows.
//!
//! - The name is the lowercase hexadecimal SHA-256 of the text of the session id,
//!   a line break and the prompt id. An id has no control character, so the text
//!   cannot be read two ways. The adapter is not in it.
//! - The file is `prompts/v1/<hh>/<name>.json`, `<hh>` being the first two
//!   characters of the name, accepted only under the name its own session and
//!   prompt id give. A file under another name, or one that does not parse, is a
//!   damaged file that costs the one submission it held (ADR-85). The directory is
//!   walked as `labels/v1` is.
//! - Nothing can differ between two submissions of one name, so there is no
//!   `apart/`, and no time is kept, because nothing reads one. The store compares
//!   nothing: a second writer of the name is returned the submission kept.
//! - The file has the members `v` (1, as for every kind), `adapter`, `session_id`
//!   and `prompt_id`, in this order; an object refuses a member it does not list.
//!   The first submission kept in a ledger raises the marker to format 2 before
//!   the file is made (see [Format](#format)).
//!
//! A submission of the prompt `prompt_01` of the session `sess_01`:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/prompt-submission-v1.json")]
#![doc = "```"]
//!
//! It is a file under the crate's `tests/golden/`, and a test writes the same
//! value, compares the bytes and reads the file back, as for the other examples.
//!
//! # Work marks and prompt stamps
//!
//! A work mark says that a piece of work is open, open again or closed in a
//! scope (a session, or a worktree), and a prompt stamp says which piece of work
//! a prompt was in when it was submitted (ADR-106). Both are kinds of format 2,
//! walked as `labels/v1` is, and their rules are the rules of the labels' files,
//! with the names made as follows.
//!
//! - The key of a work mark is the SHA-256 of the text `work mark`, the kind of
//!   its scope (`session` or `worktree`), the scope (the session id, or the 64
//!   characters that name the worktree) and the key of the mark it follows (or
//!   `first`), one to a line. So the marks of a scope are one chain, and under
//!   one name there is one mark. The file is `work_marks/v1/<hh>/<key>.json`.
//! - The name of a stamp is the SHA-256 of the text `stamp`, the session id and
//!   the prompt id, one to a line. The file is `stamps/v1/<hh>/<name>.json`. A
//!   prompt has one stamp: a second writer of the name is returned the one kept,
//!   and nothing is set apart.
//! - A worktree is written as the 64 characters of the SHA-256 of the path of
//!   its top directory, which the adapter of the repository makes: no path is
//!   kept. Neither file holds the text of a prompt.
//! - What may be absent is a form of its own and never `null`: `"first"`,
//!   `"no_label"`, `"no_session"`, `"no_work"`. The one exception is the member
//!   `tool_call` of a work mark (ADR-112):
//!   `{"call":"<tool call id>","run":"main" | {"agent":"<id>"}}` for one of
//!   tokenprobe's tools, whose `made_in` is then the session of the call (a
//!   file whose two disagree is damaged). A mark a command made is written
//!   without the member, byte for byte as before it was added, and a file
//!   without it is a command's.
//!
//! A mark that starts the work `issue-12`, labelled `fix`, in a worktree, and
//! the stamp of a prompt that two sources put in it:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/work-mark-start-v1.json")]
#![doc = "```"]
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/prompt-stamp-work-v1.json")]
#![doc = "```"]
//!
//! # Records of tool calls, run starts and instructions
//!
//! A tool call tie is what the hook keeps before a tool call: its run, its tool,
//! the addressee of a message, and what its input said of the prompt. A
//! transcript tool use is what the transcript import keeps of the line that
//! holds a tool call's `tool_use`, in the file of one run. A run start is what a
//! subagent transcript's metadata says of the tool call that started the run
//! (REQ-9). A call instruction is the instruction a call of a subagent's run
//! answers, read by parent links in its file. All four are kinds of format 2,
//! walked as `labels/v1` is, each with a kind of its disputes, and their rules
//! are the rules of the labels' files, with the names made as follows.
//!
//! - The name of a record is the SHA-256 of a text: the word of its kind and the
//!   ids of its key, one to a line. A tie: `tool call tie`, the session id and the
//!   tool call id. A tool use: `tool use`, the session id, the tool call id, and
//!   `main` or `agent` and the agent id of the file's run, so one tool call in
//!   two runs' files is two records. A run start: `run start`, the session id
//!   and the agent id. A call instruction: `call instruction`, the session id,
//!   the agent id and the request id of the call. A work tool call (ADR-112),
//!   the session of a call of tokenprobe's tools kept under the id of the call
//!   alone, in `work_tool_calls/v1` with its disputes in
//!   `work_tool_call_disputes/v1`: `work_tool_call` and the tool call id. An id
//!   has no line break, so a text cannot be read two ways. The adapter is not in
//!   it. A tie and a work tool call are also looked for by their name alone
//!   (the server of tokenprobe's tools reads one of each): the disputes of the
//!   kind are walked for one of the name, and one that cannot be read makes the
//!   look damaged.
//! - A second record of a name that is equal to the one kept (by the value, not
//!   by its bytes: the adapter is not compared) is the one kept. One that is not
//!   equal is a dispute: it is kept whole, in the shape of the record, under
//!   `<disputes>/v1/<hh>/<dispute>.json`, where `<dispute>` is the SHA-256 of
//!   `dispute`, the name of the record and the lowercase hexadecimal SHA-256 of
//!   the dispute's bytes, one to a line, so the same dispute received again is
//!   one file. The record kept is never changed. A key with a dispute is read as
//!   disputed, and no record of it is chosen (ADR-43). A dispute file is accepted
//!   only under the name its own key and bytes give; one that cannot be read is
//!   a damaged file.
//! - What may be absent is a form of its own: `"not_carried"`, `"unreadable"`.
//!   The one `null` is the prompt id of a later instruction of the main run whose
//!   line carried none: `{"main_run":null}`.
//! - No file holds a time, a path, the text of a prompt or of a line, or a tool's
//!   input other than the addressee of a message: ids and words only.
//!
//! The members, in this order:
//!
//! ```text
//! tie          "v", "adapter", "session_id", "tool_use_id",
//!              "run"         {"kind":"main"} | {"kind":"agent","id":"…"}
//!              "tool"        "bash" | "subagent_start"
//!                            | {"subagent_message":{"to":<addressee>}}
//!                            | {"work_mark":{"tool":<mark tool>,"worktree":<worktree>}}
//!                            | "work_say" (read only: a tool of an earlier version)
//!              "prompt"      {"carried":"…"} | "not_carried" | "unreadable"
//!              <addressee>   {"agent":"…"} | "not_carried" | "unreadable"
//!              <mark tool>   "start" | "continue" | "stop"
//!              <worktree>    {"in":"<64 hex>"} | "not_in_worktree" | "unreadable"
//! work tool call  "v", "adapter", "call", "session"
//! tool use     "v", "adapter", "session_id", "tool_use_id",
//!              "tool"        as a tie's, but a marking tool's "worktree" is
//!                            "not_carried" and nothing else
//!              "run"         {"kind":"main","prompt":<prompt>}
//!                            | {"kind":"agent","id":"…","answers":<answers>}
//! run start    "v", "adapter", "session_id", "agent_id",
//!              "started_by"  {"tool_call":{"id":"…","parent":{"kind":"main"}}}
//!                            | {"tool_call":{"id":"…","parent":{"kind":"agent","id":"…"}}}
//!                            | "not_carried"
//! instruction  "v", "adapter", "session_id", "agent_id", "request_id",
//!              "answers"     "opening" | "opening_not_unique"
//!                            | {"main_run":"…"} | {"main_run":null}
//!                            | {"other_run":"<agent id>"} | "copied"
//!                            | {"not_reached":"compact_summary" | "unknown_origin"
//!                                            | "no_parent" | "parent_not_in_file"}
//! ```
//!
//! A tie of a message to `agent_01`, made in the main run; the line of a tool call
//! that starts a subagent in the main run's file and in a subagent's file; a run
//! started by a tool call of another subagent; and the instruction of a call that
//! answers a later instruction of the main run whose line carried no prompt id:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/tool-call-tie-v1.json")]
#![doc = "```"]
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/transcript-tool-use-main-v1.json")]
#![doc = "```"]
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/transcript-tool-use-agent-v1.json")]
#![doc = "```"]
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/run-start-v1.json")]
#![doc = "```"]
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/call-instruction-v1.json")]
#![doc = "```"]
//!
//! # Work placements, their keys and work declarations
//!
//! A work placement says, afterwards, that a prompt or a call is in a piece of
//! work, or in none, or withdraws what was put, with the basis it rests on
//! (`estimate`, `stated` or `test`) and the name its writer gives (ADR-110). A
//! sender may give a placement a key, whose file is kept apart so that the same
//! send made again is told from a new one. A work declaration names a piece of
//! work and its label without a scope. All three are kinds of format 2, and
//! their rules are the rules of the labels' files, with the names and the
//! directories made as follows.
//!
//! - The name of a subject is the SHA-256 of the text `placement subject`, then
//!   `prompt`, the session id and the prompt id, or `call` and the request id,
//!   one to a line. The key of a placement is the SHA-256 of the text `work
//!   placement`, the name of its subject and the key of the placement it follows
//!   (or `first`), one to a line. So the placements of a subject are one chain,
//!   and under one name there is one placement. The file is
//!   `work_placements/v1/<subject>/<key>.json`: in the directory of its subject,
//!   not of the first two characters of its name, so that a file that cannot be
//!   read still says whose it is. The walk has one directory level, as
//!   `labels/v1` has; a file that cannot be read, or is not under the name of
//!   what it holds, is returned with the name of its directory.
//! - The name of a key's file is the SHA-256 of the text `placement key` and the
//!   key, one to a line; the file is `work_placement_keys/v1/<hh>/<name>.json`.
//!   It is never walked: it is looked for by its name, and one that cannot be
//!   read fails the look.
//! - The name of a declaration is the SHA-256 of the text `work declaration` and
//!   the work id, one to a line; the file is
//!   `work_declarations/v1/<hh>/<name>.json`, walked as `labels/v1` is. A piece
//!   of work has one declaration: a second writer of the name is returned the one
//!   kept.
//! - Every member is written, in the order below. One that may be absent is
//!   `null` when it is, never left out: a file without it is refused. Times are
//!   data: they are neither names nor compared. No file holds a path or the text
//!   of a prompt: ids and words only.
//!
//! The members, in this order:
//!
//! ```text
//! placement    "v", "adapter",
//!              "subject"     {"prompt":{"session":"…","prompt":"…"}}
//!                            | {"call":{"request":"…"}}
//!              "after"       "<the key it follows>" | null
//!              "says"        {"work":"…"} | "none" | "withdraw"
//!              "basis"       "estimate" | "stated" | "test"
//!              "method"      "…" | null
//!              "writer"      "…"
//!              "key"         "…" | null
//!              "batch"       "…" | null
//!              "placed_at"   <i64>, when it was received
//!              "made_in"     "<session id>" | null
//! key          "v", "adapter", "key", "subject", "says", "basis", "method",
//!              "writer",     each as in a placement
//!              "after"       "<the key of the last placement of the subject when the
//!                            send was checked>" | null
//! declaration  "v", "adapter", "work",
//!              "label"       "…" | null
//!              "declared_at" <i64>
//!              "made_in"     "<session id>" | null
//! ```
//!
//! A placement of a prompt, received from a reader that estimated it, which
//! follows another placement of the prompt (here a made-up key):
//!
//! ```json
//! {"v":1,"adapter":{"name":"tokenprobe","version":"0.1.0"},"subject":{"prompt":{"session":"sess_01","prompt":"prompt_01"}},"after":"abab…ab","says":{"work":"issue-12"},"basis":"estimate","method":"window/1","writer":"reader","key":"reader/p1","batch":"b-1","placed_at":1700000000000000000,"made_in":null}
//! ```
//!
//! # Charts, their choices and the workspace
//!
//! A version of a chart of accounts, the choice of the chart the ledger uses, and
//! the workspace its own charts belong to (REQ-41; ADR-147). All three are kinds
//! of format 3. The chart tokenprobe provides is not kept: it is in the build.
//!
//! - The key of a version is the SHA-256 of the text `chart version`, the id of
//!   the chart and the id of the version it follows (or `first`), one to a line.
//!   So the versions of a chart are one chain, and of two that follow one version
//!   one is kept. The file is `charts/v1/<chart>/<key>.json`, in the directory
//!   named by the id of the chart.
//! - The key of a choice is the SHA-256 of the text `chart use` and the id of the
//!   choice it follows (or `first`), one to a line. The file is
//!   `chart_uses/v1/<key>.json`.
//! - The workspace is one file under one name, made with the first chart made
//!   here.
//! - A file of these that cannot be read is not a damaged file beside the rest,
//!   but an error of the chart, or of the choices, it is of: a chart read without
//!   one of its versions would give accounts another name. The other charts are
//!   read.
//! - The members of `opening` and of `version` are those of a chart's file
//!   ([`crate::infra::chart_file`]). A time is written as text there, and so it
//!   is here. `opening` is `null` in every version but the first.
//!
//! The first version of a chart, which adds an account, and the next, which gives
//! it another name:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/chart-version-first-v1.json")]
#![doc = "```"]
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/chart-version-after-v1.json")]
#![doc = "```"]
//!
//! The choice of that chart, and the workspace it belongs to:
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/chart-use-v1.json")]
#![doc = "```"]
//!
#![doc = "```json"]
#![doc = include_str!("../../../../tests/golden/workspace-v1.json")]
#![doc = "```"]
//!
//! # Opening
//!
//! There are two ways in (ADR-85).
//!
//! ```text
//! open(dir)          marker there?  yes ─> a later format? ─> NewerLedger
//!                                    no ─> write ledger.json {"v":1}, once, durably
//!                    then create facts/v1, differing/v1, unreadable/v1 when missing
//! open_reading(dir)  marker there?  yes ─> a later format? ─> NewerLedger
//!                                    no ─> NotALedger
//!                    nothing is made, whatever the directory is
//! ```
//!
//! [`FileLedger::open`] is for what writes: it writes the marker when it is not
//! there, and then creates the directory tree of the facts, the differing
//! records and the unreadable inputs when it is missing, syncing the parent of
//! each directory it creates. The marker comes first, so an open that is
//! interrupted leaves a marked ledger or no ledger.
//! [`FileLedger::open_reading`] is for what only reads: it lays out nothing, so
//! a command that is given a wrong directory leaves it as it was and says that
//! it is not a ledger, and a ledger that is only read is never written to. The
//! directories of marks, of sightings, of
//! corrections, of labels, of prompts and of every kind of a later format are made by the first write that needs
//! them, and a reader that finds one missing finds nothing in it. Opening
//! removes nothing and never raises the marker. A hook opens the ledger in
//! every process it runs in, so a process that opens it may find the temporary
//! file of a write another process is in the middle of, and nothing tells that
//! file from one a crash left; removing it would fail the other write. A
//! temporary file that stays is never read and stops no write, because the name
//! of every temporary file is new to its write. What a crash leaves costs the
//! room of the file.
//!
//! On a system that cannot open a directory to sync it, the directory sync is
//! skipped and the file is still synced before it gets its name.
//!
//! # Format
//!
//! The marker `ledger.json` names the format of the ledger, which is not the
//! version of the files (the `v` of each file is 1 for every kind). Each kind has
//! its format (one place, `Kind::format` of the `dto` module): a ledger is at
//! least at the format of every kind it holds a fact of. The kinds of the
//! first format are the observations, the differing records, the unreadable
//! inputs, the marks, the sightings, the corrections and the labels; the prompt
//! submissions, the prompt stamps, the work marks, the tool call ties, the
//! transcript tool uses, the run starts and the call instructions, and the
//! disputes of the last four, and the work placements, their keys and the work
//! declarations, are the second; the charts, their choices and the workspace are
//! the third. The highest format among the kinds is the highest
//! marker this build reads, worked out from them and written nowhere else.
//!
//! ```text
//! marker          meaning
//!   1             no fact of a later format was written (listen, label, correct
//!                 and the hook after a tool call write only these; an import
//!                 does too, of a transcript that holds no subagent's record and
//!                 no line of a tool call of TIED_TOOLS)
//!   2             a fact of the second format was written: a prompt submission,
//!                 a tie by the hook before a tool call (every call that carries
//!                 the id of the tool call), or a run start, a tool use or a call
//!                 instruction by an import, or a work placement, its key or a
//!                 work declaration
//!   3             a chart of accounts was made, changed, taken in or chosen; a
//!                 build of an earlier format would label calls under another one
//!   later         refused: NewerLedger, nothing read or written
//! ```
//!
//! A build reads every format up to its own, and a build of an earlier format
//! refuses a ledger raised past it, so a ledger is never read short (ADR-85,
//! ADR-101). A ledger at format 1 is read by this build, finds no `prompts/`, and
//! holds no submission.
//!
//! The raise, by the first write of a kind whose format is above the marker's:
//!
//! 1. The marker is read. At or above the format of the kind, nothing more is
//!    done and no lock is taken.
//! 2. Below it, an exclusive lock is taken on `raise.lock` at the ledger's root
//!    ([`std::fs::File::lock`]), which waits while another process holds it. The
//!    holder holds it for one small write, and a holder that never ends is ended
//!    where the hook is (its timeout), which releases the lock.
//! 3. The marker is read again, since another writer may have raised it while
//!    this one waited. If it is still below, the new marker is written to a
//!    temporary file in the root, synced, renamed over `ledger.json`, and the
//!    directory is synced. A raise never lowers the marker.
//! 4. The lock is released (the file is closed), and then the fact is written.
//!
//! `raise.lock` is made by the first raise, is empty, and is never removed. It sits
//! at the root of the ledger, which no walk lists, so its presence stops no read.
//!
//! When the lock cannot be taken (the system or the file system refuses it, an
//! [`std::io::ErrorKind::Unsupported`] included), the raise fails with
//! [`StoreError::Io`] whose context is "locking the raise of the ledger format":
//! nothing is written, neither the marker nor the fact, and a ledger with its
//! marker at format 1 stays as it was.
//!
//! # Errors
//!
//! The remedy for [`StoreError::Unreadable`] is stated once, on that variant.
//!
//! - [`StoreError::Io`] with a context such as "creating a ledger directory",
//!   "writing a temporary fact file", "linking a fact file", "syncing the
//!   directory of a fact file", "reading a fact file", "linking an
//!   unreadable-input record" or "listing a ledger directory": the operating
//!   system refused the step named, for the file named in the parentheses. Fix the cause (permissions, a full disk, a path
//!   that is not a directory) and run again. The store needs hard links: a file
//!   system without them fails every `put` with `Io` at the link step, and the
//!   ledger directory must be on a file system that has them.
//!   What holds after a failure: before the link, no fact file was made and the
//!   temporary file is removed (or, when even that failed, it stays: it is never
//!   read and stops no write). After the link, the fact file is in place
//!   complete, even when a later step (the directory sync, removing the
//!   temporary file) returned the error; running the intake again finds it and
//!   counts it as the same.
//! - [`StoreError::Io`] with the context "opening raise.lock" or "locking the
//!   raise of the ledger format": the first
//!   submission of a ledger could not raise its marker, because the file
//!   `raise.lock` could not be opened or the system refused to lock it (a file
//!   system or a system with no file locks refuses it as unsupported). Nothing was
//!   written, the marker included, and the hook says so and keeps no submission,
//!   so its prompt is not seen. Fix the cause named, or keep the ledger on a file
//!   system that locks.
//! - [`StoreError::Unreadable`]: the file named in `location` is cut short, is
//!   not JSON, is of an unknown version, holds a value the domain refuses (an
//!   empty id, a text that is not a decimal, a UUID that is not hyphenated
//!   lowercase, an attribute name twice, a hash that is not 40 lowercase
//!   hexadecimal characters, a list of journals out of the order of their ids),
//!   lacks a member or has one the format does not list, is under a name that is
//!   not its key's, or is an entry the layout does not allow (a symlink, a stray
//!   file). Only a walk of the layout (a stray entry), the look for a mark and
//!   the read of a file a write found taken return it: a file a walk could not
//!   read is a [`DamagedFile`] beside what was read.
//! - [`StoreError::NotALedger`]: a reading open was given a directory that has no
//!   marker, or a raise found the marker gone since the open. Nothing was made.
//!   Name the ledger's directory, or make one with a command that writes.
//! - [`StoreError::NewerLedger`]: the marker names a later format than this build
//!   reads (the highest format of its kinds, see [Format](#format)). Nothing was
//!   read or written. Use the build that wrote the ledger, or a later one.
//! - [`StoreError::NoFirst`]: a mark or a sighting was set apart for a key or an
//!   identity that has no first one, so nothing was written. The caller is wrong,
//!   not a file; fix the caller.

mod chart;
mod correction;
mod correction_dto;
mod dto;
mod hook;
mod hook_dto;
mod label;
mod label_dto;
mod placement;
mod placement_dto;
mod prompt;
mod prompt_dto;
mod tie;
mod tie_dto;
mod work;
mod work_dto;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

use crate::app::ports::{
    DifferingLog, Envelope, FactStore, Found, InputDigest, PutOutcome, RecordOutcome, StoreError,
    UnreadableInput, UnreadableLog,
};
use crate::domain::hex::lower_hex;
use crate::domain::ids::ObservationId;
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{FactField, Observation, ObservationKey, SourcePath};
use crate::domain::uncounted::{Damaged, DamagedFile, UnreadableCounts};
use crate::infra::system_files::is_system_file;

/// Makes the temporary names of the records written by this process differ.
static TEMPORARY_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The prefix of a file that is being written.
const TEMP_PREFIX: &str = ".tmp-";

/// The extension of a stored document.
const DOCUMENT_SUFFIX: &str = ".json";

/// The name of the marker file at the root of a ledger (ADR-85).
const MARKER_NAME: &str = "ledger.json";

/// The name of the file at the root of a ledger whose lock a raise of the marker
/// holds (ADR-101). It is empty, made by the first raise, and never removed.
const RAISE_LOCK_NAME: &str = "raise.lock";

/// Both paths, in the order their directories are created.
const PATHS: [SourcePath; 2] = [SourcePath::Event, SourcePath::Transcript];

/// The ledger's observations, differing observations, unreadable inputs, marks
/// and sightings, kept as files under one directory.
///
/// It holds the directory's path and nothing else, so it can be shared between
/// threads, and several of them (or several processes) can write at once.
#[derive(Debug, Clone)]
pub struct FileLedger {
    root: PathBuf,
}

/// Where a document goes: its directory and its own name.
struct Slot {
    dir: PathBuf,
    file: PathBuf,
}

/// What an entry of the file level is.
#[derive(PartialEq, Eq)]
enum EntryKind {
    Directory,
    Document,
    Temporary,
}

/// A directory entry the layout allows.
struct Entry {
    path: PathBuf,
    kind: EntryKind,
}

/// Which kind of entry a directory may hold.
#[derive(Clone, Copy)]
enum Level {
    Directories,
    Files,
}

/// What linking a file under its name found.
enum Linked {
    Created,
    AlreadyThere,
}

impl FileLedger {
    /// Opens the ledger in `dir` to write to it: reads the marker of the ledger
    /// (a ledger of a later format is refused before anything is made), writes
    /// the marker `ledger.json` of the first format when it is not there, and then
    /// creates the directory tree of the facts, the differing records and the
    /// unreadable inputs when it is missing. It removes nothing: a temporary file
    /// an interrupted write left stays, is never read and stops no write. It never
    /// raises the marker: the first write of a kind of a later format does. The
    /// directories of marks, sightings, corrections, labels and prompts are made by
    /// the first write that needs them.
    ///
    /// A command that only reads opens with [`FileLedger::open_reading`].
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        let ledger = Self {
            root: dir.to_path_buf(),
        };
        // The marker is written before the directories are laid out, so what an
        // interrupted open leaves is a ledger with its marker, or no ledger.
        if ledger.read_marker()?.is_none() {
            ledger.write_marker()?;
        }
        for path in PATHS {
            for directory in [ledger.facts_dir(path), ledger.differing_dir(path)] {
                create_durably(&directory, "a ledger directory")?;
            }
        }
        create_durably(&ledger.unreadable_root(), "a ledger directory")?;
        Ok(ledger)
    }

    /// Opens the ledger in `dir` to read it, and lays out nothing: no directory,
    /// no marker, no file is made, whatever the directory holds.
    ///
    /// The directory is a ledger when it holds the marker `ledger.json` of a
    /// format this build reads, every earlier one included. A marker of a later
    /// format is refused with [`StoreError::NewerLedger`], and any other
    /// directory, one without a marker included, with [`StoreError::NotALedger`].
    /// A reader never fails for a directory of the ledger that is missing: there
    /// is nothing to read.
    pub fn open_reading(dir: &Path) -> Result<Self, StoreError> {
        let ledger = Self {
            root: dir.to_path_buf(),
        };
        if ledger.read_marker()?.is_none() {
            return Err(StoreError::NotALedger {
                location: dir.display().to_string(),
            });
        }
        Ok(ledger)
    }

    fn marker_path(&self) -> PathBuf {
        self.root.join(MARKER_NAME)
    }

    /// The format the marker names, after checking what it says, or none when the
    /// marker is not there. A directory that is not there, and a name that is not
    /// a directory on the way, have no marker.
    fn read_marker(&self) -> Result<Option<u64>, StoreError> {
        let path = self.marker_path();
        match fs::read(&path) {
            Ok(bytes) => dto::decode_marker(&bytes, &path.display().to_string()).map(Some),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(io_at("reading the ledger marker", &path)(error)),
        }
    }

    /// Writes the marker of the first format once, durably. A marker another
    /// writer made first is read and checked, as it would have been by an open
    /// that came after it.
    fn write_marker(&self) -> Result<(), StoreError> {
        let slot = Slot {
            dir: self.root.clone(),
            file: self.marker_path(),
        };
        let bytes = dto::encode_marker(dto::FIRST_FORMAT)?;
        match write_once(&slot, "ledger", &bytes, "ledger marker")? {
            Linked::Created => Ok(()),
            Linked::AlreadyThere => self.read_marker().map(|_| ()),
        }
    }

    /// Raises the marker to `format` before the first fact of a kind of that
    /// format is written, and never lowers it (ADR-101).
    ///
    /// ```text
    /// marker >= format ──────────────────────────────> done, no lock taken
    /// marker <  format ──> lock raise.lock (waits for a holder)
    ///                        read the marker again ──> >= format: done
    ///                                              └─> <  format: .tmp-… written and
    ///                                                  synced, renamed over the marker,
    ///                                                  the directory synced
    ///                      unlock (the lock is released when the file is closed)
    /// ```
    ///
    /// A reader sees the old marker or the new one, whole: the name is given by
    /// a rename of a complete, synced file. The lock is taken for the raise alone;
    /// writing a fact takes none. When the lock cannot be taken (the file system
    /// or the system refuses it, `ErrorKind::Unsupported` included) the raise
    /// fails with [`StoreError::Io`] and nothing is written, the marker included.
    /// `raise.lock` was opened before the lock was asked for, so it stays, empty.
    fn raise_format(&self, format: u64) -> Result<(), StoreError> {
        self.raise_with(format, fs::File::lock)
    }

    /// [`FileLedger::raise_format`] with the way the lock is taken given, so that
    /// a refusal of it can be tested.
    fn raise_with(
        &self,
        format: u64,
        lock: impl FnOnce(&fs::File) -> io::Result<()>,
    ) -> Result<(), StoreError> {
        if self.format_now()? >= format {
            return Ok(());
        }
        let path = self.root.join(RAISE_LOCK_NAME);
        let held = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(io_at("opening raise.lock", &path))?;
        lock(&held).map_err(io_at("locking the raise of the ledger format", &path))?;
        // Another writer may have raised it while this one waited for the lock.
        if self.format_now()? >= format {
            return Ok(());
        }
        let bytes = dto::encode_marker(format)?;
        let writing = "writing a temporary ledger marker";
        let (mut file, temp) = create_temporary(&self.root, "ledger", writing)?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|error| {
                discard_temporary(&temp);
                io_at(writing, &temp)(error)
            })?;
        drop(file);
        let marker = self.marker_path();
        fs::rename(&temp, &marker).map_err(|error| {
            discard_temporary(&temp);
            io_at("raising the ledger marker", &marker)(error)
        })?;
        sync_directory(&self.root, "syncing the directory of the ledger marker")
        // `held` is closed here, which releases the lock.
    }

    /// The format the marker names. A ledger that lost its marker since it was
    /// opened is [`StoreError::NotALedger`].
    fn format_now(&self) -> Result<u64, StoreError> {
        self.read_marker()?.ok_or_else(|| StoreError::NotALedger {
            location: self.root.display().to_string(),
        })
    }

    /// `path` as the ledger names it: below its directory.
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// The value of the read of the document at `path`, or, when it failed, the
    /// document noted in `damaged` and nothing: one file that cannot be read
    /// costs the one fact it held, and the walk goes on (ADR-85).
    fn kept<T>(
        &self,
        read: Result<T, StoreError>,
        path: &Path,
        damaged: &mut Damaged,
    ) -> Option<T> {
        match read {
            Ok(value) => Some(value),
            Err(error) => {
                damaged.push(DamagedFile::new(self.relative(path), reason_of(error)));
                None
            }
        }
    }

    fn facts_root(&self) -> PathBuf {
        self.root.join("facts").join("v1")
    }

    fn differing_root(&self) -> PathBuf {
        self.root.join("differing").join("v1")
    }

    fn unreadable_root(&self) -> PathBuf {
        self.root.join("unreadable").join("v1")
    }

    fn marks_root(&self) -> PathBuf {
        self.root.join("marks").join("v1")
    }

    fn sightings_root(&self) -> PathBuf {
        self.root.join("sightings").join("v1")
    }

    /// Where the record of the unreadable input with `digest` goes.
    fn unreadable_slot(&self, digest: &InputDigest) -> Slot {
        let dir = self.unreadable_root();
        let file = dir.join(format!("{}{DOCUMENT_SUFFIX}", digest.as_str()));
        Slot { dir, file }
    }

    fn facts_dir(&self, path: SourcePath) -> PathBuf {
        self.facts_root().join(path_name(path))
    }

    fn differing_dir(&self, path: SourcePath) -> PathBuf {
        self.differing_root().join(path_name(path))
    }

    /// Where the observation of `key` goes.
    fn fact_slot(&self, key: &ObservationKey) -> Slot {
        let digest = key_digest(key);
        let prefix: String = digest.chars().take(2).collect();
        let dir = self.facts_dir(key.path()).join(prefix);
        let file = dir.join(format!("{digest}{DOCUMENT_SUFFIX}"));
        Slot { dir, file }
    }

    /// Where the differing observation of `key` whose fact has `digest` goes.
    fn differing_slot(&self, key: &ObservationKey, digest: &str) -> Slot {
        let dir = self.differing_dir(key.path()).join(key_digest(key));
        let file = dir.join(format!("{digest}{DOCUMENT_SUFFIX}"));
        Slot { dir, file }
    }

    /// Reads the unreadable-input record at `path` and checks that it is under
    /// the name of the digest it holds.
    fn read_unreadable_file(&self, path: &Path) -> Result<dto::UnreadableRecord, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading an unreadable-input record", path))?;
        let record = dto::decode_unreadable(&bytes, &location)?;
        if self.unreadable_slot(&record.digest).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the record is not under the name of the digest it holds".to_owned(),
            });
        }
        Ok(record)
    }

    /// Reads the fact file at `path` and checks that it is under its key's name.
    fn read_fact_file(&self, path: &Path) -> Result<Observation, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a fact file", path))?;
        let (observation, _) = dto::decode_fact(&bytes, &location)?;
        if self.fact_slot(observation.key()).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the key it holds".to_owned(),
            });
        }
        Ok(observation)
    }

    /// Reads the differing record at `path` and checks that it is under its
    /// key's directory and the digest of its fact.
    fn read_differing_file(&self, path: &Path) -> Result<Observation, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a differing record", path))?;
        let record = dto::decode_differing(&bytes, &location)?;
        let observation = record.observation;
        let digest = sha256_hex(dto::fact_bytes(&observation)?);
        if self.differing_slot(observation.key(), &digest).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the record is not under the directory of the key it holds, \
                         or not under the digest of the fact it holds"
                    .to_owned(),
            });
        }
        Ok(observation)
    }
}

impl FactStore for FileLedger {
    fn put(
        &self,
        observation: &Observation,
        envelope: &Envelope,
    ) -> Result<PutOutcome, StoreError> {
        let slot = self.fact_slot(observation.key());
        let bytes = dto::encode_fact(observation, envelope)?;
        match write_once(&slot, &key_digest(observation.key()), &bytes, "fact file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_fact_file(&slot.file)?)),
        }
    }

    fn all(&self) -> Result<Found<Observation>, StoreError> {
        let mut found: Vec<(String, Observation)> = Vec::new();
        let mut damaged = Damaged::default();
        for entry in leaf_entries(&self.facts_root())? {
            if entry.kind != EntryKind::Document {
                continue;
            }
            let read = self.read_fact_file(&entry.path);
            if let Some(observation) = self.kept(read, &entry.path, &mut damaged) {
                found.push((observation.key().canonical(), observation));
            }
        }
        found.sort_by(|left, right| left.0.cmp(&right.0));
        let observations = found
            .into_iter()
            .map(|(_, observation)| observation)
            .collect();
        Ok(Found::new(observations, damaged))
    }
}

impl DifferingLog for FileLedger {
    fn record(
        &self,
        received: &Observation,
        envelope: &Envelope,
        stored: ObservationId,
        fields: &NonEmpty<FactField>,
    ) -> Result<RecordOutcome, StoreError> {
        // The record is named by what was received (its fact), so the same
        // difference received again is the file that is there: neither the new id
        // nor the new time of receipt makes another one (ADR-85, ADR-98).
        let digest = sha256_hex(dto::fact_bytes(received)?);
        let slot = self.differing_slot(received.key(), &digest);
        let bytes = dto::encode_differing(received, envelope, stored, fields)?;
        // Either outcome leaves the record in place: `AlreadyThere` is the same
        // difference recorded before, or at once by two writers, of which one
        // creates the record and the other finds it.
        match write_once(&slot, &digest, &bytes, "differing record")? {
            Linked::Created => Ok(RecordOutcome::New),
            Linked::AlreadyThere => Ok(RecordOutcome::AlreadyThere),
        }
    }

    fn received(&self) -> Result<Found<Observation>, StoreError> {
        let mut found = Vec::new();
        let mut damaged = Damaged::default();
        for entry in leaf_entries(&self.differing_root())? {
            if entry.kind == EntryKind::Document {
                let read = self.read_differing_file(&entry.path);
                if let Some(observation) = self.kept(read, &entry.path, &mut damaged) {
                    found.push(observation);
                }
            }
        }
        Ok(Found::new(found, damaged))
    }
}

impl UnreadableLog for FileLedger {
    fn record(&self, input: &UnreadableInput, envelope: &Envelope) -> Result<(), StoreError> {
        let slot = self.unreadable_slot(input.digest());
        let bytes = dto::encode_unreadable(input, envelope)?;
        // Either outcome leaves the record in place: `AlreadyThere` is the same
        // input recorded twice. Only the final link decides that.
        let name = input.digest().as_str();
        write_once(&slot, name, &bytes, "unreadable-input record")?;
        Ok(())
    }

    fn count(&self) -> Result<UnreadableCounts, StoreError> {
        let mut counts = UnreadableCounts::default();
        for entry in list(&self.unreadable_root(), Level::Files)? {
            if entry.kind == EntryKind::Document {
                match self.read_unreadable_file(&entry.path) {
                    Ok(record) => counts.add(record.session.as_ref()),
                    // A record that cannot be read is still an input that could
                    // not be read, of a session nobody can tell.
                    Err(_) => counts.add(None),
                }
            }
        }
        Ok(counts)
    }
}

/// What a store error says of a file that could not be read, to tell beside a
/// figure: the reason, without the name of the file, which is told apart.
fn reason_of(error: StoreError) -> String {
    match error {
        StoreError::Unreadable { reason, .. } => reason,
        StoreError::Io { source, .. } => format!("could not be read: {source}"),
        other => other.to_string(),
    }
}

/// The name of the directory a path's documents are in.
fn path_name(path: SourcePath) -> &'static str {
    match path {
        SourcePath::Event => "event",
        SourcePath::Transcript => "transcript",
    }
}

/// The digest that names the files of `key`: a name and nothing more.
fn key_digest(key: &ObservationKey) -> String {
    sha256_hex(key.canonical())
}

/// The SHA-256 of `data`'s bytes (a text's UTF-8 bytes), as lowercase
/// hexadecimal.
fn sha256_hex(data: impl AsRef<[u8]>) -> String {
    lower_hex(&Sha256::digest(data.as_ref()))
}

/// A name for the temporary file of a write of the document named by `digest`:
/// the digest, the process id and a counter of the process, which goes up at each
/// call. No other call of a process has it. A process that began again with the
/// same id would count from 0 and could make a name an earlier one left, so a
/// writer takes it only when [`create_temporary`] finds the name free.
fn unique_temp_name(digest: &str) -> String {
    let number = TEMPORARY_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{digest}-{}-{number}", std::process::id())
}

/// Turns an I/O error into a [`StoreError::Io`] naming the step and the file.
fn io_at<'a>(what: &'a str, path: &'a Path) -> impl FnOnce(io::Error) -> StoreError + 'a {
    move |source| StoreError::Io {
        context: format!("{what} ({})", path.display()),
        source,
    }
}

/// The error for an entry the layout does not allow.
fn not_of_the_ledger(path: &Path) -> StoreError {
    StoreError::Unreadable {
        location: path.display().to_string(),
        reason: "not a file of the ledger".to_owned(),
    }
}

/// The entries of `dir`, by name, each checked against what `level` allows.
///
/// A directory that is not there has no entry: nothing was written there yet,
/// and a reader is not to fail for a directory a writing open would have made.
/// The files of a file manager (see [`crate::infra::system_files`]) are passed
/// over, as a temporary file is not read.
fn list(dir: &Path, level: Level) -> Result<Vec<Entry>, StoreError> {
    let what = "listing a ledger directory";
    let mut found: Vec<(String, Entry)> = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io_at(what, dir)(error)),
    };
    for entry in entries {
        let entry = entry.map_err(io_at(what, dir))?;
        let file_type = entry.file_type().map_err(io_at(what, dir))?;
        let path = entry.path();
        let Ok(name) = entry.file_name().into_string() else {
            return Err(not_of_the_ledger(&path));
        };
        if is_system_file(&name) {
            continue;
        }
        let kind = match level {
            Level::Directories if file_type.is_dir() => EntryKind::Directory,
            Level::Files if file_type.is_file() && name.starts_with(TEMP_PREFIX) => {
                EntryKind::Temporary
            }
            Level::Files if file_type.is_file() && name.ends_with(DOCUMENT_SUFFIX) => {
                EntryKind::Document
            }
            _ => return Err(not_of_the_ledger(&path)),
        };
        found.push((name, Entry { path, kind }));
    }
    found.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(found.into_iter().map(|(_, entry)| entry).collect())
}

/// The entries of the file level under `root`: two directory levels down.
fn leaf_entries(root: &Path) -> Result<Vec<Entry>, StoreError> {
    let mut found = Vec::new();
    for first in list(root, Level::Directories)? {
        for second in list(&first.path, Level::Directories)? {
            found.extend(list(&second.path, Level::Files)?);
        }
    }
    Ok(found)
}

/// Creates `dir` and its missing parents, then syncs the parent of each
/// directory made, so that the new entries survive a crash.
fn create_durably(dir: &Path, kind: &str) -> Result<(), StoreError> {
    let mut missing = Vec::new();
    let mut cursor = Some(dir);
    while let Some(path) = cursor {
        if path.is_dir() {
            break;
        }
        missing.push(path);
        cursor = path.parent();
    }
    fs::create_dir_all(dir).map_err(io_at(&format!("creating the directory of {kind}"), dir))?;
    for created in missing {
        let parent = match created.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        sync_directory(parent, &format!("syncing the directory above {kind}"))?;
    }
    Ok(())
}

/// Puts `bytes` under the name of `slot`, unless the name is taken.
///
/// The bytes are written and synced under a temporary name first, so the name
/// appears only with its whole content, and it is given by a hard link, which
/// fails when the name exists instead of replacing it. That link alone decides
/// whether the document is already there: the temporary name begins with `name`
/// and is new to every write (see [`create_temporary`]), so no other writer, and
/// no file a crash left, is ever taken for the document.
fn write_once(slot: &Slot, name: &str, bytes: &[u8], kind: &str) -> Result<Linked, StoreError> {
    create_durably(&slot.dir, &format!("a {kind}"))?;
    let writing = format!("writing a temporary {kind}");
    let (mut file, temp) = create_temporary(&slot.dir, name, &writing)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| {
            discard_temporary(&temp);
            io_at(&writing, &temp)(error)
        })?;
    drop(file);
    let syncing = format!("syncing the directory of a {kind}");
    match fs::hard_link(&temp, &slot.file) {
        Ok(()) => {
            sync_directory(&slot.dir, &syncing)?;
            remove_temporary(&temp, kind)?;
            Ok(Linked::Created)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            remove_temporary(&temp, kind)?;
            sync_directory(&slot.dir, &syncing)?;
            Ok(Linked::AlreadyThere)
        }
        Err(error) => {
            discard_temporary(&temp);
            Err(io_at(&format!("linking a {kind}"), &slot.file)(error))
        }
    }
}

/// Makes the temporary file of a write in `dir`, under a name that begins with
/// `name` and that nothing else holds.
///
/// A name is made by [`unique_temp_name`]. A file of that name that is already
/// there (one a crashed process of the same id left, whose counter began again at
/// 0) is not the writer's own and is left as it is: the counter goes on and the
/// next name is tried, until one is free.
fn create_temporary(
    dir: &Path,
    name: &str,
    writing: &str,
) -> Result<(fs::File, PathBuf), StoreError> {
    loop {
        let temp = dir.join(format!("{TEMP_PREFIX}{}", unique_temp_name(name)));
        let created = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp);
        match created {
            Ok(file) => return Ok((file, temp)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_at(writing, &temp)(error)),
        }
    }
}

/// Removes the temporary file of a write whose link succeeded or found the name
/// taken.
///
/// A file already gone was removed from outside the ledger; the document is in
/// place, so that is what was asked. Nothing in the ledger removes a temporary
/// file but the writer that made it, and an error here would call a put that is
/// durable a failed one.
fn remove_temporary(temp: &Path, kind: &str) -> Result<(), StoreError> {
    match fs::remove_file(temp) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_at(
            &format!("removing the temporary file of a {kind}"),
            temp,
        )(error)),
    }
}

/// Removes a temporary file after a step has already failed.
///
/// The failure of the step is the error the caller reports, so a failure to
/// remove the file is not reported over it. What is left is never read and stops
/// no later write.
fn discard_temporary(temp: &Path) {
    drop(fs::remove_file(temp));
}

/// Syncs `dir`, so that a name just given in it survives a crash.
#[cfg(unix)]
fn sync_directory(dir: &Path, what: &str) -> Result<(), StoreError> {
    fs::File::open(dir)
        .and_then(|handle| handle.sync_all())
        .map_err(io_at(what, dir))
}

/// Syncs `dir`; a system that cannot open a directory has nothing to sync.
#[cfg(not(unix))]
fn sync_directory(_dir: &Path, _what: &str) -> Result<(), StoreError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digest_of_a_text_is_its_lowercase_hex_sha256() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_key_is_digested_from_its_canonical_text() {
        use crate::domain::ids::RequestId;
        let key = ObservationKey::Event(RequestId::try_from("r1").expect("valid"));
        assert_eq!(key_digest(&key), sha256_hex("event\nr1"));
    }

    #[test]
    fn a_refused_lock_is_a_store_error_and_writes_nothing() {
        let dir = std::env::temp_dir()
            .join("tokenprobe-ledger-unit")
            .join(format!("refused-lock-{}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("the old directory is removed");
        }
        let ledger = FileLedger::open(&dir).expect("opened");
        let marker = fs::read(dir.join(MARKER_NAME)).expect("the marker");

        let refused = ledger.raise_with(dto::Kind::Prompts.format(), |_| {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        });

        match refused {
            Err(StoreError::Io { context, source }) => {
                assert!(
                    context.contains("locking the raise of the ledger format"),
                    "{context}"
                );
                assert_eq!(source.kind(), io::ErrorKind::Unsupported);
            }
            other => panic!("expected a store error, got {other:?}"),
        }
        let after = fs::read(dir.join(MARKER_NAME)).expect("the marker");
        assert_eq!(after, marker, "the marker is as it was");
        assert!(!dir.join("prompts").exists(), "no fact was written");
        // The file is opened before the lock is asked for, so it is there, empty.
        let lock_file = dir.join(RAISE_LOCK_NAME);
        assert!(lock_file.is_file(), "raise.lock stays");
        assert!(
            fs::read(&lock_file).expect("raise.lock").is_empty(),
            "raise.lock is empty"
        );
        for entry in fs::read_dir(&dir).expect("listed") {
            let name = entry.expect("an entry").file_name();
            assert!(
                !name.to_string_lossy().starts_with(TEMP_PREFIX),
                "no temporary marker was made: {name:?}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
