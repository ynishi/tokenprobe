//! The store of work placements, of their senders' keys and of work
//! declarations, over the files of the ledger.
//!
//! A placement is named by the digest of its subject and of the placement it
//! follows, and filed in the directory of its subject's digest, so that the
//! placements of a subject are one chain and a file that cannot be read still
//! says whose it is. A key's file is named by the digest of the key, and a
//! declaration's by the digest of its work. All three are written by
//! [`write_once`], and all three are kinds of the ledger's format 2: the first
//! write raises the marker of the ledger before the file is made (see
//! [`FileLedger::raise_format`]). The layout, the rules and the members of each
//! file are in the module doc of [`super`].
//!
//! ```text
//! subject      = digest("placement subject\nprompt\n<session>\n<prompt id>")
//!              | digest("placement subject\ncall\n<request id>")
//! put_placement  key = digest("work placement\n<subject>\n<the key it follows, or first>")
//!                raise the marker, encode ─> work_placements/v1/<subject>/<key>.json, once
//!                   AlreadyThere ─> read it back ─> Exists(kept)
//! placements()   work_placements/v1/<subject>/ ─> each file read, and checked to be under
//!                the name its subject and the placement it follows give
//!                   ─> every placement with its key, and every file that could not be
//!                      read with the name of its directory
//! put_sent_key   name = digest("placement key\n<key>")
//!                raise the marker, encode ─> work_placement_keys/v1/<hh>/<name>.json, once
//! sent_key(key)  look at the one name of the key ─> none | not a file | read and check
//! put_declaration name = digest("work declaration\n<work id>")
//!                raise the marker, encode ─> work_declarations/v1/<hh>/<name>.json, once
//! declarations() work_declarations/v1/ ─> each file read and checked ─> every declaration
//! ```
//!
//! Invariants:
//!
//! - The store decides nothing: it never compares two placements, two keys or
//!   two declarations, and does not say whether the placements of a subject
//!   make one chain ([`Placements::new`](crate::domain::placement::Placements::new)
//!   does).
//! - Nothing is written, the marker included, before the marker is at the format
//!   of the kind; when it cannot be raised the put fails and no file is made.
//! - A file is read only under the name of what it holds. A stray entry is
//!   [`StoreError::Unreadable`], never skipped; a placement or declaration file
//!   that cannot be read or is under another name is returned beside the values
//!   (a placement file with the name of its directory) and the walk goes on
//!   (ADR-85); a temporary file is skipped. A key's file is looked for by its
//!   name alone, and one that cannot be read fails the look. A ledger of format
//!   1 has none of the three directories, and no placement, key or declaration.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::app::ports::placement::{FoundPlacements, PlacementStore};
use crate::app::ports::{AdapterId, Found, PutOutcome, StoreError};
use crate::domain::hex::lower_hex;
use crate::domain::ids::SendKey;
use crate::domain::placement::{
    CheckedDeclaration, CheckedPlacement, KeptPlacement, PlacementKey, PlacementSubject, SentKey,
    WorkDeclaration,
};
use crate::domain::uncounted::{Damaged, DamagedFile};
use crate::domain::work::WorkId;

use super::dto::Kind;
use super::hook::is_present;
use super::work::slot_under;
use super::{
    DOCUMENT_SUFFIX, EntryKind, FileLedger, Level, Linked, Slot, io_at, list, placement_dto,
    reason_of, write_once,
};

/// What the text of the name of a subject begins with, so that it cannot be
/// the text of the name of anything else.
const SUBJECT_PREFIX: &str = "placement subject\n";

/// What the text of the name of a placement begins with.
const PLACEMENT_PREFIX: &str = "work placement\n";

/// What the text of the name of a sender's key begins with.
const KEY_PREFIX: &str = "placement key\n";

/// What the text of the name of a declaration begins with.
const DECLARATION_PREFIX: &str = "work declaration\n";

/// What the text says for the placement that has none to follow.
const FIRST: &str = "first";

impl PlacementStore for FileLedger {
    fn put_placement(
        &self,
        placement: &CheckedPlacement,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptPlacement>, StoreError> {
        let held = placement.placement();
        let subject = subject_digest(held.subject());
        let key = placement_key(&subject, held.after());
        let slot = self.placement_slot(&subject, &key);
        let bytes = placement_dto::encode_placement(held, adapter)?;
        self.raise_format(Kind::WorkPlacements.format())?;
        match write_once(&slot, &key.to_hex(), &bytes, "work placement file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_placement_file(&slot.file)?)),
        }
    }

    fn put_sent_key(
        &self,
        sent: &SentKey,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<SentKey>, StoreError> {
        let name = key_name(sent.key());
        let slot = self.key_slot(&name);
        let bytes = placement_dto::encode_key(sent, adapter)?;
        self.raise_format(Kind::WorkPlacementKeys.format())?;
        match write_once(&slot, &name, &bytes, "work placement key file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_key_file(&slot.file)?)),
        }
    }

    fn sent_key(&self, key: &SendKey) -> Result<Option<SentKey>, StoreError> {
        let slot = self.key_slot(&key_name(key));
        if !is_present(&slot.file)? {
            return Ok(None);
        }
        self.read_key_file(&slot.file).map(Some)
    }

    fn placements(&self) -> Result<FoundPlacements, StoreError> {
        // Nothing written yet is no directory, and no placement.
        let mut kept = Vec::new();
        let mut unread = Vec::new();
        for directory in list(&self.placements_root(), Level::Directories)? {
            let subject = directory_name(&directory.path);
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    match self.read_placement_file(&entry.path) {
                        Ok(placement) => kept.push(placement),
                        Err(error) => unread.push((
                            subject.clone(),
                            DamagedFile::new(self.relative(&entry.path), reason_of(error)),
                        )),
                    }
                }
            }
        }
        Ok(FoundPlacements { kept, unread })
    }

    fn subject_name(&self, subject: &PlacementSubject) -> String {
        subject_digest(subject)
    }

    fn put_declaration(
        &self,
        declaration: &CheckedDeclaration,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<WorkDeclaration>, StoreError> {
        let held = declaration.declaration();
        let name = declaration_name(held.work());
        let slot = self.declaration_slot(&name);
        let bytes = placement_dto::encode_declaration(held, adapter)?;
        self.raise_format(Kind::WorkDeclarations.format())?;
        match write_once(&slot, &name, &bytes, "work declaration file")? {
            Linked::Created => Ok(PutOutcome::Created),
            Linked::AlreadyThere => Ok(PutOutcome::Exists(self.read_declaration_file(&slot.file)?)),
        }
    }

    fn declarations(&self) -> Result<Found<WorkDeclaration>, StoreError> {
        // Nothing written yet is no directory, and no declaration.
        let mut found = Vec::new();
        let mut damaged = Damaged::default();
        for directory in list(&self.declarations_root(), Level::Directories)? {
            for entry in list(&directory.path, Level::Files)? {
                if entry.kind == EntryKind::Document {
                    let read = self.read_declaration_file(&entry.path);
                    found.extend(self.kept(read, &entry.path, &mut damaged));
                }
            }
        }
        Ok(Found::new(found, damaged))
    }
}

impl FileLedger {
    fn placements_root(&self) -> PathBuf {
        self.root.join("work_placements").join("v1")
    }

    fn keys_root(&self) -> PathBuf {
        self.root.join("work_placement_keys").join("v1")
    }

    fn declarations_root(&self) -> PathBuf {
        self.root.join("work_declarations").join("v1")
    }

    /// Where the placement named `key` of the subject named `subject` goes: in
    /// the directory of the subject.
    fn placement_slot(&self, subject: &str, key: &PlacementKey) -> Slot {
        let dir = self.placements_root().join(subject);
        let file = dir.join(format!("{}{DOCUMENT_SUFFIX}", key.to_hex()));
        Slot { dir, file }
    }

    /// Where the key's file named `name` goes.
    fn key_slot(&self, name: &str) -> Slot {
        slot_under(&self.keys_root(), name)
    }

    /// Where the declaration named `name` goes.
    fn declaration_slot(&self, name: &str) -> Slot {
        slot_under(&self.declarations_root(), name)
    }

    /// Reads the placement file at `path` and checks that it is under the name
    /// its subject and the placement it follows give.
    fn read_placement_file(&self, path: &Path) -> Result<KeptPlacement, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a work placement file", path))?;
        let placement = placement_dto::decode_placement(&bytes, &location)?;
        let subject = subject_digest(placement.subject());
        let key = placement_key(&subject, placement.after());
        if self.placement_slot(&subject, &key).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the subject and the placement it \
                         follows that it holds"
                    .to_owned(),
            });
        }
        Ok(KeptPlacement::new(key, placement))
    }

    /// Reads the key's file at `path` and checks that it is under the name of
    /// the key it holds.
    fn read_key_file(&self, path: &Path) -> Result<SentKey, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a work placement key file", path))?;
        let sent = placement_dto::decode_key(&bytes, &location)?;
        if self.key_slot(&key_name(sent.key())).file != path {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the key it holds".to_owned(),
            });
        }
        Ok(sent)
    }

    /// Reads the declaration file at `path` and checks that it is under the
    /// name of the work it holds.
    fn read_declaration_file(&self, path: &Path) -> Result<WorkDeclaration, StoreError> {
        let location = path.display().to_string();
        let bytes = fs::read(path).map_err(io_at("reading a work declaration file", path))?;
        let declaration = placement_dto::decode_declaration(&bytes, &location)?;
        if self
            .declaration_slot(&declaration_name(declaration.work()))
            .file
            != path
        {
            return Err(StoreError::Unreadable {
                location,
                reason: "the file is not under the name of the work it holds".to_owned(),
            });
        }
        Ok(declaration)
    }
}

/// The name of the directory at `path`. A walk lists only names that are
/// text, so the name is always there.
fn directory_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The one text a subject is named by: its kind and its ids, one to a line.
/// An id has no line break, so the text cannot be read two ways.
fn subject_text(subject: &PlacementSubject) -> String {
    match subject {
        PlacementSubject::Prompt(prompt) => format!(
            "{SUBJECT_PREFIX}prompt\n{}\n{}",
            prompt.session().as_str(),
            prompt.prompt().as_str()
        ),
        PlacementSubject::Call(request) => format!("{SUBJECT_PREFIX}call\n{}", request.as_str()),
        // The kind's line differs, so no commit's text is a call's or a
        // prompt's whatever its ids (ADR-114).
        PlacementSubject::Commit(commit) => {
            format!("{SUBJECT_PREFIX}commit\n{}", commit.as_str())
        }
    }
}

/// The name of the directory of `subject`: the lowercase hexadecimal SHA-256
/// of its text.
fn subject_digest(subject: &PlacementSubject) -> String {
    lower_hex(&Sha256::digest(subject_text(subject).as_bytes()))
}

/// The one text a placement is named by: the name of its subject and the key
/// of the placement it follows, or `first`.
fn placement_name_text(subject: &str, after: Option<&PlacementKey>) -> String {
    let follows = match after {
        None => FIRST.to_owned(),
        Some(key) => key.to_hex(),
    };
    format!("{PLACEMENT_PREFIX}{subject}\n{follows}")
}

/// The key that names a placement of the subject named `subject` that follows
/// `after`: a name and nothing more.
fn placement_key(subject: &str, after: Option<&PlacementKey>) -> PlacementKey {
    let digest: [u8; 32] = Sha256::digest(placement_name_text(subject, after).as_bytes()).into();
    PlacementKey::from_sha256(&digest)
}

/// The name of the file of a sender's `key`.
fn key_name(key: &SendKey) -> String {
    lower_hex(&Sha256::digest(
        format!("{KEY_PREFIX}{}", key.as_str()).as_bytes(),
    ))
}

/// The name of the declaration of `work`.
fn declaration_name(work: &WorkId) -> String {
    lower_hex(&Sha256::digest(
        format!("{DECLARATION_PREFIX}{}", work.as_str()).as_bytes(),
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::app::ports::work::WorkStore;
    use crate::domain::ids::{PromptId, RequestId, SessionId, WriterName};
    use crate::domain::placement::{
        ChainBreakage, Current, Grounds, Placement, PlacementContent, PlacementSays, Placements,
    };
    use crate::domain::prompt::PromptRef;
    use crate::domain::time::Timestamp;
    use crate::domain::work::{PromptStamp, Stamped};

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
                .join(format!("placement-{name}-{}", std::process::id()));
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

    fn prompt() -> PromptRef {
        PromptRef::new(
            SessionId::try_from("sess_01").expect("valid"),
            PromptId::try_from("prompt_01").expect("valid"),
        )
    }

    fn prompt_subject() -> PlacementSubject {
        PlacementSubject::Prompt(prompt())
    }

    fn call_subject() -> PlacementSubject {
        PlacementSubject::Call(RequestId::try_from("req_01").expect("valid"))
    }

    fn work(text: &str) -> WorkId {
        WorkId::try_from(text).expect("valid")
    }

    fn content(subject: PlacementSubject, says: PlacementSays) -> PlacementContent {
        PlacementContent::new(
            subject,
            says,
            Grounds::Stated(None),
            WriterName::try_from("person").expect("valid"),
        )
    }

    fn placement(
        subject: PlacementSubject,
        says: PlacementSays,
        after: Option<PlacementKey>,
    ) -> CheckedPlacement {
        CheckedPlacement::unchecked(
            Placement::new(
                content(subject, says),
                after,
                None,
                None,
                Timestamp::from_unix_nanos(1),
                None,
            ),
            None,
        )
    }

    fn marker(ledger: &Ledger) -> String {
        fs::read_to_string(ledger.dir.join("ledger.json")).expect("the marker")
    }

    #[test]
    fn a_subject_a_placement_a_key_and_a_declaration_are_named_by_their_texts() {
        assert_eq!(
            subject_text(&prompt_subject()),
            "placement subject\nprompt\nsess_01\nprompt_01"
        );
        assert_eq!(
            subject_text(&call_subject()),
            "placement subject\ncall\nreq_01"
        );
        assert_ne!(
            subject_digest(&prompt_subject()),
            subject_digest(&call_subject())
        );
        let subject = subject_digest(&call_subject());
        assert_eq!(
            placement_name_text(&subject, None),
            format!("work placement\n{subject}\nfirst")
        );
        let after = PlacementKey::from_sha256(&[0xcd; 32]);
        assert_eq!(
            placement_name_text(&subject, Some(&after)),
            format!("work placement\n{subject}\n{}", "cd".repeat(32))
        );
        assert_ne!(
            placement_key(&subject, None),
            placement_key(&subject, Some(&after))
        );
        assert_eq!(
            key_name(&SendKey::try_from("k").expect("valid")),
            lower_hex(&Sha256::digest(b"placement key\nk"))
        );
        assert_eq!(
            declaration_name(&work("w")),
            lower_hex(&Sha256::digest(b"work declaration\nw"))
        );
    }

    #[test]
    fn a_chain_of_placements_is_written_once_per_name_and_read_back_whole() {
        let ledger = Ledger::new("chain");
        let store = &ledger.ledger;
        assert_eq!(marker(&ledger), r#"{"v":1}"#);
        assert_eq!(
            store.placements().expect("read"),
            FoundPlacements {
                kept: Vec::new(),
                unread: Vec::new(),
            }
        );

        let first = placement(prompt_subject(), PlacementSays::Work(work("a")), None);
        assert_eq!(
            store.put_placement(&first, &adapter()).expect("kept"),
            PutOutcome::Created
        );
        assert_eq!(marker(&ledger), r#"{"v":2}"#);
        let found = store.placements().expect("read");
        let head = found
            .kept
            .first()
            .map(|kept| *kept.key())
            .expect("one placement");
        // The same name again is the one kept, whatever it says.
        let again = placement(prompt_subject(), PlacementSays::NoWork, None);
        match store.put_placement(&again, &adapter()).expect("kept") {
            PutOutcome::Exists(kept) => assert_eq!(kept.placement(), first.placement()),
            other => panic!("expected the one kept, got {other:?}"),
        }
        let withdraw = placement(prompt_subject(), PlacementSays::Withdraw, Some(head));
        store.put_placement(&withdraw, &adapter()).expect("kept");
        let other = placement(call_subject(), PlacementSays::Work(work("b")), None);
        store.put_placement(&other, &adapter()).expect("kept");

        let found = store.placements().expect("read");
        assert!(found.unread.is_empty());
        assert_eq!(found.kept.len(), 3);
        let placements = Placements::new(found.kept, BTreeSet::new());
        assert_eq!(placements.current(&prompt_subject()), Current::Nothing);
        assert_eq!(placements.broken().count(), 0);
        assert!(matches!(
            placements.current(&call_subject()),
            Current::Placed(_)
        ));
        assert!(
            ledger
                .dir
                .join("work_placements")
                .join("v1")
                .join(subject_digest(&call_subject()))
                .is_dir()
        );
    }

    #[test]
    fn a_commits_subject_is_named_apart_from_a_call_of_the_same_text() {
        let commit = crate::domain::commit::fixtures::commit(1);
        let subject = PlacementSubject::Commit(commit.clone());
        assert_eq!(
            subject_text(&subject),
            format!("placement subject\ncommit\n{}", commit.as_str())
        );
        // A call whose request id is the commit's hash, as text.
        let call = PlacementSubject::Call(RequestId::try_from(commit.as_str()).expect("valid"));
        assert_ne!(subject_text(&subject), subject_text(&call));
        assert_ne!(subject_digest(&subject), subject_digest(&call));
    }

    #[test]
    fn a_commits_placement_is_written_under_its_name_and_read_back() {
        let ledger = Ledger::new("commit");
        let store = &ledger.ledger;
        let commit = crate::domain::commit::fixtures::commit(1);
        let subject = PlacementSubject::Commit(commit.clone());
        let call = PlacementSubject::Call(RequestId::try_from(commit.as_str()).expect("valid"));
        let placed = placement(subject.clone(), PlacementSays::Work(work("a")), None);
        assert_eq!(
            store.put_placement(&placed, &adapter()).expect("kept"),
            PutOutcome::Created
        );
        let of_call = placement(call.clone(), PlacementSays::NoWork, None);
        assert_eq!(
            store.put_placement(&of_call, &adapter()).expect("kept"),
            PutOutcome::Created
        );

        let found = store.placements().expect("read");
        assert!(found.unread.is_empty());
        assert_eq!(found.kept.len(), 2);
        let read_back = found
            .kept
            .iter()
            .find(|kept| kept.placement().subject() == &subject)
            .expect("the commit's placement");
        assert_eq!(read_back.placement(), placed.placement());
        let placements = Placements::new(found.kept, BTreeSet::new());
        assert!(matches!(placements.current(&subject), Current::Placed(_)));
        assert!(matches!(placements.current(&call), Current::Placed(_)));
        assert!(
            ledger
                .dir
                .join("work_placements")
                .join("v1")
                .join(subject_digest(&subject))
                .is_dir()
        );
        assert_eq!(store.subject_name(&subject), subject_digest(&subject));
    }

    #[test]
    fn a_placement_file_that_cannot_be_read_names_its_subject_and_stops_nothing() {
        let ledger = Ledger::new("unread");
        let store = &ledger.ledger;
        let kept = placement(prompt_subject(), PlacementSays::Work(work("a")), None);
        store.put_placement(&kept, &adapter()).expect("kept");
        let subject = store.subject_name(&call_subject());
        let dir = ledger.dir.join("work_placements").join("v1").join(&subject);
        fs::create_dir_all(&dir).expect("made");
        fs::write(dir.join(format!("{}.json", "ab".repeat(32))), b"{\"v\":1,").expect("written");
        // A file of the prompt's chain, put under the call's directory, is not
        // under its name.
        let prompt_dir = ledger
            .dir
            .join("work_placements")
            .join("v1")
            .join(store.subject_name(&prompt_subject()));
        let moved = fs::read_dir(&prompt_dir)
            .expect("listed")
            .map(|entry| entry.expect("an entry").path())
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .expect("the placement");
        fs::copy(&moved, dir.join(moved.file_name().expect("a name"))).expect("copied");

        let found = store.placements().expect("read");
        assert_eq!(found.kept.len(), 1);
        assert_eq!(found.unread.len(), 2);
        for (name, file) in &found.unread {
            assert_eq!(name, &subject);
            assert!(file.location().starts_with("work_placements"), "{file:?}");
        }
        let unread: BTreeSet<PlacementSubject> = found
            .unread
            .iter()
            .filter(|(name, _)| *name == store.subject_name(&call_subject()))
            .map(|_| call_subject())
            .collect();
        let placements = Placements::new(found.kept, unread);
        match placements.current(&call_subject()) {
            Current::Broken(broken) => assert_eq!(broken.breakage(), ChainBreakage::Unread),
            other => panic!("expected an unread chain, got {other:?}"),
        }
        assert!(matches!(
            placements.current(&prompt_subject()),
            Current::Placed(_)
        ));
    }

    #[test]
    fn a_key_is_found_by_its_name_and_one_that_cannot_be_read_fails_the_look() {
        let ledger = Ledger::new("keys");
        let store = &ledger.ledger;
        let key = SendKey::try_from("reader/p1").expect("valid");
        assert_eq!(store.sent_key(&key).expect("looked"), None);
        let sent = SentKey::new(
            key.clone(),
            content(prompt_subject(), PlacementSays::NoWork),
            None,
        );
        assert_eq!(
            store.put_sent_key(&sent, &adapter()).expect("kept"),
            PutOutcome::Created
        );
        assert_eq!(marker(&ledger), r#"{"v":2}"#);
        let moved = SentKey::new(
            key.clone(),
            content(prompt_subject(), PlacementSays::NoWork),
            Some(PlacementKey::from_sha256(&[1; 32])),
        );
        assert_eq!(
            store.put_sent_key(&moved, &adapter()).expect("kept"),
            PutOutcome::Exists(sent.clone())
        );
        assert_eq!(store.sent_key(&key).expect("looked"), Some(sent));

        let broken = SendKey::try_from("broken").expect("valid");
        let slot = store.key_slot(&key_name(&broken));
        fs::create_dir_all(&slot.dir).expect("made");
        fs::write(&slot.file, b"not json").expect("written");
        assert!(matches!(
            store.sent_key(&broken),
            Err(StoreError::Unreadable { .. })
        ));
    }

    #[test]
    fn a_declaration_is_kept_once_per_work_and_a_damaged_one_is_beside_the_others() {
        let ledger = Ledger::new("declarations");
        let store = &ledger.ledger;
        let declared = WorkDeclaration::new(work("a"), None, Timestamp::from_unix_nanos(1), None);
        let checked = CheckedDeclaration::unchecked(declared.clone());
        assert_eq!(
            store.put_declaration(&checked, &adapter()).expect("kept"),
            PutOutcome::Created
        );
        assert_eq!(marker(&ledger), r#"{"v":2}"#);
        let other = CheckedDeclaration::unchecked(WorkDeclaration::new(
            work("a"),
            None,
            Timestamp::from_unix_nanos(9),
            None,
        ));
        assert_eq!(
            store.put_declaration(&other, &adapter()).expect("kept"),
            PutOutcome::Exists(declared.clone())
        );
        let slot = store.declaration_slot(&declaration_name(&work("b")));
        fs::create_dir_all(&slot.dir).expect("made");
        fs::write(&slot.file, b"{}").expect("written");

        let found = store.declarations().expect("read");
        assert_eq!(found.items(), [declared]);
        assert_eq!(found.damaged().count(), 1);
    }

    #[test]
    fn writing_placements_keys_and_declarations_changes_no_stamp() {
        let ledger = Ledger::new("stamps");
        let store = &ledger.ledger;
        let stamp = PromptStamp::new(prompt(), Stamped::NoWork);
        store.put_stamp(&stamp, &adapter()).expect("kept");
        let stamps = ledger.dir.join("stamps");
        let before = files_under(&stamps);

        let first = placement(prompt_subject(), PlacementSays::Work(work("a")), None);
        store.put_placement(&first, &adapter()).expect("kept");
        let sent = SentKey::new(
            SendKey::try_from("k").expect("valid"),
            content(prompt_subject(), PlacementSays::Work(work("a"))),
            None,
        );
        store.put_sent_key(&sent, &adapter()).expect("kept");
        let declared = CheckedDeclaration::unchecked(WorkDeclaration::new(
            work("a"),
            None,
            Timestamp::from_unix_nanos(1),
            None,
        ));
        store.put_declaration(&declared, &adapter()).expect("kept");

        assert_eq!(files_under(&stamps), before);
        assert_eq!(store.stamps().expect("read").items(), [stamp]);
    }

    /// Every file under `root`, with its bytes, in the order of the paths.
    fn files_under(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        let mut dirs = vec![root.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(&dir).expect("listed") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    let bytes = fs::read(&path).expect("read");
                    found.push((path, bytes));
                }
            }
        }
        found.sort();
        found
    }
}
