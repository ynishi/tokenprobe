//! The port of work placements, of the keys their senders give them, and of
//! work declarations (ADR-110).
//!
//! ```text
//! work place    ──put_sent_key──────> PlacementStore   the file of a sender's key, before
//!               ──put_placement─────>                  the placement that carries it
//!               ──sent_key──────────>                  the key's file, by the key
//! work declare  ──put_declaration───>                  a declaration, once per work
//! place, report ──placements────────>                  every placement read, and the files
//!                                                      that could not be, by subject's name
//!               ──subject_name──────>                  the name of a subject's directory
//!               ──declarations──────>                  every declaration, and the damaged
//! ```
//!
//! Invariants:
//!
//! - A store never compares and never decides: it gives back what is under a
//!   name. Whether a placement or a declaration is accepted, whether the
//!   placements of a subject are one chain and what holds for it are the
//!   domain's ([`crate::domain::placement`]).
//! - Every file is written once under its name and never changed (ADR-38): a
//!   put that finds the name taken returns what is there and writes nothing.
//! - A placement file that cannot be read is returned with the name of the
//!   directory it is in, which is its subject's name, so that the subject it
//!   belongs to can be told ([`PlacementStore::subject_name`]); the store does
//!   not turn the name back into a subject. A declaration file that cannot be
//!   read is a damaged file beside the declarations. A key's file is read by its
//!   name alone, and one that cannot be read fails the read.
//! - A ledger with none of these files gives empty values, never an error.
//!
//! # Errors
//!
//! The store fails with [`StoreError`]; see [`super`].

use super::{AdapterId, Found, PutOutcome, StoreError};
use crate::domain::ids::SendKey;
use crate::domain::placement::{
    CheckedDeclaration, CheckedPlacement, KeptPlacement, PlacementSubject, SentKey, WorkDeclaration,
};
use crate::domain::uncounted::DamagedFile;

/// The placements a read found, and the placement files it could not read,
/// each with the name of the directory it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPlacements {
    /// Every placement read, with its key.
    pub kept: Vec<KeptPlacement>,
    /// Every placement file that could not be read, with the name of its
    /// subject's directory ([`PlacementStore::subject_name`]).
    pub unread: Vec<(String, DamagedFile)>,
}

/// The keeper of work placements, of their senders' keys and of work
/// declarations, each written once and never changed.
///
/// The first file of these kinds a ledger keeps raises the ledger's format
/// before it is made; when that cannot be done nothing is written.
pub trait PlacementStore {
    /// Keeps the placement of `placement` under the name of its subject and the
    /// placement it follows; when the name is taken, returns the one kept there
    /// and leaves it as it is. The file of its key is not written here
    /// ([`PlacementStore::put_sent_key`]).
    fn put_placement(
        &self,
        placement: &CheckedPlacement,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<KeptPlacement>, StoreError>;

    /// Keeps `sent` under the name of its key; when the name is taken, returns
    /// the one kept there and leaves it as it is.
    fn put_sent_key(
        &self,
        sent: &SentKey,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<SentKey>, StoreError>;

    /// The file of `key`, none when nothing is under its name.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unreadable`]: what is under the name cannot be read, or is
    /// not a file; the send that uses the key stops there.
    fn sent_key(&self, key: &SendKey) -> Result<Option<SentKey>, StoreError>;

    /// Every placement kept, each with its key and checked to be under the name
    /// its subject and the placement it follows give, and every placement file
    /// that could not be read, by the name of its subject's directory. Whether
    /// they make one chain for each subject is not the store's to say.
    fn placements(&self) -> Result<FoundPlacements, StoreError>;

    /// The name of the directory the placements of `subject` are kept in: what
    /// [`FoundPlacements::unread`] names a file that could not be read by.
    fn subject_name(&self, subject: &PlacementSubject) -> String;

    /// Keeps the declaration of `declaration` under the name of its work; when
    /// the name is taken, returns the one kept there and leaves it as it is.
    fn put_declaration(
        &self,
        declaration: &CheckedDeclaration,
        adapter: &AdapterId,
    ) -> Result<PutOutcome<WorkDeclaration>, StoreError>;

    /// Every declaration kept, each checked to be under the name its work
    /// gives, and the files that could not be read.
    fn declarations(&self) -> Result<Found<WorkDeclaration>, StoreError>;
}
