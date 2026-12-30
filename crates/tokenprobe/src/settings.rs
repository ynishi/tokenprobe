//! The settings of the user: which fields each tool is handed.
//!
//! ```toml
//! [export.default]
//! deny = ["worktree"]
//!
//! [export.dashboard]
//! allow = ["call", "session", "at", "account", "cost*"]
//! ```
//!
//! ```text
//! settings.toml ─┬─ not there ─> nothing is limited
//!                ├─ cannot be read, or not in its form ─> Unusable
//!                └─ read ─> destination: the one named, else `default`, else nothing is limited
//!                             ├─ named and not there ─> Unusable
//!                             └─ a name that is no field ─> Unusable
//! ```
//!
//! Whatever is wrong with them stops the command before it writes anything: going on would hand over
//! what the user meant to keep. So a member that is not known is refused too, and a destination that is
//! named is never taken for `default`.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::view::handed::{Handed, NoField};

/// The destination that is meant when none is named.
const DEFAULT: &str = "default";

/// Why the settings do not say what is handed over.
#[derive(Debug, thiserror::Error)]
pub enum Unusable {
    #[error("the settings {} cannot be read: {why}", .path.display())]
    Unread { path: PathBuf, why: std::io::Error },
    #[error("the settings {} are not in their form: {why}", .path.display())]
    Form {
        path: PathBuf,
        why: Box<toml::de::Error>,
    },
    #[error("the settings {} have no [export.{name}]", .path.display())]
    NoDestination { path: PathBuf, name: String },
    #[error("[export.{name}] of the settings {}: {why}", .path.display())]
    Field {
        path: PathBuf,
        name: String,
        why: NoField,
    },
}

/// The file as the user writes it.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(default)]
    export: BTreeMap<String, Lists>,
}

/// The fields of a destination.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lists {
    /// An empty one is not the same as none.
    allow: Option<Vec<String>>,
    #[serde(default)]
    deny: Vec<String>,
}

/// The settings, and where they are from.
#[derive(Debug)]
pub struct Settings {
    path: PathBuf,
    written: Written,
}

impl Settings {
    /// Those of a file; one that is not there says nothing.
    pub fn read(path: &Path) -> Result<Settings, Unusable> {
        let path = path.to_path_buf();
        match std::fs::read_to_string(&path) {
            Ok(text) => Settings::of(path, &text),
            Err(why) if why.kind() == ErrorKind::NotFound && !is_lost(&path) => Ok(Settings {
                path,
                written: Written::default(),
            }),
            Err(why) => Err(Unusable::Unread { path, why }),
        }
    }

    fn of(path: PathBuf, text: &str) -> Result<Settings, Unusable> {
        match toml::from_str(text) {
            Ok(written) => Ok(Settings { path, written }),
            Err(why) => Err(Unusable::Form {
                path,
                why: Box::new(why),
            }),
        }
    }

    /// What is handed to the destination of this name, or to the one meant when none is named.
    pub fn destination(&self, named: Option<&str>) -> Result<Destination, Unusable> {
        let name = named.unwrap_or(DEFAULT);
        let path = self.path.display();
        let Some(lists) = self.written.export.get(name) else {
            return match named {
                None => Ok(Destination {
                    handed: Handed::all(),
                    says: format!("nothing is limited: there is no [export.{name}] in {path}"),
                }),
                Some(name) => Err(Unusable::NoDestination {
                    path: self.path.clone(),
                    name: name.to_string(),
                }),
            };
        };
        let handed = Handed::of(lists.allow.as_deref(), &lists.deny);
        let handed = handed.map_err(|why| Unusable::Field {
            path: self.path.clone(),
            name: name.to_string(),
            why,
        })?;
        let says = format!("[export.{name}] of {path} says so");
        Ok(Destination { handed, says })
    }
}

/// What a destination is handed.
#[derive(Debug)]
pub struct Destination {
    pub handed: Handed,
    /// Which of the settings say it, for the user to read.
    pub says: String,
}

/// Whether a file that is not found was put there by a link that leads nowhere now, of its own or of
/// a directory above it: then there are settings, and they cannot be read.
fn is_lost(path: &Path) -> bool {
    let nearest = path
        .ancestors()
        .find(|above| above.symlink_metadata().is_ok());
    nearest.is_some_and(|nearest| nearest.metadata().is_err())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Result<Settings, Unusable> {
        Settings::of(PathBuf::from("settings.toml"), text)
    }

    fn left_out(text: &str, named: Option<&str>) -> Result<Vec<&'static str>, Unusable> {
        Ok(of(text)?.destination(named)?.handed.left_out())
    }

    const TWO: &str =
        "[export.default]\ndeny = [\"worktree\"]\n[export.other]\ndeny = [\"repo\"]\n";

    #[test]
    fn the_destination_that_is_named_is_the_one_and_default_when_none_is() {
        assert_eq!(left_out(TWO, None).expect("default"), ["worktree"]);
        assert_eq!(left_out(TWO, Some("default")).expect("it"), ["worktree"]);
        assert_eq!(left_out(TWO, Some("other")).expect("the other"), ["repo"]);
        let only = "[export.other]\ndeny = [\"repo\"]\n";
        assert!(left_out(only, None).expect("no default").is_empty());
        assert!(left_out("", None).expect("nothing").is_empty());
    }

    #[test]
    fn a_destination_that_is_named_and_not_there_is_refused() {
        for (text, name) in [(TWO, "othr"), ("", "default"), ("", "other")] {
            let refused = left_out(text, Some(name));
            assert!(matches!(refused, Err(Unusable::NoDestination { .. })));
        }
    }

    #[test]
    fn an_empty_list_to_allow_is_not_the_same_as_none() {
        let none = "[export.default]\n";
        assert!(left_out(none, None).expect("no list").is_empty());
        let empty = "[export.default]\nallow = []\n";
        let handed = of(empty).and_then(|settings| settings.destination(None));
        let handed = handed.expect("a list").handed;
        assert_eq!(handed, Handed::of(Some(&[]), &[]).unwrap());
    }

    #[test]
    fn what_is_not_known_in_the_settings_is_refused() {
        for text in [
            "[exports.default]\ndeny = []\n",
            "[export.default]\ndenied = [\"repo\"]\n",
            "[export.default]\ndeny = \"repo\"\n",
            "deny = [\"repo\"]\n",
            "[export.default\n",
        ] {
            assert!(matches!(of(text), Err(Unusable::Form { .. })), "{text}");
        }
        let slip = "[export.default]\ndeny = [\"worktre\"]\n";
        let refused = left_out(slip, None);
        assert!(matches!(refused, Err(Unusable::Field { .. })));
    }

    #[test]
    fn settings_that_are_there_and_cannot_be_read_are_not_taken_for_none() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"));
        let refused = Settings::read(directory);
        assert!(matches!(refused, Err(Unusable::Unread { .. })));
        let settings = Settings::read(&directory.join("no such file")).expect("none");
        let all = settings.destination(None).expect("all").handed;
        assert_eq!(all, Handed::all());
    }

    /// Of the file itself, and of the directory it is in.
    #[cfg(unix)]
    #[test]
    fn settings_behind_a_link_that_leads_nowhere_are_not_taken_for_none() {
        let name = format!("tokenprobe_settings_{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a directory");
        for link in ["settings.toml", "tokenprobe"] {
            std::os::unix::fs::symlink(root.join("gone"), root.join(link)).expect("a link");
        }
        for path in ["settings.toml", "tokenprobe/settings.toml"] {
            let refused = Settings::read(&root.join(path));
            assert!(matches!(refused, Err(Unusable::Unread { .. })), "{path}");
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
