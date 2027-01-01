//! The records that are there, as the adapter of an agent finds them. Where they are kept and how
//! they are named, it says.
//!
//! ```text
//! the directory of an agent ─> its adapter ─> Looked { Record.., what could not be looked at }
//!                                             Record ─> followed by its run, or by its name
//! ```
//!
//! No path is in a reason that is given here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use tokenprobe_core::domain::words::{AgentId, Moment, SessionId};

/// The name of a record without its directory and its ending. Which names are of records, its
/// adapter says.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordName(String);

impl RecordName {
    /// This name; none for one that is empty or is a path, which is not written anywhere.
    pub fn new(name: &str) -> Option<RecordName> {
        let is_name = !name.is_empty() && !name.contains(['/', '\\']);
        is_name.then(|| RecordName(name.to_owned()))
    }

    /// The text of it.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How a record is followed: by what what is kept of how far it was read is found. Its adapter says
/// it, once. `R` is what is told beside of a record that is known by its run.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Follow<R = ()> {
    /// A run has one record, which is known by it.
    Run(R),
    /// A run can have several, each known by the name of its file. Such a record rests on its lines
    /// alone.
    File(RecordName),
}

/// What a record that is known by its run rests on beside its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestsOn {
    /// As a number that is only compared.
    pub number: i64,
    /// Whether its lines are read from the first when that changed.
    pub is_read_by: bool,
}

/// A record that is there. It holds a path, so it is not written anywhere.
pub struct Record {
    /// The session.
    pub session: SessionId,
    /// The subagent; none for the session itself.
    pub agent: Option<AgentId>,
    /// How it is followed.
    pub follow: Follow<RestsOn>,
    /// Its size, in bytes.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
    /// Where it is.
    pub path: PathBuf,
}

/// What was found, and why the rest could not be looked at. The reasons hold no path.
#[derive(Default)]
pub struct Looked {
    /// The records, in the order of whose they are.
    pub found: Vec<Record>,
    /// Why a directory or a record could not be looked at.
    pub refused: Vec<String>,
    /// How many records of subagents a session has that are named for an id that cannot be used. They
    /// are not read. A session that has none is not in it.
    pub unusable: BTreeMap<SessionId, u64>,
    /// The files named as records whose first line does not say whose they are. They are not read.
    pub without_owner: BTreeSet<RecordName>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_empty_or_a_path_is_no_name_of_a_record() {
        for name in ["", "/", "a/b", "/srv/a", "a\\b", "C:\\a"] {
            assert_eq!(RecordName::new(name), None, "{name}");
        }
        let name = RecordName::new("a-1_b.c").expect("a name");
        assert_eq!(name.as_str(), "a-1_b.c");
    }
}
