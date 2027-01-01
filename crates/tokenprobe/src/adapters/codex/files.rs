//! Where Codex keeps the session records of this machine.
//!
//! ```text
//! <directory of Codex>/sessions/<year>/<month>/<day>/rollout-<time>-<thread>.jsonl
//!                      archived_sessions/rollout-<time>-<thread>_<another id>.jsonl
//!
//! a session ─> Files::of() ──┐
//!                            ├─> each record: whose its first line says it is, its size and time
//! every session ─ Files::all()┘
//! ```
//!
//! - A file of another name is not looked at. A symlink is not followed below the two directories.
//! - Whose a file is, is read from its first line once, and held while the process lives.
//! - Every file is a record of its own, also when two are of one thread. It is known by its name,
//!   which is a time and ids and nothing else, so it is the same after the file was moved.
//! - No path is in a reason that is given here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::env;
use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tokenprobe_core::domain::words::{AgentId, Moment, SessionId};

use super::record::{self, First};
use super::run::run_of;

/// The directories of the records, in that of Codex.
const DIRECTORIES: [&str; 2] = ["sessions", "archived_sessions"];
/// What the name of a record begins and ends with.
const PREFIX: &str = "rollout-";
const ENDING: &str = ".jsonl";
/// How long the text of a UUID is, with its hyphens.
const UUID_LENGTH: usize = 36;

/// Neither the variable nor the home directory says where Codex keeps its records.
#[derive(Debug, thiserror::Error)]
#[error("neither CODEX_HOME nor the home directory says where the records of Codex are")]
pub struct NoDirectory;

/// The directory Codex keeps its records in.
pub fn directory() -> Result<PathBuf, NoDirectory> {
    let named = env::var_os("CODEX_HOME").filter(|named| !named.is_empty());
    if let Some(named) = named {
        return Ok(PathBuf::from(named));
    }
    let home = env::home_dir().filter(|home| !home.as_os_str().is_empty());
    Ok(home.ok_or(NoDirectory)?.join(".codex"))
}

/// The name of a record without its directory and its ending: a time and ids, and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordName(String);

impl RecordName {
    /// The name of a file of this name, when it is that of a record.
    fn of(file: &str) -> Option<RecordName> {
        let name = file.strip_suffix(ENDING)?;
        let rest = name.strip_prefix(PREFIX)?;
        let (first, second) = match rest.split_once('_') {
            Some((first, second)) => (first, Some(second)),
            None => (rest, None),
        };
        if second.is_some_and(|id| !is_uuid(id)) {
            return None;
        }
        let at = first.len().checked_sub(UUID_LENGTH)?;
        let (time, thread) = (first.get(..at)?, first.get(at..)?);
        let time = time.strip_suffix('-')?;
        let is_time = !time.is_empty()
            && time
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == 'T');
        (is_time && is_uuid(thread)).then(|| RecordName(name.to_owned()))
    }

    /// The text of it.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether a file of this name is that of a record.
pub fn is_record_name(file: &str) -> bool {
    RecordName::of(file).is_some()
}

fn is_uuid(text: &str) -> bool {
    text.len() == UUID_LENGTH && uuid::Uuid::try_parse(text).is_ok()
}

/// A record that is there. It holds a path, so it is not written anywhere.
pub struct Record {
    /// The session.
    pub session: SessionId,
    /// The subagent; none for the session itself.
    pub agent: Option<AgentId>,
    /// The name it is known by.
    pub name: RecordName,
    /// Its size, in bytes.
    pub size: u64,
    /// When it was written last.
    pub modified: Moment,
    /// Where it is.
    pub path: PathBuf,
}

/// What was found, and why the rest could not be looked at.
#[derive(Default)]
pub struct Looked {
    /// The records, in the order of whose they are.
    pub found: Vec<Record>,
    /// Why a directory or a record could not be looked at.
    pub refused: Vec<String>,
    /// How many records of subagents a session has whose thread has an id that cannot be used.
    pub unusable: BTreeMap<SessionId, u64>,
    /// The files named as records whose first line does not say whose they are, of no session that is
    /// known.
    pub without_owner: BTreeSet<RecordName>,
}

/// Whose a file is.
#[derive(Clone, Debug)]
enum Owner {
    Of(SessionId, Option<AgentId>),
    /// Of a session, and of a thread whose id cannot be used.
    Unusable(SessionId),
    /// Its first line is of another kind of record.
    NotOne,
    /// Its first line does not say.
    Unsaid,
}

/// The records below the directory of Codex, and whose those looked at so far are.
#[derive(Clone, Debug)]
pub struct Files {
    directory: PathBuf,
    owners: HashMap<PathBuf, Owner>,
}

impl Files {
    /// Those below this directory, which need not be there.
    pub fn below(directory: PathBuf) -> Files {
        Files {
            directory,
            owners: HashMap::new(),
        }
    }

    /// Whether the directory of Codex is there.
    pub fn is_there(&self) -> bool {
        self.directory.is_dir()
    }

    /// The records of a session and of its subagents.
    pub fn of(&mut self, session: &SessionId) -> Looked {
        self.look(Some(session))
    }

    /// The records of every session.
    pub fn all(&mut self) -> Looked {
        self.look(None)
    }

    fn look(&mut self, only: Option<&SessionId>) -> Looked {
        let mut looked = Looked::default();
        let mut files = Vec::new();
        for below in DIRECTORIES {
            list(&self.directory.join(below), &mut files, &mut looked.refused);
        }
        let mut found: BTreeMap<RecordName, Record> = BTreeMap::new();
        for (name, path) in files {
            let owner = match self.owner(&path) {
                Ok(Some(owner)) => owner,
                Ok(None) => continue,
                Err(error) => {
                    looked
                        .refused
                        .push(format!("a session record cannot be looked at: {error}"));
                    continue;
                }
            };
            let (session, agent) = match owner {
                Owner::Of(session, agent) => (session, agent),
                Owner::Unusable(session) => {
                    if only.is_none_or(|only| *only == session) {
                        *looked.unusable.entry(session).or_default() += 1;
                    }
                    continue;
                }
                Owner::NotOne => continue,
                Owner::Unsaid => {
                    looked.without_owner.insert(name);
                    continue;
                }
            };
            if only.is_some_and(|only| *only != session) {
                continue;
            }
            let attributes = match fs::symlink_metadata(&path) {
                Ok(attributes) => attributes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    looked
                        .refused
                        .push(format!("a session record cannot be looked at: {error}"));
                    continue;
                }
            };
            let modified = match modified_of(&attributes) {
                Ok(modified) => modified,
                Err(error) => {
                    looked.refused.push(format!(
                        "it cannot be told when a session record was written: {error}"
                    ));
                    continue;
                }
            };
            // Of two of one name, as a copy has it, the one that was written later counts.
            if found.get(&name).is_none_or(|held| held.modified < modified) {
                let record = Record {
                    session,
                    agent,
                    name: name.clone(),
                    size: attributes.len(),
                    modified,
                    path,
                };
                found.insert(name, record);
            }
        }
        looked.found = found.into_values().collect();
        looked.found.sort_by(|one, two| {
            (&one.session, &one.agent, &one.name).cmp(&(&two.session, &two.agent, &two.name))
        });
        looked
    }

    /// Whose a file is. None while its first line is not written whole, which is asked again.
    fn owner(&mut self, path: &Path) -> io::Result<Option<Owner>> {
        if let Some(owner) = self.owners.get(path) {
            return Ok(Some(owner.clone()));
        }
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut first = Vec::new();
        BufReader::new(file).read_until(b'\n', &mut first)?;
        let Some(first) = first.strip_suffix(b"\n") else {
            return Ok(None);
        };
        let owner = match record::first_of(first) {
            First::Of(session, thread) => match run_of(&session, &thread) {
                Ok(agent) => Owner::Of(session, agent),
                Err(_) => Owner::Unusable(session),
            },
            First::OfAnother => Owner::NotOne,
            First::Unsaid => Owner::Unsaid,
        };
        self.owners.insert(path.to_path_buf(), owner.clone());
        Ok(Some(owner))
    }
}

/// Adds the records below `dir`. A symlink is neither a file nor a directory here.
fn list(dir: &Path, files: &mut Vec<(RecordName, PathBuf)>, refused: &mut Vec<String>) {
    let failed =
        |error: io::Error| format!("a directory of session records cannot be listed: {error}");
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => return refused.push(failed(error)),
    };
    for entry in entries {
        let found =
            entry.and_then(|entry| Ok((entry.path(), entry.file_name(), entry.file_type()?)));
        let (path, name, kind) = match found {
            Ok(found) => found,
            Err(error) => {
                refused.push(failed(error));
                continue;
            }
        };
        if kind.is_dir() {
            list(&path, files, refused);
        } else if kind.is_file()
            && let Some(name) = name.to_str().and_then(RecordName::of)
        {
            files.push((name, path));
        }
    }
}

/// When a file was written last. A time too far off for a moment is the last or the first there is.
fn modified_of(attributes: &Metadata) -> io::Result<Moment> {
    let at: SystemTime = attributes.modified()?;
    let nanos = match at.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_nanos()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |nanos| -nanos),
    };
    Ok(Moment::at(nanos))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "c0de0000-0000-4000-8000-000000000001";
    const OTHER: &str = "c0de0000-0000-4000-8000-000000000002";

    #[test]
    fn a_time_and_ids_alone_make_the_name_of_a_record() {
        let plain = format!("rollout-2030-01-02T03-04-05-{ID}.jsonl");
        let again = format!("rollout-2030-01-02T03-04-05-{ID}_{OTHER}.jsonl");
        for name in [plain.as_str(), again.as_str()] {
            let found = RecordName::of(name).expect("a record");
            assert_eq!(format!("{}.jsonl", found.as_str()), name);
        }
        for name in [
            format!("rollout-2030-01-02T03-04-05-{ID}.jsonl.zst"),
            format!("rollout-work-{ID}.jsonl"),
            format!("rollout-{ID}.jsonl"),
            format!("rollout-2030-01-02T03-04-05-{ID}_copy.jsonl"),
            format!("note-2030-{ID}.jsonl"),
            "rollout-.jsonl".to_owned(),
        ] {
            assert_eq!(RecordName::of(&name), None, "{name}");
        }
    }
}
