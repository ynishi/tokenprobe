//! The files a file manager or an archive tool leaves in a directory, which no
//! walk of a ledger or of a directory of session records takes for its own
//! (ADR-85).
//!
//! ```text
//! .DS_Store     Finder's note of how a folder is shown
//! ._<name>      the AppleDouble file an archive tool or a network share writes
//!               beside <name> to carry what the file system cannot
//! Thumbs.db     Explorer's cache of the pictures of a folder
//! ```
//!
//! Invariants: this is the one place that says which names these are, so the
//! walk of the ledger's files and the walk of a directory of transcripts agree.
//! It looks at a name only, never at what the file holds, and every kind of
//! entry (a file, a directory) with such a name is passed over.

/// Whether `name` is the name of a file a file manager or an archive tool leaves
/// in a directory: `.DS_Store`, any name that begins with `._`, and `Thumbs.db`.
pub(crate) fn is_system_file(name: &str) -> bool {
    name == ".DS_Store" || name == "Thumbs.db" || name.starts_with("._")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_a_file_manager_are_system_files_and_the_ledgers_are_not() {
        for name in [".DS_Store", "._ab", "._", "._session.jsonl", "Thumbs.db"] {
            assert!(is_system_file(name), "{name}");
        }
        for name in [
            "ab",
            "ab.json",
            "session.jsonl",
            ".tmp-ab",
            "DS_Store",
            ".DS_Store.json",
            "thumbs.db",
            "_x",
            "ledger.json",
        ] {
            assert!(!is_system_file(name), "{name}");
        }
    }
}
