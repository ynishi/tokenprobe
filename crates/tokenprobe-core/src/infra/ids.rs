//! UUID version 7 ids, for observations ([`IdSource`]) and for what charts of
//! accounts are made of ([`ChartIds`]).
//!
//! ```text
//! Uuid::now_v7() ──> ObservationId | the id of a chart, a version, an account, ..
//! ```
//!
//! Invariant: the ids are version 7 UUIDs, which carry the time they were made
//! in their first bytes, so ids made in one process sort by the time they were
//! made (ids of two processes sort only as far as their clocks agree), and the
//! random bits make two ids made at once different with overwhelming
//! probability, not by construction. The domain never makes an id; this is
//! where one is made (see [`ObservationId`]).
//!
//! The id source has no error of its own: the ledger needs the id to be unique
//! and relies on the file system to refuse a second file of one name.

use uuid::Uuid;

use crate::app::ports::IdSource;
use crate::app::ports::chart::ChartIds;
use crate::domain::ids::ObservationId;

/// Makes a version 7 UUID for each thing that has an id.
#[derive(Debug, Clone, Copy, Default)]
pub struct UuidV7Ids;

impl IdSource for UuidV7Ids {
    fn next(&self) -> ObservationId {
        ObservationId::from_uuid(Uuid::now_v7())
    }
}

impl ChartIds for UuidV7Ids {
    fn new_id(&self) -> Uuid {
        Uuid::now_v7()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_version_7_and_differ() {
        let first = UuidV7Ids.next();
        let second = UuidV7Ids.next();
        assert_ne!(first, second);
        assert_eq!(first.as_uuid().get_version_num(), 7);
    }
}
