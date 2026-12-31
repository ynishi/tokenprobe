//! The session records of Claude Code, one file at a time (ADR-4, ADR-5, ADR-21, ADR-43, REQ-8, REQ-43).
//!
//! ```text
//! a path ─> files() ─> the `.jsonl` files, in sorted path order     a symlink is not followed; what a
//!             │                                                     file manager leaves, and the notes
//!             │                                                     of a workflow, are passed over
//!             └─ each ─> read_one() ─> Read { told, .. } ─> the use case that takes it in
//!
//! one file, its lines in order
//!   │  a last piece with no line break after it ──> counted: the next import finds the whole line
//!   ├─ each line ─> what it says of tool calls (see `calls`)
//!   │           └─> its place in the chain (see `walk`), and the response it is (see `line`)
//!   v
//! the responses, each of one or more lines
//!   ├─ the prompt its chain reaches, the instruction it answers in the file of a subagent
//!   ├─ the skill it was received in, and the tool call that loaded that (see `skill`)
//!   ├─ the messages it sent to subagents
//!   └─ one statement for each thing its lines say, but for the time
//! the meta file of a subagent ─> what started it, and the run that was in
//! the result of a workflow ─> what started each subagent whose record is in its directory
//! a notice ─> the first response of the prompt it began
//! ```
//!
//! | module | holds |
//! |---|---|
//! | `placement` | whose a file is, and the meta file beside it |
//! | `line` | one line, and the response it is |
//! | `walk` | the chain of lines, to a prompt and to an instruction |
//! | `skill` | the way to the tool call that loaded a skill |
//! | `calls` | what a line says of tool calls |
//! | `result` | the commit and the workflow of a result |
//! | `site` | the names of worktrees and repositories |
//! | `tied` | the tools that tie subagents |
//!
//! Invariants:
//!
//! - One file is read and told at a time, and nothing of it is held for the next.
//! - Every line is a response, a line of another kind, one without an id, the answer to a request that
//!   failed, or an unread input. Nothing is dropped unseen.
//! - Nothing is chosen here: a line of a response that says something else than the first, but for the
//!   time, gives a statement of its own, and the core decides what to keep of them (ADR-40).
//! - A member that serves only to find the prompt a call served costs the call nothing but that when
//!   it cannot be used (ADR-161). A response for which a way ended so is counted once.
//! - A commit belongs to the tool call that made it, and this to the response that asked for it. When no
//!   response of the file did, it is told of the tool call alone.
//!
//! # Errors
//!
//! - `NotATranscript`: the path is neither a `.jsonl` file nor a directory, or does not exist. Give a
//!   record file, or a directory that holds them.
//! - `Io`: the operating system refused the path or the file. Fix the cause and run again. A directory
//!   below the path that cannot be listed is no error: it is named with the reason ([`Listed`]), and
//!   the rest is read. A file that was listed and is gone when it is read is counted ([`Read::gone`]).
//!
//! A line that cannot be read is no error: it is an unread input, kept by the digest and the size of its
//! bytes without the line break, and [`Read::unread_at`] says where it is. One that could not be read
//! before and is read now is told by the same digest, when the source looks for it
//! ([`TranscriptFiles::looking_for`]).

mod calls;
mod line;
mod placement;
mod result;
mod site;
mod skill;
mod tied;
mod walk;

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path as FilePath, PathBuf};

use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{Answers, Commit, Notice, Path, Ran, Unread};
use tokenprobe_core::domain::subagent::Parent;
use tokenprobe_core::domain::words::{
    AgentKey, CallId, Moment, PromptId, SessionId, SkillName, ToolCallId,
};

use calls::{Later, read_calls};
use line::{Kind, Response, read_line};
use placement::{AgentsIn, Placement, agents_in, dir_of_workflow, is_journal};
use skill::{Lines, SkillWays};
use walk::{Chain, FileShape, Found, Start, Walks};

// The same directory names the same worktree and repository, whether a line or a hook gives it.
pub(super) use site::{repo_of, worktree_in};

use crate::adapters::claude_code::facts::{Telling, UnreadBefore, Unused, count};
use crate::adapters::claude_code::json::Member;
use crate::adapters::claude_code::repos::Repos;

/// Why a source could not be read.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// The operating system refused a step.
    #[error("{context}: {source}")]
    Io {
        /// Which step on which file failed.
        context: String,
        /// Why the operating system refused.
        #[source]
        source: io::Error,
    },
    /// The path given is not something that is read.
    #[error("not a transcript: {0}")]
    NotATranscript(&'static str),
}

fn io_error(what: &str, path: &FilePath, source: io::Error) -> SourceError {
    SourceError::Io {
        context: format!("{what} ({})", path.display()),
        source,
    }
}

/// A file or a directory that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unopened {
    /// The file or the directory.
    pub path: PathBuf,
    /// Why the operating system refused.
    pub reason: String,
}

impl Unopened {
    fn new(path: &FilePath, error: &io::Error) -> Unopened {
        Unopened {
            path: path.to_path_buf(),
            reason: error.to_string(),
        }
    }
}

/// The records a path names.
#[derive(Debug, Default)]
pub struct Listed {
    /// The files, in sorted path order.
    pub files: Vec<PathBuf>,
    /// What below the path could not be listed.
    pub unopened: Vec<Unopened>,
}

/// A line that could not be read. The ledger does not keep where it is: a path names the user and the
/// place of the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadAt {
    /// The number of the line in its file.
    pub line: u64,
    /// Why it could not be read.
    pub why: String,
}

/// What one file told.
#[derive(Debug, Default)]
pub struct Read {
    /// For the use case that takes it in.
    pub told: Told,
    /// The lines that could not be read.
    pub unread_at: Vec<UnreadAt>,
    /// The file ends with a line that is still being written: the next import reads it.
    pub unfinished: bool,
    /// The file was listed and is gone. There is nothing to read, and that is no error (ADR-132).
    pub gone: bool,
    /// Response lines with no request id or no usage, which are no call.
    pub without_id: u64,
    /// Lines that answer a request that failed, which are no call.
    pub error_responses: u64,
    /// Blocks of responses passed over, their form not known.
    pub blocks_passed_over: u64,
    /// Values that could not be used. What held one is told without it.
    pub unused: Unused,
    /// The directories of workflows that could not be listed: what started their subagents is not told.
    pub unopened: Vec<Unopened>,
}

/// The session records below a path.
#[derive(Debug, Clone)]
pub struct TranscriptFiles {
    path: PathBuf,
    repos: Repos,
    unread_before: UnreadBefore,
}

impl TranscriptFiles {
    /// A source over `path`: one `.jsonl` file, or a directory searched recursively for them. The
    /// repositories of the calls are told by these directories. Nothing is read yet.
    pub fn new(path: &FilePath, repos: Repos) -> TranscriptFiles {
        TranscriptFiles {
            path: path.to_path_buf(),
            repos,
            unread_before: UnreadBefore::default(),
        }
    }

    /// The same source, which also tells of each of these inputs when it reads it now.
    pub fn looking_for(self, unread: &[Unread]) -> TranscriptFiles {
        TranscriptFiles {
            unread_before: UnreadBefore::of(unread),
            ..self
        }
    }

    /// The files there are to read.
    pub fn files(&self) -> Result<Listed, SourceError> {
        let path = self.path.as_path();
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(SourceError::NotATranscript("the path does not exist"));
            }
            Err(error) => return Err(io_error("reading the attributes of the path", path, error)),
        };
        let mut listed = Listed::default();
        if metadata.is_dir() {
            list(path, &mut listed)
                .map_err(|error| io_error("listing a directory of transcripts", path, error))?;
            listed.files.sort();
        } else if !metadata.is_file() {
            return Err(SourceError::NotATranscript(
                "the path is neither a file nor a directory",
            ));
        } else if is_jsonl(path) {
            listed.files.push(path.to_path_buf());
        } else {
            return Err(SourceError::NotATranscript(
                "the path is a file whose name does not end in .jsonl",
            ));
        }
        Ok(listed)
    }

    /// Reads one of the files, at `at`.
    pub fn read_one(&self, file: &FilePath, at: Moment) -> Result<Read, SourceError> {
        match fs::read(file) {
            Ok(bytes) => {
                let reading = Reading::new(file, at);
                Ok(reading.read(&bytes, &self.repos, &self.unread_before))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Read {
                gone: true,
                ..Read::default()
            }),
            Err(error) => Err(io_error("reading a transcript file", file, error)),
        }
    }
}

// ---- which files ----------------------------------------------------------

fn is_jsonl(path: &FilePath) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "jsonl")
}

/// Whether this is the name of what a file manager or an archive tool leaves in a directory: Finder's
/// note of how a folder is shown, the file written beside another for what the file system cannot
/// carry, and Explorer's cache of pictures.
fn is_system_file(name: &str) -> bool {
    name == ".DS_Store" || name == "Thumbs.db" || name.starts_with("._")
}

/// Adds the records below `dir`. A symlink is neither a file nor a directory here.
fn list(dir: &FilePath, listed: &mut Listed) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(is_system_file) {
            continue;
        }
        let path = entry.path();
        let below = entry.file_type().and_then(|kind| {
            if kind.is_dir() {
                list(&path, listed)?;
            } else if kind.is_file() && is_jsonl(&path) && !is_journal(&path) {
                listed.files.push(path.clone());
            }
            Ok(())
        });
        if let Err(error) = below {
            listed.unopened.push(Unopened::new(&path, &error));
        }
    }
    Ok(())
}

// ---- one file -----------------------------------------------------------

/// The lines of one response.
struct Group {
    start: Start,
    /// The first line that says each thing it says, but for the time.
    says: Vec<Response>,
    /// The skill each of its lines names.
    skills: Vec<Member<String>>,
}

/// One file, as its lines are put together.
struct Reading<'a> {
    file: &'a FilePath,
    placement: Placement,
    telling: Telling,
    chain: Chain,
    later: Later,
    read: Read,
}

/// The pieces of a file that are lines, and whether a last one is still being written: it has no line
/// break after it, and is no line yet (ADR-132).
fn lines_of(bytes: &[u8]) -> (impl Iterator<Item = &[u8]>, bool) {
    let end = bytes.iter().rposition(|byte| *byte == b'\n');
    let whole = end.and_then(|end| bytes.get(..end));
    let is_unfinished = end.map_or(0, |end| end + 1) < bytes.len();
    let lines = whole
        .into_iter()
        .flat_map(|whole| whole.split(|byte| *byte == b'\n'));
    (
        lines.map(|line| line.strip_suffix(b"\r").unwrap_or(line)),
        is_unfinished,
    )
}

impl Reading<'_> {
    fn new(file: &FilePath, at: Moment) -> Reading<'_> {
        Reading {
            file,
            placement: Placement::of(file),
            telling: Telling::new(Path::Record, at),
            chain: Chain::default(),
            later: Later::default(),
            read: Read::default(),
        }
    }

    fn read(mut self, bytes: &[u8], repos: &Repos, unread_before: &UnreadBefore) -> Read {
        let (lines, unfinished) = lines_of(bytes);
        self.read.unfinished = unfinished;
        let groups = self.responses(lines, repos, unread_before);
        let asked_by = self.telling.asked_by();
        self.start();
        let first_of = self.tell(groups);
        self.tell_notices(&first_of);
        self.tell_commits(&asked_by);
        self.tell_workflows();
        self.read.blocks_passed_over = self.later.blocks_passed_over;
        self.read.told = self.telling.told();
        self.read
    }

    /// Reads the lines, and gathers those of each response, in the order these begin.
    fn responses<'l>(
        &mut self,
        lines: impl Iterator<Item = &'l [u8]>,
        repos: &Repos,
        unread_before: &UnreadBefore,
    ) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        let mut held: HashMap<(String, CallId), usize> = HashMap::new();
        for (number, line) in (1u64..).zip(lines) {
            let unused = &mut self.read.unused;
            read_calls(line, repos, &mut self.telling, &mut self.later, unused);
            let (start, kind) = match read_line(line, &mut self.placement) {
                line::Read::Refused(why) => {
                    self.unread(number, line, why);
                    continue;
                }
                line::Read::Line { start, kind } => (*start, kind),
            };
            self.chain.add(&start);
            match kind {
                Kind::NoCall => {}
                Kind::WithoutId => count(&mut self.read.without_id),
                Kind::ErrorResponse => count(&mut self.read.error_responses),
                Kind::Unread(why) => {
                    self.unread(number, line, why);
                    continue;
                }
                Kind::Response(response) => {
                    let key = (response.message.clone(), response.call.clone());
                    let at = *held.entry(key).or_insert(groups.len());
                    if at == groups.len() {
                        groups.push(Group {
                            start,
                            says: Vec::new(),
                            skills: Vec::new(),
                        });
                    }
                    self.take(&mut groups[at], *response);
                }
            }
            self.telling.read(line, unread_before);
        }
        groups
    }

    fn unread(&mut self, line: u64, bytes: &[u8], why: String) {
        self.telling.unread(bytes, &why);
        self.read.unread_at.push(UnreadAt { line, why });
    }

    /// Takes in a line of a response. A response writes each of its blocks on a line of its own, so the
    /// messages of one that says nothing else are read too.
    fn take(&mut self, group: &mut Group, response: Response) {
        let addressees = &mut self.read.unused.addressees;
        *addressees = addressees.saturating_add(response.unused_addressees);
        // Of a subagent, the ones it sent say nothing of what that one was asked by the session.
        if self.placement.is_of_session() {
            for (tool_call, to) in &response.messages {
                self.telling
                    .call(&response.call)
                    .asked_for(tool_call.clone())
                    .sent(to.clone());
            }
        }
        group.skills.push(response.skill.clone());
        if group.says.iter().any(|said| said.says_the_same(&response)) {
            return;
        }
        if response.unused_agent_name {
            count(&mut self.read.unused.agent_names);
        }
        group.says.push(response);
    }

    /// Tells of the subagent the file is the record of. It is known by the session that the first line
    /// that names one names.
    fn start(&mut self) {
        let Some((agent, meta)) = self.placement.agent() else {
            return;
        };
        let Some(session) = &self.later.session else {
            return;
        };
        let key = AgentKey {
            session: session.clone(),
            agent: agent.clone(),
        };
        let subagent = self.telling.subagent(&key);
        // One that names no tool call says that the subagent is there, and no more.
        if let Some((tool_call, parent)) = &meta.started_by {
            subagent.started_by(tool_call.clone());
            subagent.is_under(parent.clone());
        }
    }

    /// Tells of the responses. Gives the first of each prompt of the session itself.
    fn tell(&mut self, groups: Vec<Group>) -> HashMap<(SessionId, PromptId), CallId> {
        let agent = self.placement.agent().map(|(agent, meta)| {
            let started_by = meta.started_by.as_ref().map(|(tool_call, _)| tool_call);
            (agent.clone(), FileShape::of(&self.chain, started_by))
        });
        let lines = match &agent {
            None => Lines::Session,
            Some((_, Some(shape))) => Lines::Agent { copy: &shape.copy },
            Some((_, None)) => Lines::Unsure,
        };
        let mut skills = SkillWays::new(&self.chain, lines);
        let mut prompts: Walks<'_, Option<PromptId>> = Walks::new(&self.chain);
        let mut answers: Walks<'_, Answers> = Walks::new(&self.chain);
        let mut first_of = HashMap::new();
        let unused = &mut self.read.unused;
        for load in self.chain.links().flat_map(|link| &link.shape.loads) {
            if load.skill.is_none() {
                count(&mut unused.skills);
            }
        }
        for Group {
            start,
            says,
            skills: named,
        } in groups
        {
            let Some(first) = says.first() else {
                continue;
            };
            let (id, session) = (first.call.clone(), first.statement.session.clone());
            let call = self.telling.call(&id);

            let prompt = prompts.prompt(&start);
            let answer = agent.as_ref().map(|(agent, shape)| {
                let answer = match shape {
                    Some(shape) => answers.answer(&start, shape),
                    None => Found::Unusable,
                };
                (
                    AgentKey {
                        session: session.clone(),
                        agent: agent.clone(),
                    },
                    answer,
                )
            });
            // Once for the response, whichever of its ways it was, or both.
            if prompt == Found::Unusable || matches!(answer, Some((_, Found::Unusable))) {
                count(&mut unused.ways);
            }
            let prompt = match prompt {
                Found::Is(prompt) => prompt,
                Found::Unusable => None,
            };
            match (answer, &prompt) {
                (Some((key, Found::Is(answer))), _) => call.answered(key, answer),
                (Some((key, Found::Unusable)), _) => call.answered(key, Answers::Untold),
                (None, Some(prompt)) => {
                    first_of
                        .entry((session, prompt.clone()))
                        .or_insert_with(|| id.clone());
                }
                (None, None) => {}
            }

            // Once for the response: each of its lines repeats what the others say.
            if named.contains(&Member::Wrong) {
                count(&mut unused.skills);
            }
            for skill in named
                .iter()
                .filter_map(Member::value)
                .collect::<BTreeSet<_>>()
            {
                match SkillName::new(skill) {
                    Ok(name) => {
                        call.ran_in(Ran {
                            name,
                            by: skills.loaded_by(&start, skill),
                        });
                    }
                    Err(_) => count(&mut unused.skills),
                }
            }
            for mut line in says {
                line.statement.prompt.clone_from(&prompt);
                call.says(line.statement);
            }
        }
        first_of
    }

    /// A notice is told of one response of the prompt it began. Of a prompt that has none yet, no row
    /// tells: the import that finds one finds the notice again.
    fn tell_notices(&mut self, first_of: &HashMap<(SessionId, PromptId), CallId>) {
        for begun in std::mem::take(&mut self.later.notices) {
            let key = (begun.session, begun.prompt);
            let Some(call) = first_of.get(&key) else {
                continue;
            };
            for of in begun.tool_calls {
                let (session, prompt) = key.clone();
                self.telling.call(call).noticed(Notice {
                    session,
                    prompt,
                    of,
                });
            }
        }
    }

    fn tell_commits(&mut self, asked_by: &HashMap<ToolCallId, CallId>) {
        for (tool_call, commit) in std::mem::take(&mut self.later.made) {
            let Commit { hash, how } = commit;
            match asked_by.get(&tool_call) {
                Some(call) => self.telling.call(call).asked_for(tool_call).made(hash, how),
                None => self.telling.unasked().made(tool_call, hash, how),
            }
        }
    }

    /// The record of a session says which tool call ran a workflow, and the directory of this which
    /// subagents it started.
    fn tell_workflows(&mut self) {
        if !self.placement.is_of_session() {
            return;
        }
        for workflow in std::mem::take(&mut self.later.workflows) {
            let dir = dir_of_workflow(self.file, &workflow.run);
            let found = agents_in(&dir).unwrap_or_else(|error| {
                self.read.unopened.push(Unopened::new(&dir, &error));
                AgentsIn::default()
            });
            let unused = &mut self.read.unused.agent_ids;
            *unused = unused.saturating_add(found.unused);
            for agent in found.agents {
                let key = AgentKey {
                    session: workflow.session.clone(),
                    agent,
                };
                let subagent = self.telling.subagent(&key);
                subagent.started_by(workflow.tool_call.clone());
                subagent.is_under(Parent::Main);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_last_piece_with_no_line_break_is_no_line() {
        for (bytes, lines, unfinished) in [
            (&b""[..], vec![], false),
            (b"a", vec![], true),
            (b"a\n", vec![&b"a"[..]], false),
            (b"a\r\nb", vec![b"a"], true),
            (b"a\n\nb\n", vec![b"a", b"", b"b"], false),
        ] {
            let (read, is_unfinished) = lines_of(bytes);
            assert_eq!(
                (read.collect::<Vec<_>>(), is_unfinished),
                (lines, unfinished),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn the_files_of_a_file_manager_are_no_records() {
        for name in [".DS_Store", "._ab", "._", "._session.jsonl", "Thumbs.db"] {
            assert!(is_system_file(name), "{name}");
        }
        for name in ["session.jsonl", ".tmp-ab", "DS_Store", "thumbs.db", "_x"] {
            assert!(!is_system_file(name), "{name}");
        }
    }
}
