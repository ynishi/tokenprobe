//! The ledger as files: one JSON document per observation, in one directory.
//!
//! [`FileLedger`] implements the three storage ports of the ledger,
//! [`FactStore`], [`DifferingLog`] and [`UnreadableLog`], over a directory that
//! holds nothing else of the ledger's: the observations are the record, and
//! everything worked out from them can be rebuilt (REQ-7, REQ-34, ADR-38,
//! ADR-40). Nothing is sent anywhere (REQ-35).
//!
//! # Layout
//!
//! ```text
//! <dir>/
//!   facts/v1/<path>/<hh>/<digest>.json            one observation, written once
//!   differing/v1/<path>/<digest>/<id>.json        one differing observation
//!   unreadable/v1/<input digest>.json             one unreadable input, written once
//!
//!   <path>    "event" or "transcript": the path the observation came from
//!   <digest>  lowercase hex SHA-256 of ObservationKey::canonical() (UTF-8)
//!   <hh>      the first two characters of <digest>
//!   <id>      the hyphenated UUID of the received observation
//!   <input digest>  lowercase hex SHA-256 of the bytes of the input
//! ```
//!
//! Inside `facts/v1`, `differing/v1` and `unreadable/v1` nothing is skipped
//! silently. At the two directory levels of the first two every entry must be a
//! directory (`unreadable/v1` has only the file level). At the file level every
//! entry must be a regular file named `*.json` (a document), or a regular file
//! named `.tmp-*` (a write in flight: readers ignore it and
//! [`FileLedger::open`] removes it). Anything else (a symlink, another kind of
//! file, any other name, a name that is not UTF-8) is reported as
//! [`StoreError::Unreadable`] naming it, because a ledger that quietly walked
//! past an entry could give a figure without a fact it should have counted.
//!
//! # Write path
//!
//! ```text
//! put(observation, envelope)
//!   create the slot's directories, syncing the parent of each new one
//!   serialize ──> .tmp-<id> in the destination directory
//!                   write_all, sync_all
//!                       │
//!                 hard_link(.tmp-<id>, <digest>.json)
//!                       │
//!        ┌──────────────┴───────────────┐
//!   linked: sync the directory     AlreadyExists: remove .tmp-<id>
//!           remove .tmp-<id>               sync the directory
//!           ──> Created                    read the file there
//!                                          ──> Exists(stored)
//! ```
//!
//! A `.tmp-<id>` that is already gone when it is removed (another process's
//! `open` swept it) is not an error. The directory is synced in both branches so
//! that a writer that lost the race never reports a fact that is not durable.
//!
//! `record` follows the same sequence for a file under `differing/`. There the
//! name of both files is the received observation's id, so recording the same
//! received observation twice is a success that keeps one record: it is so when
//! the link finds the record already there, and when the temporary file of the
//! same id is already there because another writer of that record is in the
//! middle of it.
//!
//! `record` of an unreadable input follows it too, with the digest of the input
//! as the name of the final file and a unique name for each temporary one (the
//! digest, the process id and a counter of the process). Only a final file that
//! is already there means the input was recorded: the same input recorded twice
//! keeps the first record and is a success (ADR-42), and a temporary file left by
//! another write, or by a crash, never stops a record from being written.
//!
//! # Read path
//!
//! ```text
//! all(scope)  walk facts/v1 ──> read, map every document ──> keep the scope
//!                           ──> order by canonical key
//! keys()      walk differing/v1 ──> read, map and check EVERY record
//!                           ──> the keys, each once however many records
//! count()     list unreadable/v1 ──> read, map and check EVERY record
//!                           ──> the number of records
//! ```
//!
//! A document is accepted only under the name of what it holds: a fact file
//! under the directory and digest of its key, a differing record under the
//! directory of its key and the name `<its own id>.json`, an unreadable-input
//! record under `<its digest>.json`.
//!
//! # Invariants
//!
//! - A fact file is written once and never rewritten: it appears under its name
//!   by a hard link of a complete, synced file, and no step renames or opens an
//!   existing fact file for writing. A reader sees a complete file or none.
//! - There is one fact file per key. Of several writers of the same key, the
//!   file system lets exactly one link succeed, so no lock is needed between
//!   them or between processes (ADR-38). The others get [`PutOutcome::Exists`].
//! - The digest is only a file name, there so that ids of any length and
//!   characters make a name every file system accepts. It never decides whether
//!   two facts are the same: [`FactStore`] says where that is decided (REQ-2).
//! - A differing observation is kept whole, apart from the facts, with the id of
//!   the observation it differs from and the fields in which it differs. It is
//!   never merged into a fact file (ADR-40, ADR-43).
//! - An unreadable input is kept as a record of its digest, its size, why it was
//!   refused and when, and never as its bytes (ADR-42); there is one record per
//!   digest, whichever copy was recorded first.
//! - Every file is read back through checked mappers, and a file that cannot be
//!   read is an error, never skipped.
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
//! `reported_cost`, `attributes`, in the order the fields are declared.
//!
//! An unreadable-input record is
//!
//! ```text
//! {"v":1, "digest":"<64 lowercase hex>", "size":<u64>, "reason":"…",
//!  "received_at":<i64>, "adapter":{"name":"…","version":"…"}}
//! ```
//!
//! where `digest` is the SHA-256 of the input's bytes, `size` their number and
//! `reason` says what was wrong with the input without quoting it. Nothing of
//! the input itself is written.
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
//! # Opening
//!
//! [`FileLedger::open`] creates the directory tree when it is missing, syncing
//! the parent of each directory it creates, and removes the `.tmp-` files an
//! interrupted write left in it. A process that opens the directory while
//! another is in the middle of a write can remove that writer's temporary file;
//! the writer's link then fails with [`StoreError::Io`], and the write can be
//! repeated. Open the ledger before starting writers.
//!
//! On a system that cannot open a directory to sync it, the directory sync is
//! skipped and the file is still synced before it gets its name.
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
//!   temporary file is removed (or the next open removes it). After the link,
//!   the fact file is in place complete, even when a later step (the directory
//!   sync, removing the temporary file) returned the error; running the intake
//!   again finds it and counts it as the same.
//! - [`StoreError::Unreadable`]: the file named in `location` is cut short, is
//!   not JSON, is of an unknown version, holds a value the domain refuses (an
//!   empty id, a text that is not a decimal, a UUID that is not hyphenated
//!   lowercase, an attribute name twice), is under a name that is not its
//!   key's, or is an entry the layout does not allow (a symlink, a stray file).

mod dto;

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

use crate::app::ports::{
    DifferingLog, Envelope, FactStore, InputDigest, PutOutcome, Scope, StoreError, UnreadableInput,
    UnreadableLog,
};
use crate::domain::ids::ObservationId;
use crate::domain::nonempty::NonEmpty;
use crate::domain::observation::{Fact, FactField, Observation, ObservationKey, SourcePath};

/// Makes the temporary names of the records written by this process differ.
static TEMPORARY_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The prefix of a file that is being written.
const TEMP_PREFIX: &str = ".tmp-";

/// The extension of a stored document.
const DOCUMENT_SUFFIX: &str = ".json";

/// Both paths, in the order their directories are created.
const PATHS: [SourcePath; 2] = [SourcePath::Event, SourcePath::Transcript];

/// The ledger's observations and differing observations, kept as files under
/// one directory.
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
    /// Opens the ledger in `dir`: creates the directory tree when it is
    /// missing and removes the temporary files an interrupted write left.
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        let ledger = Self {
            root: dir.to_path_buf(),
        };
        for path in PATHS {
            for directory in [ledger.facts_dir(path), ledger.differing_dir(path)] {
                create_durably(&directory, "a ledger directory")?;
            }
        }
        create_durably(&ledger.unreadable_root(), "a ledger directory")?;
        ledger.sweep_temporaries()?;
        Ok(ledger)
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

    /// Where the differing observation `id` of `key` goes.
    fn differing_slot(&self, key: &ObservationKey, id: &ObservationId) -> Slot {
        let dir = self.differing_dir(key.path()).join(key_digest(key));
        let file = dir.join(format!("{}{DOCUMENT_SUFFIX}", id.as_uuid().hyphenated()));
        Slot { dir, file }
    }

    /// Removes the temporary files of writes that did not finish.
    fn sweep_temporaries(&self) -> Result<(), StoreError> {
        let mut entries = leaf_entries(&self.facts_root())?;
        entries.extend(leaf_entries(&self.differing_root())?);
        entries.extend(list(&self.unreadable_root(), Level::Files)?);
        for entry in entries {
            if entry.kind == EntryKind::Temporary {
                match fs::remove_file(&entry.path) {
                    Ok(()) => {}
                    // Another opener removed it first: it is gone, as asked.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(io_at("removing a stale temporary file", &entry.path)(error));
                    }
                }
            }
        }
        Ok(())
    }

    /// Reads the unreadable-input record at `path` and checks that it is under
    /// the name of the digest it holds.
    fn read_unreadable_file(&self, path: &Path) -> Result<InputDigest, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading an unreadable-input record", path))?;
        let digest = dto::decode_unreadable(&bytes, &location)?;
        if self.unreadable_slot(&digest).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the record is not under the name of the digest it holds".to_owned(),
            });
        }
        Ok(digest)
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
    /// key's directory and its own id's name.
    fn read_differing_file(&self, path: &Path) -> Result<Observation, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a differing record", path))?;
        let record = dto::decode_differing(&bytes, &location)?;
        let observation = record.observation;
        if self
            .differing_slot(observation.key(), observation.id())
            .file
            != path
        {
            return Err(StoreError::Unreadable {
                location,
                reason: "the record is not under the directory of the key it holds, \
                         or not under the name of its own id"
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
        let temp_name = observation.id().as_uuid().hyphenated().to_string();
        match write_once(&slot, &temp_name, &bytes, "fact file", false)? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_fact_file(&slot.file)?)),
        }
    }

    fn all(&self, scope: &Scope) -> Result<Vec<Observation>, StoreError> {
        let mut found: Vec<(String, Observation)> = Vec::new();
        for entry in leaf_entries(&self.facts_root())? {
            if entry.kind != EntryKind::Document {
                continue;
            }
            let observation = self.read_fact_file(&entry.path)?;
            if in_scope(scope, observation.fact()) {
                found.push((observation.key().canonical(), observation));
            }
        }
        found.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(found
            .into_iter()
            .map(|(_, observation)| observation)
            .collect())
    }
}

impl DifferingLog for FileLedger {
    fn record(
        &self,
        received: &Observation,
        envelope: &Envelope,
        stored: ObservationId,
        fields: &NonEmpty<FactField>,
    ) -> Result<(), StoreError> {
        let slot = self.differing_slot(received.key(), received.id());
        let bytes = dto::encode_differing(received, envelope, stored, fields)?;
        // Either outcome leaves the record in place: `AlreadyThere` is the same
        // received observation recorded twice.
        let temp_name = received.id().as_uuid().hyphenated().to_string();
        write_once(&slot, &temp_name, &bytes, "differing record", true)?;
        Ok(())
    }

    fn keys(&self) -> Result<BTreeSet<ObservationKey>, StoreError> {
        let mut keys = BTreeSet::new();
        for entry in leaf_entries(&self.differing_root())? {
            if entry.kind == EntryKind::Document {
                keys.insert(self.read_differing_file(&entry.path)?.key().clone());
            }
        }
        Ok(keys)
    }
}

impl UnreadableLog for FileLedger {
    fn record(&self, input: &UnreadableInput, envelope: &Envelope) -> Result<(), StoreError> {
        let slot = self.unreadable_slot(input.digest());
        let bytes = dto::encode_unreadable(input, envelope)?;
        // Either outcome leaves the record in place: `AlreadyThere` is the same
        // input recorded twice. The temporary name is unique, so only the final
        // link decides that.
        let number = TEMPORARY_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp_name = format!(
            "{}-{}-{number}",
            input.digest().as_str(),
            std::process::id()
        );
        write_once(&slot, &temp_name, &bytes, "unreadable-input record", false)?;
        Ok(())
    }

    fn count(&self) -> Result<u64, StoreError> {
        let mut count: u64 = 0;
        for entry in list(&self.unreadable_root(), Level::Files)? {
            if entry.kind == EntryKind::Document {
                self.read_unreadable_file(&entry.path)?;
                // One step per file in a directory: the count cannot reach `u64::MAX`.
                count = count.saturating_add(1);
            }
        }
        Ok(count)
    }
}

/// Whether `fact` belongs to `scope`.
fn in_scope(scope: &Scope, fact: &Fact) -> bool {
    match scope {
        Scope::All => true,
        Scope::Session(session) => fact.session() == session,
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
    sha256_hex(&key.canonical())
}

/// The SHA-256 of `text`'s UTF-8 bytes, as lowercase hexadecimal.
fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
fn list(dir: &Path, level: Level) -> Result<Vec<Entry>, StoreError> {
    let what = "listing a ledger directory";
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(io_at(what, dir))? {
        let entry = entry.map_err(io_at(what, dir))?;
        let file_type = entry.file_type().map_err(io_at(what, dir))?;
        let path = entry.path();
        let Ok(name) = entry.file_name().into_string() else {
            return Err(not_of_the_ledger(&path));
        };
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
/// fails when the name exists instead of replacing it. With `shared_id`, a
/// temporary file of the same id already there is another writer of the same
/// document, and counts as the document being there.
fn write_once(
    slot: &Slot,
    temp_name: &str,
    bytes: &[u8],
    kind: &str,
    shared_id: bool,
) -> Result<Linked, StoreError> {
    create_durably(&slot.dir, &format!("a {kind}"))?;
    let temp = slot.dir.join(format!("{TEMP_PREFIX}{temp_name}"));
    let writing = format!("writing a temporary {kind}");
    let created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp);
    let mut file = match created {
        Ok(file) => file,
        Err(error) if shared_id && error.kind() == io::ErrorKind::AlreadyExists => {
            return Ok(Linked::AlreadyThere);
        }
        Err(error) => return Err(io_at(&writing, &temp)(error)),
    };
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

/// Removes the temporary file of a write whose link succeeded or found the name
/// taken. A file already gone was removed by another process's sweep, which is
/// what was asked.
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
/// remove the file is not reported over it; the next [`FileLedger::open`] sweeps
/// whatever is left.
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
}
