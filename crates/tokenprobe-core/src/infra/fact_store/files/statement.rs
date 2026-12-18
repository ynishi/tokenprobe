//! The store of work statements over the files of the ledger, and the shape of
//! their files (ADR-111).
//!
//! A statement is named by the digest of its work and of the statement it
//! follows, and filed in the directory of its work's digest, as a placement is
//! in the directory of its subject's: so that the statements of a piece of work
//! are one chain and a file that cannot be read still says whose it is. It is
//! written by [`write_once`] and is a kind of the ledger's format 2: the first
//! write raises the marker of the ledger before the file is made (see
//! [`FileLedger::raise_format`]). The layout, the rules and the members are in
//! the module doc of [`super`].
//!
//! ```text
//! work        = digest("statement work\n<work id>")
//! put_statement(CheckedStatement)
//!                key = digest("work statement\n<work>\n<the key it follows, or first>")
//!                raise the marker, encode ─> work_statements/v1/<work>/<key>.json, once
//!                   AlreadyThere ─> read it back ─> Exists(kept)
//! statements()   work_statements/v1/<work>/ ─> each file read, and checked to be under
//!                the name its work and the statement it follows give
//!                   ─> every statement with its key, and every file that could not be
//!                      read with the name of its directory
//! write   WorkStatement ──(total)──> DTO ──serde_json──> bytes
//! read    bytes ──version first, then serde_json──> DTO ──(checked)──> the statement
//!                  └─ not JSON, unknown version, unknown or missing member, an id or a
//!                     key the domain refuses, a word that is not one
//!                          ─> StoreError::Unreadable { location, reason }
//! ```
//!
//! Invariants:
//!
//! - The store decides nothing: it never compares two statements and does not
//!   say whether the statements of a piece of work make one chain
//!   ([`WorkStatements::new`](crate::domain::work::WorkStatements::new) does).
//! - Nothing is written, the marker included, before the marker is at the format
//!   of the kind; when it cannot be raised the put fails and no file is made.
//! - A file is read only under the name of what it holds. A stray entry is
//!   [`StoreError::Unreadable`], never skipped; a statement file that cannot be
//!   read or is under another name is returned with the name of its directory
//!   and the walk goes on (ADR-85); a temporary file is skipped. A ledger of
//!   format 1 has no directory of statements, and no statement.
//! - Every member is written; one that may be absent is `null` when it is, and
//!   a file that leaves it out is refused, so nothing is filled in. The one
//!   exception is `tool_call` (ADR-112): only a tool's statement writes it,
//!   and a file without it is a command's, as every file before it was. A
//!   command's statement is written without it, byte for byte as before. A time is
//!   data: it is neither the name of the file nor compared. No file holds a
//!   path: ids and words only.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

use crate::app::ports::statement::{FoundStatements, StatementStore};
use crate::app::ports::{AdapterId, PutOutcome, StoreError};
use crate::domain::hex::lower_hex;
use crate::domain::ids::SessionId;
use crate::domain::time::Timestamp;
use crate::domain::uncounted::DamagedFile;
use crate::domain::work::{
    CheckedStatement, KeptWorkStatement, StatementKey, WorkId, WorkStated, WorkStatement,
};

use super::dto::{
    AdapterDto, Kind, VERSION, adapter_from_dto, adapter_to_dto, parse, serialize, text_id,
    unreadable,
};
use super::work_dto::{ToolCallDto, made_by_from_dto, tool_call_to_dto};
use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, io_at, list, reason_of, write_once,
};

/// What the text of the name of a work's directory begins with, so that it
/// cannot be the text of the name of anything else.
const WORK_PREFIX: &str = "statement work\n";

/// What the text of the name of a statement begins with.
const STATEMENT_PREFIX: &str = "work statement\n";

/// What the text says for the statement that has none to follow.
const FIRST: &str = "first";

impl StatementStore for FileLedger {
    fn put_statement(
        &self,
        checked: &CheckedStatement,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptWorkStatement>, StoreError> {
        let statement = checked.statement();
        let work = work_digest(statement.work());
        let key = statement_key(&work, statement.after());
        let slot = self.statement_slot(&work, &key);
        let bytes = encode_statement(statement, adapter)?;
        self.raise_format(Kind::WorkStatements.format())?;
        match write_once(&slot, &key.to_hex(), &bytes, "work statement file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_statement_file(&slot.file)?)),
        }
    }

    fn statements(&self) -> Result<FoundStatements, StoreError> {
        // Nothing written yet is no directory, and no statement.
        let mut found = FoundStatements::default();
        for directory in list(&self.statements_root(), Level::Directories)? {
            let work = directory_name(&directory.path);
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    match self.read_statement_file(&entry.path) {
                        Ok(statement) => found.kept.push(statement),
                        Err(error) => found.unread.push((
                            work.clone(),
                            DamagedFile::new(self.relative(&entry.path), reason_of(error)),
                        )),
                    }
                }
            }
        }
        Ok(found)
    }

    fn work_name(&self, work: &WorkId) -> String {
        work_digest(work)
    }
}

impl FileLedger {
    fn statements_root(&self) -> PathBuf {
        self.root.join("work_statements").join("v1")
    }

    /// Where the statement named `key` of the work named `work` goes: in the
    /// directory of the work.
    fn statement_slot(&self, work: &str, key: &StatementKey) -> Slot {
        let dir = self.statements_root().join(work);
        let file = dir.join(format!("{}{DOCUMENT_SUFFIX}", key.to_hex()));
        Slot { dir, file }
    }

    /// Reads the statement file at `path` and checks that it is under the name
    /// its work and the statement it follows give.
    fn read_statement_file(&self, path: &Path) -> Result<KeptWorkStatement, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a work statement file", path))?;
        let statement = decode_statement(&bytes, &location)?;
        let work = work_digest(statement.work());
        let key = statement_key(&work, statement.after());
        if self.statement_slot(&work, &key).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the work and the statement it \
                         follows that it holds"
                    .to_owned(),
            });
        }
        Ok(KeptWorkStatement::new(key, statement))
    }
}

/// The name of the directory at `path`. A walk lists only names that are
/// text, so the name is always there.
fn directory_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The name of the directory of `work`: the lowercase hexadecimal SHA-256 of
/// its text. An id has no line break, so the text cannot be read two ways.
fn work_digest(work: &WorkId) -> String {
    lower_hex(&Sha256::digest(
        format!("{WORK_PREFIX}{}", work.as_str()).as_bytes(),
    ))
}

/// The one text a statement is named by: the name of its work and the key of
/// the statement it follows, or `first`.
fn statement_name_text(work: &str, after: Option<&StatementKey>) -> String {
    let follows = match after {
        None => FIRST.to_owned(),
        Some(key) => key.to_hex(),
    };
    format!("{STATEMENT_PREFIX}{work}\n{follows}")
}

/// The key that names a statement of the work named `work` that follows
/// `after`: a name and nothing more.
fn statement_key(work: &str, after: Option<&StatementKey>) -> StatementKey {
    let digest: [u8; 32] = Sha256::digest(statement_name_text(work, after).as_bytes()).into();
    StatementKey::from_sha256(&digest)
}

// ---- the file -------------------------------------------------------------------

/// Reads a member that may be `null`, and refuses a file that leaves it out:
/// with a reader of its own, a missing member is an error and not `None`.
fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// What a statement says, as its file writes it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StatedDto {
    Done,
    Dropped,
}

fn stated_to_dto(says: WorkStated) -> StatedDto {
    match says {
        WorkStated::Done => StatedDto::Done,
        WorkStated::Dropped => StatedDto::Dropped,
    }
}

fn stated_from_dto(says: StatedDto) -> WorkStated {
    match says {
        StatedDto::Done => WorkStated::Done,
        StatedDto::Dropped => WorkStated::Dropped,
    }
}

/// The file of one work statement.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatementFileDto {
    /// The version of the format.
    v: u64,
    /// The command that received the statement, with its version (ADR-38).
    adapter: AdapterDto,
    /// The work it is said of.
    work: String,
    /// What it says.
    says: StatedDto,
    /// The name of the statement of the same work it follows, `null` for the
    /// first: 64 lowercase hexadecimal characters.
    #[serde(deserialize_with = "present_or_null")]
    after: Option<String>,
    /// When it was received, in nanoseconds since the Unix epoch.
    made_at: i64,
    /// The session the command ran in, or `null`; for a tool, the session of
    /// its call.
    #[serde(deserialize_with = "present_or_null")]
    made_in: Option<String>,
    /// The tool call that made the statement (ADR-112). A command's statement
    /// is written without the member, so its bytes are as before ADR-112, and
    /// a file without it is a command's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_call: Option<ToolCallDto>,
}

/// The bytes of the file that holds `statement`, received by `adapter`.
fn encode_statement(statement: &WorkStatement, adapter: &AdapterId) -> Result<Vec<u8>, StoreError> {
    let dto = StatementFileDto {
        v: VERSION,
        adapter: adapter_to_dto(adapter),
        work: statement.work().as_str().to_owned(),
        says: stated_to_dto(statement.says()),
        after: statement.after().map(StatementKey::to_hex),
        made_at: statement.made_at().as_unix_nanos(),
        made_in: statement
            .made_in()
            .map(|session| session.as_str().to_owned()),
        tool_call: tool_call_to_dto(statement.by()),
    };
    serialize(&dto, "serializing a work statement file")
}

/// The statement held by the file `bytes`, read from `location`, every member
/// checked.
fn decode_statement(bytes: &[u8], location: &str) -> Result<WorkStatement, StoreError> {
    let dto: StatementFileDto = parse(bytes, location)?;
    statement_from_dto(dto).map_err(|reason| unreadable(location, reason))
}

fn statement_from_dto(dto: StatementFileDto) -> Result<WorkStatement, String> {
    adapter_from_dto(dto.adapter)?;
    let after = dto
        .after
        .map(|text| {
            StatementKey::from_hex(&text)
                .map_err(|error| format!("the statement followed is not valid: {error}"))
        })
        .transpose()?;
    let made_in = dto
        .made_in
        .map(|text| text_id::<SessionId>(&text, "the session the statement was made in"))
        .transpose()?;
    let by = made_by_from_dto(made_in, dto.tool_call)?;
    Ok(WorkStatement::new(
        text_id::<WorkId>(&dto.work, "the work id")?,
        stated_from_dto(dto.says),
        after,
        Timestamp::from_unix_nanos(dto.made_at),
        by,
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::domain::ids::{AgentId, ToolCallId};
    use crate::domain::link::sighting::CallKey;
    use crate::domain::observation::SeenPlace;
    use crate::domain::placement::ChainBreakage;
    use crate::domain::work::{MadeBy, StatementsOf, WorkStatements};

    /// A ledger in a directory of its own, opened to write, and removed when
    /// the test ends.
    struct Ledger {
        dir: PathBuf,
        ledger: FileLedger,
    }

    impl Ledger {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join("tokenprobe-ledger-unit")
                .join(format!("statement-{name}-{}", std::process::id()));
            if dir.exists() {
                fs::remove_dir_all(&dir).expect("the old directory is removed");
            }
            let ledger = FileLedger::open(&dir).expect("opened");
            Self { dir, ledger }
        }
    }

    impl Drop for Ledger {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn adapter() -> AdapterId {
        AdapterId::new("tokenprobe-work", "1.0.0").expect("a valid adapter")
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn statement(work_id: &str, says: WorkStated, after: Option<StatementKey>) -> WorkStatement {
        WorkStatement::new(
            work(work_id),
            says,
            after,
            Timestamp::from_unix_nanos(1_700_000_000_000_000_000),
            MadeBy::Command {
                made_in: Some(SessionId::try_from("sess_01").expect("valid")),
            },
        )
    }

    /// `statement`, as if the intake had accepted it.
    fn checked(statement: &WorkStatement) -> CheckedStatement {
        CheckedStatement::unchecked(statement.clone())
    }

    fn marker(ledger: &Ledger) -> String {
        fs::read_to_string(ledger.dir.join("ledger.json")).expect("the marker")
    }

    #[test]
    fn a_work_and_a_statement_are_named_by_their_texts() {
        assert_eq!(
            work_digest(&work("w")),
            lower_hex(&Sha256::digest(b"statement work\nw"))
        );
        let named = work_digest(&work("w"));
        assert_eq!(
            statement_name_text(&named, None),
            format!("work statement\n{named}\nfirst")
        );
        let after = StatementKey::from_sha256(&[0xcd; 32]);
        assert_eq!(
            statement_name_text(&named, Some(&after)),
            format!("work statement\n{named}\n{}", "cd".repeat(32))
        );
        assert_ne!(
            statement_key(&named, None),
            statement_key(&named, Some(&after))
        );
    }

    #[test]
    fn a_statement_is_written_with_every_member_and_read_back() {
        let first = statement("issue-12", WorkStated::Done, None);
        let bytes = encode_statement(&first, &adapter()).expect("encoded");
        assert_eq!(
            String::from_utf8(bytes.clone()).expect("text"),
            r#"{"v":1,"adapter":{"name":"tokenprobe-work","version":"1.0.0"},"work":"issue-12","says":"done","after":null,"made_at":1700000000000000000,"made_in":"sess_01"}"#
        );
        assert_eq!(decode_statement(&bytes, "here").expect("read"), first);

        let next = WorkStatement::new(
            work("issue-12"),
            WorkStated::Dropped,
            Some(StatementKey::from_sha256(&[0xab; 32])),
            Timestamp::from_unix_nanos(2),
            MadeBy::Command { made_in: None },
        );
        let bytes = encode_statement(&next, &adapter()).expect("encoded");
        assert_eq!(decode_statement(&bytes, "here").expect("read"), next);

        // A file written before the member was added is a command's.
        let before = r#"{"v":1,"adapter":{"name":"tokenprobe-work","version":"1.0.0"},"work":"issue-12","says":"done","after":null,"made_at":1700000000000000000,"made_in":"sess_01"}"#;
        assert_eq!(
            decode_statement(before.as_bytes(), "here").expect("read"),
            first
        );

        let by_tool = WorkStatement::new(
            work("issue-12"),
            WorkStated::Done,
            None,
            Timestamp::from_unix_nanos(3),
            MadeBy::Tool {
                call: CallKey::new(
                    SessionId::try_from("sess_01").expect("valid"),
                    ToolCallId::try_from("toolu_01").expect("valid"),
                ),
                run: SeenPlace::Agent(AgentId::try_from("agent_01").expect("valid")),
            },
        );
        let bytes = encode_statement(&by_tool, &adapter()).expect("encoded");
        let text = String::from_utf8(bytes.clone()).expect("text");
        assert!(
            text.ends_with(
                r#""made_in":"sess_01","tool_call":{"call":"toolu_01","run":{"agent":"agent_01"}}}"#
            ),
            "{text}"
        );
        assert_eq!(decode_statement(&bytes, "here").expect("read"), by_tool);
        // A tool call with no session it was made in is refused.
        let no_session = text.replace(r#""made_in":"sess_01""#, r#""made_in":null"#);
        assert!(matches!(
            decode_statement(no_session.as_bytes(), "here"),
            Err(StoreError::Unreadable { .. })
        ));
    }

    #[test]
    fn a_member_of_a_statement_that_is_missing_or_not_listed_or_not_valid_is_refused() {
        let adapter = r#""adapter":{"name":"tokenprobe-work","version":"1.0.0"}"#;
        for text in [
            // made_in left out
            format!(r#"{{"v":1,{adapter},"work":"w","says":"done","after":null,"made_at":1}}"#),
            // after left out
            format!(r#"{{"v":1,{adapter},"work":"w","says":"done","made_at":1,"made_in":null}}"#),
            // a member not listed
            format!(
                r#"{{"v":1,{adapter},"work":"w","says":"done","after":null,"made_at":1,"made_in":null,"by":"x"}}"#
            ),
            // a word that is not one
            format!(
                r#"{{"v":1,{adapter},"work":"w","says":"finished","after":null,"made_at":1,"made_in":null}}"#
            ),
            // a key that is not one
            format!(
                r#"{{"v":1,{adapter},"work":"w","says":"done","after":"AB","made_at":1,"made_in":null}}"#
            ),
            // a work id the domain refuses
            format!(
                r#"{{"v":1,{adapter},"work":"","says":"done","after":null,"made_at":1,"made_in":null}}"#
            ),
            // another version
            format!(
                r#"{{"v":2,{adapter},"work":"w","says":"done","after":null,"made_at":1,"made_in":null}}"#
            ),
        ] {
            assert!(
                matches!(
                    decode_statement(text.as_bytes(), "here"),
                    Err(StoreError::Unreadable { .. })
                ),
                "{text}"
            );
        }
    }

    #[test]
    fn a_chain_of_statements_is_written_once_per_name_and_read_back_whole() {
        let ledger = Ledger::new("chain");
        let store = &ledger.ledger;
        assert_eq!(marker(&ledger), r#"{"v":1}"#);
        // A ledger with no statement reads as none, and is not raised by it.
        assert_eq!(
            store.statements().expect("read"),
            FoundStatements::default()
        );
        assert_eq!(marker(&ledger), r#"{"v":1}"#);

        let first = statement("a", WorkStated::Done, None);
        assert_eq!(
            store
                .put_statement(&checked(&first), &adapter())
                .expect("kept"),
            PutOutcome::Created
        );
        assert_eq!(marker(&ledger), r#"{"v":2}"#);
        // The same name again is the one kept, whatever it says.
        let again = statement("a", WorkStated::Dropped, None);
        let head = match store
            .put_statement(&checked(&again), &adapter())
            .expect("kept")
        {
            PutOutcome::Exists(kept) => {
                assert_eq!(kept.statement(), &first);
                *kept.key()
            }
            other => panic!("expected the one kept, got {other:?}"),
        };
        let next = statement("a", WorkStated::Dropped, Some(head));
        store
            .put_statement(&checked(&next), &adapter())
            .expect("kept");
        store
            .put_statement(
                &checked(&statement("b", WorkStated::Done, None)),
                &adapter(),
            )
            .expect("kept");

        let found = store.statements().expect("read");
        assert!(found.unread.is_empty());
        assert_eq!(found.kept.len(), 3);
        let statements = WorkStatements::new(found.kept, BTreeSet::new());
        assert_eq!(
            statements.last(&work("a")).map(WorkStatement::says),
            Some(WorkStated::Dropped)
        );
        assert!(
            ledger
                .dir
                .join("work_statements")
                .join("v1")
                .join(work_digest(&work("b")))
                .is_dir()
        );
    }

    #[test]
    fn a_statement_file_that_cannot_be_read_names_its_work_and_stops_nothing() {
        let ledger = Ledger::new("unread");
        let store = &ledger.ledger;
        store
            .put_statement(
                &checked(&statement("a", WorkStated::Done, None)),
                &adapter(),
            )
            .expect("kept");
        let name = store.work_name(&work("b"));
        let dir = ledger.dir.join("work_statements").join("v1").join(&name);
        fs::create_dir_all(&dir).expect("made");
        fs::write(dir.join(format!("{}.json", "ab".repeat(32))), b"{\"v\":1,").expect("written");

        let found = store.statements().expect("read");
        assert_eq!(found.kept.len(), 1);
        assert_eq!(found.unread.len(), 1);
        for (unread, file) in &found.unread {
            assert_eq!(unread, &name);
            assert!(file.location().starts_with("work_statements"), "{file:?}");
        }
        let statements = WorkStatements::new(found.kept, BTreeSet::from([work("b")]));
        assert_eq!(
            statements.of(&work("b")),
            StatementsOf::Broken(ChainBreakage::Unread)
        );
        assert_eq!(
            statements.last(&work("a")).map(WorkStatement::says),
            Some(WorkStated::Done)
        );
    }
}
