//! The store of the records of tool calls (ties and tool uses), of the starts
//! of subagents' runs and of the instructions calls answer, over the files of
//! the ledger.
//!
//! Each record is named by the digest of its key and written by [`write_once`];
//! all five (the work tool calls of ADR-112 among them, named by the id of the
//! call alone) are kinds of the ledger's format 2, with a kind of disputes each:
//! the first write raises the marker of the ledger before the file is made (see
//! [`FileLedger::raise_format`]). The layout, the rules and an example of each
//! file are in the module doc of [`super`].
//!
//! ```text
//! put_*      name = digest("<kind>\n<the ids of the key, one to a line>")
//!            raise the marker, encode ─> <kind>/v1/<hh>/<name>.json, once
//!               AlreadyThere ─> read it back ─ equal to the given? ─> Exists(kept)
//!                                            └ not equal ─> <disputes>/v1/<hh>/<dispute>.json,
//!                                                          once ─> Disputed(kept)
//!            dispute = digest("dispute\n<name>\n<digest of the dispute file's bytes>")
//! read       <kind>/v1/ ─> each file read, and checked to be under the name its key
//!                          gives ─> the records by key
//!            <disputes>/v1/ ─> each file read, and checked to be under the name its
//!                          key and its bytes give ─> the keys disputed
//! lookup     (tie_of, work_tool_call: one record by its name; ADR-112)
//!            <disputes>/v1/ walked: one of the name ─> Disputed ; one unreadable ─> Damaged
//!            <kind>/v1/<hh>/<name>.json  none ─> NotSeen ; read ─> Kept ; else ─> Damaged
//! ```
//!
//! Invariants:
//!
//! - A record is never rewritten. A second record of its key that is not equal
//!   to it is kept whole, apart, and the key is read as disputed; the first is
//!   not replaced and no record is chosen (ADR-43).
//! - The same dispute received again is one file: its name is made from the
//!   bytes it holds.
//! - Nothing is written, the marker included, before the marker is at the format
//!   of the kind; when it cannot be raised the put fails and no file is made.
//! - A file is read only under the name of what it holds. A stray entry is
//!   [`StoreError::Unreadable`], never skipped; a file that cannot be read or is
//!   under another name is returned beside the values as a damaged file and the
//!   walk goes on (ADR-85). A damaged dispute costs the dispute it held. A ledger
//!   of format 1 has none of these directories, and no record.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::app::ports::tie::{InstructionStore, Lookup, RunStartStore, ToolCallStore};
use crate::app::ports::{AdapterId, Gathered, PutOutcome, StoreError};
use crate::domain::hex::lower_hex;
use crate::domain::ids::ToolCallId;
use crate::domain::instruction::{CallInstruction, CallInstructions};
use crate::domain::link::sighting::CallKey;
use crate::domain::observation::SeenPlace;
use crate::domain::tie::{
    Kept, RunStart, RunStarts, ToolCallRecords, ToolCallTie, TranscriptToolUse, WorkToolCall,
};
use crate::domain::uncounted::{Damaged, DamagedFile};

use super::dto::Kind;
use super::work::slot_under;
use super::{EntryKind, FileLedger, Level, Linked, io_at, list, reason_of, tie_dto, write_once};

/// What the text of the name of a dispute begins with.
const DISPUTE_PREFIX: &str = "dispute\n";

/// The shape of one kind of record and of its disputes: where they go, how they
/// are written and read, and the name a record's key gives.
struct Shape<T> {
    /// The kind of the records.
    kind: Kind,
    /// The directory of the records, below the root of the ledger.
    kept: &'static str,
    /// The directory of the disputes.
    disputes: &'static str,
    /// What a file of the kind is called in an error.
    file: &'static str,
    /// What a dispute file of the kind is called in an error.
    dispute_file: &'static str,
    /// The bytes of the file of a record.
    encode: fn(&T, &AdapterId) -> Result<Vec<u8>, StoreError>,
    /// The record a file holds.
    decode: fn(&[u8], &str) -> Result<T, StoreError>,
    /// The name of the file of a record: its key and nothing else.
    name: fn(&T) -> String,
}

fn tie_shape() -> Shape<ToolCallTie> {
    Shape {
        kind: Kind::ToolCallTies,
        kept: "tool_call_ties",
        disputes: "tie_disputes",
        file: "tool call tie file",
        dispute_file: "tool call tie dispute file",
        encode: tie_dto::encode_tie,
        decode: tie_dto::decode_tie,
        name: |tie| tie_name(tie.key()),
    }
}

fn tool_use_shape() -> Shape<TranscriptToolUse> {
    Shape {
        kind: Kind::TranscriptToolUses,
        kept: "transcript_tool_uses",
        disputes: "tool_use_disputes",
        file: "transcript tool use file",
        dispute_file: "transcript tool use dispute file",
        encode: tie_dto::encode_tool_use,
        decode: tie_dto::decode_tool_use,
        name: |used| tool_use_name(used.key(), &used.run().place()),
    }
}

fn work_tool_call_shape() -> Shape<WorkToolCall> {
    Shape {
        kind: Kind::WorkToolCalls,
        kept: "work_tool_calls",
        disputes: "work_tool_call_disputes",
        file: "work tool call file",
        dispute_file: "work tool call dispute file",
        encode: tie_dto::encode_work_tool_call,
        decode: tie_dto::decode_work_tool_call,
        name: |kept| work_tool_call_name(kept.call()),
    }
}

fn run_start_shape() -> Shape<RunStart> {
    Shape {
        kind: Kind::RunStarts,
        kept: "run_starts",
        disputes: "run_start_disputes",
        file: "run start file",
        dispute_file: "run start dispute file",
        encode: tie_dto::encode_run_start,
        decode: tie_dto::decode_run_start,
        name: |start| {
            digest_of(&format!(
                "run start\n{}\n{}",
                start.session().as_str(),
                start.agent().as_str()
            ))
        },
    }
}

fn instruction_shape() -> Shape<CallInstruction> {
    Shape {
        kind: Kind::CallInstructions,
        kept: "call_instructions",
        disputes: "call_instruction_disputes",
        file: "call instruction file",
        dispute_file: "call instruction dispute file",
        encode: tie_dto::encode_instruction,
        decode: tie_dto::decode_instruction,
        name: |given| {
            digest_of(&format!(
                "call instruction\n{}\n{}\n{}",
                given.session().as_str(),
                given.agent().as_str(),
                given.request().as_str()
            ))
        },
    }
}

impl ToolCallStore for FileLedger {
    fn put_tie(
        &self,
        tie: &ToolCallTie,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<ToolCallTie>, StoreError> {
        self.put_record(&tie_shape(), tie, adapter)
    }

    fn put_tool_use(
        &self,
        used: &TranscriptToolUse,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<TranscriptToolUse>, StoreError> {
        self.put_record(&tool_use_shape(), used, adapter)
    }

    fn tool_call_records(&self) -> Result<Gathered<ToolCallRecords>, StoreError> {
        let mut damaged = Damaged::default();
        let (ties, tie_disputes) = self.gather(&tie_shape(), &mut damaged)?;
        let (uses, use_disputes) = self.gather(&tool_use_shape(), &mut damaged)?;
        let records = ToolCallRecords::new(ties, tie_disputes, uses, use_disputes);
        Ok(Gathered::new(records, damaged))
    }

    fn tie_of(&self, key: &CallKey) -> Result<Lookup<ToolCallTie>, StoreError> {
        self.lookup(&tie_shape(), &tie_name(key))
    }

    fn put_work_tool_call(
        &self,
        call: &WorkToolCall,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<WorkToolCall>, StoreError> {
        self.put_record(&work_tool_call_shape(), call, adapter)
    }

    fn work_tool_call(&self, call: &ToolCallId) -> Result<Lookup<WorkToolCall>, StoreError> {
        self.lookup(&work_tool_call_shape(), &work_tool_call_name(call))
    }
}

impl RunStartStore for FileLedger {
    fn put_run_start(
        &self,
        start: &RunStart,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<RunStart>, StoreError> {
        self.put_record(&run_start_shape(), start, adapter)
    }

    fn run_starts(&self) -> Result<Gathered<RunStarts>, StoreError> {
        let mut damaged = Damaged::default();
        let (starts, disputes) = self.gather(&run_start_shape(), &mut damaged)?;
        let kept = Kept::new(
            starts
                .into_iter()
                .map(|start| (start.kept_key(), start.by().clone())),
            disputes.iter().map(RunStart::kept_key),
        );
        Ok(Gathered::new(RunStarts::new(kept), damaged))
    }
}

impl InstructionStore for FileLedger {
    fn put_instruction(
        &self,
        given: &CallInstruction,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<CallInstruction>, StoreError> {
        self.put_record(&instruction_shape(), given, adapter)
    }

    fn call_instructions(&self) -> Result<Gathered<CallInstructions>, StoreError> {
        let mut damaged = Damaged::default();
        let (given, disputes) = self.gather(&instruction_shape(), &mut damaged)?;
        let kept = Kept::new(
            given
                .into_iter()
                .map(|one| (one.kept_key(), one.answers().clone())),
            disputes.iter().map(CallInstruction::kept_key),
        );
        Ok(Gathered::new(CallInstructions::new(kept), damaged))
    }
}

impl FileLedger {
    fn kind_root(&self, directory: &str) -> PathBuf {
        self.root.join(directory).join("v1")
    }

    /// Keeps `value` under the name of its key, or, when the name holds a record
    /// that is not equal to it, keeps it apart as a dispute of the key.
    fn put_record<T: PartialEq>(
        &self,
        shape: &Shape<T>,
        value: &T,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<T>, StoreError> {
        let name = (shape.name)(value);
        let slot = slot_under(&self.kind_root(shape.kept), &name);
        let bytes = (shape.encode)(value, adapter)?;
        self.raise_format(shape.kind.format())?;
        match write_once(&slot, &name, &bytes, shape.file)? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => {
                let kept = self.read_record(shape, &slot.file)?;
                if kept == *value {
                    return Ok(PutOutcome::Exists(kept));
                }
                let dispute = dispute_name(&name, &bytes);
                let apart = slot_under(&self.kind_root(shape.disputes), &dispute);
                // The same dispute received again is the file that is there.
                write_once(&apart, &dispute, &bytes, shape.dispute_file)?;
                Ok(PutOutcome::Disputed(kept))
            }
        }
    }

    /// Every record of the kind, and every dispute, read; a file that cannot be
    /// read is noted in `damaged` and the walk goes on.
    fn gather<T>(
        &self,
        shape: &Shape<T>,
        damaged: &mut Damaged,
    ) -> Result<(Vec<T>, Vec<T>), StoreError> {
        let mut kept = Vec::new();
        for directory in list(&self.kind_root(shape.kept), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_record(shape, &entry.path);
                    kept.extend(self.kept(read, &entry.path, damaged));
                }
            }
        }
        let mut disputes = Vec::new();
        for directory in list(&self.kind_root(shape.disputes), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_dispute(shape, &entry.path);
                    disputes.extend(self.kept(read, &entry.path, damaged));
                }
            }
        }
        Ok((kept, disputes))
    }

    /// The record named `name`, read by its name alone (ADR-112): disputed when
    /// a dispute of the name is kept, not seen when no file is under the name,
    /// damaged when the file under it, or a dispute file, cannot be read. A
    /// dispute's name is made from its bytes, so the disputes of the kind are
    /// walked (they are few); one that cannot be read may be of this name, so
    /// the record is then damaged rather than taken.
    fn lookup<T>(&self, shape: &Shape<T>, name: &str) -> Result<Lookup<T>, StoreError> {
        for directory in list(&self.kind_root(shape.disputes), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind != EntryKind::Document {
                    continue;
                }
                match self.read_dispute(shape, &entry.path) {
                    Ok(value) if (shape.name)(&value) == name => return Ok(Lookup::Disputed),
                    Ok(_) => {}
                    Err(error) => {
                        return Ok(Lookup::Damaged(DamagedFile::new(
                            self.relative(&entry.path),
                            reason_of(error),
                        )));
                    }
                }
            }
        }
        let slot = slot_under(&self.kind_root(shape.kept), name);
        match fs::symlink_metadata(&slot.file) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Lookup::NotSeen),
            Err(error) => return Err(io_at("reading a record file", &slot.file)(error)),
            Ok(_) => {}
        }
        Ok(match self.read_record(shape, &slot.file) {
            Ok(value) => Lookup::Kept(value),
            Err(error) => Lookup::Damaged(DamagedFile::new(
                self.relative(&slot.file),
                reason_of(error),
            )),
        })
    }

    /// Reads the record file at `path` and checks that it is under the name its
    /// key gives.
    fn read_record<T>(&self, shape: &Shape<T>, path: &Path) -> Result<T, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a record file", path))?;
        let value = (shape.decode)(&bytes, &location)?;
        if slot_under(&self.kind_root(shape.kept), &(shape.name)(&value)).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the key that it holds".to_owned(),
            });
        }
        Ok(value)
    }

    /// Reads the dispute file at `path` and checks that it is under the name its
    /// key and its bytes give.
    fn read_dispute<T>(&self, shape: &Shape<T>, path: &Path) -> Result<T, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a dispute file", path))?;
        let value = (shape.decode)(&bytes, &location)?;
        let name = dispute_name(&(shape.name)(&value), &bytes);
        if slot_under(&self.kind_root(shape.disputes), &name).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the key and the bytes that it \
                         holds"
                    .to_owned(),
            });
        }
        Ok(value)
    }
}

/// The lowercase hexadecimal SHA-256 of `text`.
fn digest_of(text: &str) -> String {
    lower_hex(&Sha256::digest(text.as_bytes()))
}

/// The name of the tie of the tool call `key`: the text `tool call tie`, the
/// session id and the tool call id, one to a line. An id has no line break, so
/// the text cannot be read two ways.
fn tie_name(key: &CallKey) -> String {
    digest_of(&format!(
        "tool call tie\n{}\n{}",
        key.session().as_str(),
        key.call().as_str()
    ))
}

/// The name of the work tool call of the id `call`: the text `work_tool_call`
/// and the id of the call, one to a line (ADR-112). The session is not in it:
/// the server that reads it knows the id alone.
fn work_tool_call_name(call: &ToolCallId) -> String {
    digest_of(&format!("work_tool_call\n{}", call.as_str()))
}

/// The name of the tool use of the tool call `key` in the file of `run`: the
/// text `tool use`, the session id, the tool call id, and `main` or `agent` and
/// the agent id, one to a line.
fn tool_use_name(key: &CallKey, run: &SeenPlace) -> String {
    let place = match run {
        SeenPlace::Main => "main".to_owned(),
        SeenPlace::Agent(agent) => format!("agent\n{}", agent.as_str()),
    };
    digest_of(&format!(
        "tool use\n{}\n{}\n{place}",
        key.session().as_str(),
        key.call().as_str()
    ))
}

/// The name of a dispute of the record named `name`, whose file is `bytes`: the
/// text `dispute`, the name, and the digest of the bytes, one to a line.
fn dispute_name(name: &str, bytes: &[u8]) -> String {
    digest_of(&format!(
        "{DISPUTE_PREFIX}{name}\n{}",
        lower_hex(&Sha256::digest(bytes))
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{AgentId, SessionId, ToolCallId};

    fn key() -> CallKey {
        CallKey::new(
            SessionId::try_from("sess_01").expect("valid"),
            ToolCallId::try_from("toolu_01").expect("valid"),
        )
    }

    #[test]
    fn a_record_is_named_by_the_ids_of_its_key() {
        assert_eq!(
            tie_name(&key()),
            digest_of("tool call tie\nsess_01\ntoolu_01")
        );
        let agent = SeenPlace::Agent(AgentId::try_from("agent_01").expect("valid"));
        assert_eq!(
            tool_use_name(&key(), &SeenPlace::Main),
            digest_of("tool use\nsess_01\ntoolu_01\nmain")
        );
        assert_eq!(
            tool_use_name(&key(), &agent),
            digest_of("tool use\nsess_01\ntoolu_01\nagent\nagent_01")
        );
        assert_ne!(
            tool_use_name(&key(), &SeenPlace::Main),
            tool_use_name(&key(), &agent),
            "one tool call in two runs' files is two records"
        );
        assert_ne!(tie_name(&key()), tool_use_name(&key(), &SeenPlace::Main));
        assert_eq!(
            work_tool_call_name(key().call()),
            digest_of("work_tool_call\ntoolu_01")
        );
    }

    #[test]
    fn a_dispute_is_named_by_its_key_and_its_bytes() {
        let name = tie_name(&key());
        assert_eq!(
            dispute_name(&name, b"one"),
            digest_of(&format!("dispute\n{name}\n{}", digest_of("one")))
        );
        assert_ne!(dispute_name(&name, b"one"), dispute_name(&name, b"two"));
    }

    #[test]
    fn the_records_and_their_disputes_are_kinds_of_format_2() {
        let added = [
            Kind::ToolCallTies,
            Kind::TieDisputes,
            Kind::TranscriptToolUses,
            Kind::ToolUseDisputes,
            Kind::RunStarts,
            Kind::RunStartDisputes,
            Kind::CallInstructions,
            Kind::CallInstructionDisputes,
            Kind::WorkToolCalls,
            Kind::WorkToolCallDisputes,
        ];
        for kind in added {
            assert_eq!(kind.format(), 2, "{kind:?}");
            assert!(Kind::ALL.contains(&kind), "{kind:?}");
        }
        assert_eq!(Kind::ALL.len(), 23);
        assert_eq!(super::super::dto::KNOWN, 2);
    }
}
