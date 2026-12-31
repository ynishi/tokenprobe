//! The session records of Claude Code, one file at a time (ADR-4, ADR-5, ADR-21, ADR-43, REQ-8, REQ-43).
//!
//! ```text
//! a path ─> files() ─> the `.jsonl` files, in sorted path order     a symlink is not followed; what a
//!             │                                                     file manager leaves, and the notes
//!             │                                                     of a workflow, are passed over
//!             └─ each ─> read_one() ─> Read { told, .. } ─> the use case that takes it in
//!
//! a session `listen` was told of ─> follow ─> the same reader, a file read on as it grows
//!
//! one file, its lines in order
//!   │  a last piece with no line break after it ──> counted: who reads the file next finds the whole line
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
//! | [`follow`] | where the records of a session are, and one that is read on as it grows |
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
//! - An import reads and tells one file at a time, a line at a time, and holds nothing of it for the
//!   next. A file that is read on is held as its lines are put together.
//! - Any number of lines tell what a file that ends there tells an import. So a file that is read in
//!   pieces and one that is read whole say the same (ADR-182).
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
pub mod follow;
mod line;
mod placement;
mod result;
mod site;
mod skill;
mod tied;
mod walk;

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path as FilePath, PathBuf};

use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{Answers, Commit, Notice, Path, Ran, Unread};
use tokenprobe_core::domain::subagent::Parent;
use tokenprobe_core::domain::words::{AgentKey, CallId, Moment, PromptId, SessionId, SkillName};

use calls::{Later, read_calls};
use line::{Kind, Response, read_line};
use placement::{AgentsIn, EXTENSION, Placement, agents_in, dir_of_workflow, is_journal};
use skill::{Lines, SkillWays};
use walk::{Chain, FileShape, Found, Shape, Start, Walks};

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
    /// The file ends with a line that is still being written: who reads the file next reads it.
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

/// What records held beside what they told, in counts. An import and `listen` say the same of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AsRead {
    /// Lines that could not be read.
    pub unread: u64,
    /// The records whose last line was still being written.
    pub unfinished: u64,
    /// As [`Read::without_id`].
    pub without_id: u64,
    /// As [`Read::error_responses`].
    pub error_responses: u64,
    /// As [`Read::blocks_passed_over`].
    pub blocks_passed_over: u64,
    /// As [`Read::unused`].
    pub unused: Unused,
}

impl AsRead {
    /// Of one record.
    pub fn of(read: &Read) -> AsRead {
        AsRead {
            unread: read.unread_at.len() as u64,
            unfinished: u64::from(read.unfinished),
            without_id: read.without_id,
            error_responses: read.error_responses,
            blocks_passed_over: read.blocks_passed_over,
            unused: read.unused,
        }
    }

    /// Adds the counts of `other`.
    pub fn add(&mut self, other: &AsRead) {
        let AsRead {
            unread,
            unfinished,
            without_id,
            error_responses,
            blocks_passed_over,
            unused,
        } = *other;
        self.unread += unread;
        self.unfinished += unfinished;
        self.without_id += without_id;
        self.error_responses += error_responses;
        self.blocks_passed_over += blocks_passed_over;
        self.unused.add(unused);
    }

    /// The lines that are no call, each count after what it is of.
    pub fn no_calls(&self) -> [(&'static str, u64); 2] {
        [
            (
                "response lines without an id or a usage, no call",
                self.without_id,
            ),
            (
                "lines that answer a failed request, no call",
                self.error_responses,
            ),
        ]
    }

    /// What is not known or could not be used of the calls, each count after what it is of.
    pub fn left_out(&self) -> [(&'static str, u64); 8] {
        let Unused {
            agent_names,
            agent_ids,
            addressees,
            // An event alone tells these two.
            costs: _,
            purposes: _,
            ways,
            commits,
            sites,
            skills,
        } = self.unused;
        [
            (
                "blocks of responses passed over, their form not known",
                self.blocks_passed_over,
            ),
            ("subagent names that could not be used", agent_names),
            (
                "ids of subagents of workflows that could not be used",
                agent_ids,
            ),
            ("message addressees that could not be used", addressees),
            ("calls whose way to a prompt could not be used", ways),
            ("commits that could not be used", commits),
            (
                "names of branches and worktrees that could not be used",
                sites,
            ),
            ("names of skills that could not be used", skills),
        ]
    }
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
        let failed = |error| io_error("reading a transcript file", file, error);
        let mut from = match File::open(file) {
            Ok(opened) => BufReader::new(opened),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Read {
                    gone: true,
                    ..Read::default()
                });
            }
            Err(error) => return Err(failed(error)),
        };
        let mut reading = Reading::of(file);
        let mut held = Vec::new();
        let unfinished = loop {
            match next_piece(&mut from, &mut held).map_err(failed)? {
                Piece::Line(line) => reading.line(line, at, &self.repos, &self.unread_before),
                Piece::Unfinished => break true,
                Piece::End => break false,
            }
        };
        Ok(Read {
            unfinished,
            ..reading.told()
        })
    }
}

// ---- which files ----------------------------------------------------------

fn is_jsonl(path: &FilePath) -> bool {
    path.extension()
        .is_some_and(|extension| extension == EXTENSION)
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

/// What stands next in a file.
#[derive(Debug, PartialEq, Eq)]
enum Piece<'b> {
    /// A line, without its line break.
    Line(&'b [u8]),
    /// The last piece, with no line break after it: it is still being written, and no line yet
    /// (ADR-132).
    Unfinished,
    End,
}

/// Reads the next piece into `into`, which holds it with its line break until the next one is read.
fn next_piece<'b>(from: &mut impl BufRead, into: &'b mut Vec<u8>) -> io::Result<Piece<'b>> {
    into.clear();
    from.read_until(b'\n', into)?;
    Ok(match into.strip_suffix(b"\n") {
        Some(line) => Piece::Line(line.strip_suffix(b"\r").unwrap_or(line)),
        None if into.is_empty() => Piece::End,
        None => Piece::Unfinished,
    })
}

/// One file, as its lines are put together.
struct Reading {
    file: PathBuf,
    placement: Placement,
    /// What each line tells by itself.
    telling: Telling,
    chain: Chain,
    later: Later,
    /// The responses, in the order these begin.
    groups: Vec<Group>,
    /// Where each of them is, by its message and its call.
    group_of: HashMap<(String, CallId), usize>,
    /// How many lines there were.
    lines: u64,
    unread_at: Vec<UnreadAt>,
    without_id: u64,
    error_responses: u64,
    /// The values of the lines, each by itself, that could not be used.
    unused: Unused,
}

impl Reading {
    /// None of its lines yet. The meta file of a subagent is read here, once.
    fn of(file: &FilePath) -> Reading {
        Reading {
            file: file.to_path_buf(),
            placement: Placement::of(file),
            telling: Telling::new(Path::Record),
            chain: Chain::default(),
            later: Later::default(),
            groups: Vec::new(),
            group_of: HashMap::new(),
            lines: 0,
            unread_at: Vec::new(),
            without_id: 0,
            error_responses: 0,
            unused: Unused::default(),
        }
    }

    /// Everything the lines so far say: what the whole file says when it ends here. A last piece that
    /// is still being written is for who reads the file to tell.
    fn told(&self) -> Read {
        let mut telling = self.telling.clone();
        let mut read = Read {
            unread_at: self.unread_at.clone(),
            without_id: self.without_id,
            error_responses: self.error_responses,
            blocks_passed_over: self.later.blocks_passed_over,
            unused: self.unused,
            ..Read::default()
        };
        self.tell_start(&mut telling);
        let first_of = self.tell(&mut telling, &mut read.unused);
        self.tell_notices(&first_of, &mut telling);
        self.tell_commits(&mut telling);
        self.tell_workflows(&mut telling, &mut read);
        read.told = telling.told();
        read
    }

    /// Takes in the next line, which is read at `at`.
    fn line(&mut self, line: &[u8], at: Moment, repos: &Repos, before: &UnreadBefore) {
        count(&mut self.lines);
        let unused = &mut self.unused;
        read_calls(line, repos, &mut self.telling, &mut self.later, unused);
        let (start, kind) = match read_line(line, &self.placement) {
            line::Read::Refused(why) => return self.unread(line, why, at),
            line::Read::Line { start, kind } => (*start, kind),
        };
        self.chain.add(&start);
        match kind {
            Kind::NoCall => {}
            Kind::WithoutId => count(&mut self.without_id),
            Kind::ErrorResponse => count(&mut self.error_responses),
            Kind::Unread(why) => return self.unread(line, why, at),
            Kind::Response(response) => self.take(start, *response),
        }
        self.telling.read(line, before);
    }

    fn unread(&mut self, bytes: &[u8], why: String, at: Moment) {
        self.telling.unread(bytes, &why, at);
        self.unread_at.push(UnreadAt {
            line: self.lines,
            why,
        });
    }

    /// Takes in a line of a response. A response writes each of its blocks on a line of its own, so the
    /// messages of one that says nothing else are read too.
    fn take(&mut self, start: Start, response: Response) {
        let key = (response.message.clone(), response.call.clone());
        let at = *self.group_of.entry(key).or_insert(self.groups.len());
        if at == self.groups.len() {
            self.groups.push(Group {
                start,
                says: Vec::new(),
                skills: Vec::new(),
            });
        }
        let group = &mut self.groups[at];
        let addressees = &mut self.unused.addressees;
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
            count(&mut self.unused.agent_names);
        }
        group.says.push(response);
    }

    /// Tells of the subagent the file is the record of. It is known by the session that the first line
    /// that names one names.
    fn tell_start(&self, telling: &mut Telling) {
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
        let subagent = telling.subagent(&key);
        // One that names no tool call says that the subagent is there, and no more.
        if let Some((tool_call, parent)) = &meta.started_by {
            subagent.started_by(tool_call.clone());
            subagent.is_under(parent.clone());
        }
    }

    /// Tells of the responses. Gives the first of each prompt of the session itself.
    fn tell(
        &self,
        telling: &mut Telling,
        unused: &mut Unused,
    ) -> HashMap<(SessionId, PromptId), CallId> {
        let agent = self.placement.agent().map(|(agent, meta)| {
            let started_by = meta.started_by.as_ref().map(|(tool_call, _)| tool_call);
            let shape = FileShape::of(&self.chain, started_by, meta.begins_with_copy);
            (agent.clone(), shape)
        });
        let lines = match &agent {
            None => Lines::Session,
            Some((_, Shape::Is(shape))) => Lines::Agent { copy: &shape.copy },
            Some((_, Shape::Unusable | Shape::NotWhole)) => Lines::Unsure,
        };
        let mut skills = SkillWays::new(&self.chain, lines);
        let mut prompts: Walks<'_, Option<PromptId>> = Walks::new(&self.chain);
        let mut answers: Walks<'_, Answers> = Walks::new(&self.chain);
        let mut first_of = HashMap::new();
        for load in self.chain.links().flat_map(|link| &link.shape.loads) {
            if load.skill.is_none() {
                count(&mut unused.skills);
            }
        }
        for Group {
            start,
            says,
            skills: named,
        } in &self.groups
        {
            let Some(first) = says.first() else {
                continue;
            };
            let (id, session) = (first.call.clone(), first.statement.session.clone());
            let call = telling.call(&id);

            let prompt = prompts.prompt(start);
            let answer = agent.as_ref().map(|(agent, shape)| {
                let answer = match shape {
                    Shape::Is(shape) => Some(answers.answer(start, shape)),
                    Shape::Unusable => Some(Found::Unusable),
                    Shape::NotWhole => None,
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
            if prompt == Found::Unusable || matches!(answer, Some((_, Some(Found::Unusable)))) {
                count(&mut unused.ways);
            }
            let prompt = match prompt {
                Found::Is(prompt) => prompt,
                Found::Unusable => None,
            };
            match (answer, &prompt) {
                (Some((key, Some(Found::Is(answer)))), _) => call.answered(key, answer),
                (Some((key, Some(Found::Unusable))), _) => call.answered(key, Answers::Untold),
                // Nothing at all, so that what is estimated of it stands meanwhile.
                (Some((_, None)), _) => {}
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
                            by: skills.loaded_by(start, skill),
                        });
                    }
                    Err(_) => count(&mut unused.skills),
                }
            }
            for line in says {
                let mut statement = line.statement.clone();
                statement.prompt.clone_from(&prompt);
                call.says(statement);
            }
        }
        first_of
    }

    /// A notice is told of one response of the prompt it began. Of a prompt that has none yet, no row
    /// tells: who finds one finds the notice again.
    fn tell_notices(
        &self,
        first_of: &HashMap<(SessionId, PromptId), CallId>,
        telling: &mut Telling,
    ) {
        for begun in &self.later.notices {
            let key = (begun.session.clone(), begun.prompt.clone());
            let Some(call) = first_of.get(&key) else {
                continue;
            };
            for of in &begun.tool_calls {
                let (session, prompt) = key.clone();
                telling.call(call).noticed(Notice {
                    session,
                    prompt,
                    of: of.clone(),
                });
            }
        }
    }

    fn tell_commits(&self, telling: &mut Telling) {
        let asked_by = self.telling.asked_by();
        for (tool_call, commit) in &self.later.made {
            let (id, Commit { hash, how }) = (tool_call.clone(), commit.clone());
            match asked_by.get(tool_call) {
                Some(call) => telling.call(call).asked_for(id).made(hash, how),
                None => telling.unasked().made(id, hash, how),
            }
        }
    }

    /// The record of a session says which tool call ran a workflow, and the directory of this which
    /// subagents it started. It is looked at each time, as their records come after that is said.
    fn tell_workflows(&self, telling: &mut Telling, read: &mut Read) {
        if !self.placement.is_of_session() {
            return;
        }
        for workflow in &self.later.workflows {
            let dir = dir_of_workflow(&self.file, &workflow.run);
            let found = agents_in(&dir).unwrap_or_else(|error| {
                read.unopened.push(Unopened::new(&dir, &error));
                AgentsIn::default()
            });
            let unused = &mut read.unused.agent_ids;
            *unused = unused.saturating_add(found.unused);
            for agent in found.agents {
                let key = AgentKey {
                    session: workflow.session.clone(),
                    agent,
                };
                let subagent = telling.subagent(&key);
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
            let (mut from, mut held) = (bytes, Vec::new());
            let mut read = Vec::new();
            let is_unfinished = loop {
                match next_piece(&mut from, &mut held).expect("it is read") {
                    Piece::Line(line) => read.push(line.to_vec()),
                    Piece::Unfinished => break true,
                    Piece::End => break false,
                }
            };
            assert_eq!(read, lines, "{bytes:?}");
            assert_eq!(is_unfinished, unfinished, "{bytes:?}");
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
