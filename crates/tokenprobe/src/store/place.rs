//! Where the store of a ledger is, and the file of JSON lines it goes on from.

use std::path::{Path, PathBuf};

const STORE: &str = "store";
const LINES: &str = "jsonl";

/// The two places a path that names a ledger stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// The directory of the files, one for each aggregate.
    pub store: PathBuf,
    /// The ledger of JSON lines, whether or not it is there.
    pub old: PathBuf,
}

impl Place {
    /// What was set up with the path of a ledger of JSON lines goes on to work: the store is
    /// beside it.
    pub fn of(ledger: &Path) -> Place {
        let ends_with = |text: &str| ledger.extension().is_some_and(|end| end == text);
        if ends_with(STORE) {
            return Place {
                store: ledger.to_path_buf(),
                old: ledger.with_extension(LINES),
            };
        }
        let store = if ends_with(LINES) {
            ledger.with_extension(STORE)
        } else {
            let mut name = ledger.file_name().unwrap_or_default().to_os_string();
            name.push(".");
            name.push(STORE);
            ledger.with_file_name(name)
        };
        Place {
            store,
            old: ledger.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_of_json_lines_and_one_of_a_store_name_the_same_two_places() {
        let both = Place {
            store: PathBuf::from("/data/ledger.store"),
            old: PathBuf::from("/data/ledger.jsonl"),
        };
        assert_eq!(Place::of(Path::new("/data/ledger.jsonl")), both);
        assert_eq!(Place::of(Path::new("/data/ledger.store")), both);
    }

    #[test]
    fn any_other_path_has_its_store_beside_it() {
        for (ledger, store) in [
            ("/data/own", "/data/own.store"),
            ("/data/own.txt", "/data/own.txt.store"),
        ] {
            let place = Place::of(Path::new(ledger));
            assert_eq!(place.store, Path::new(store));
            assert_eq!(place.old, Path::new(ledger));
        }
    }
}
