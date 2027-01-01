//! The session records of Claude Code, one file at a time (ADR-4, ADR-5, ADR-21, ADR-43, REQ-8, REQ-43).
//!
//! ```text
//! a path ─> shared::read::list() ─> the files, of which the notes of a workflow are passed over
//! a session ─> places ─> where its records are
//!
//! one file, its lines in order, as who reads it gives them to a `Reading`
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
//! | [`places`] | where the records of a session are |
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
//! - A [`Reading`] is of one file and takes a line at a time: it holds nothing of another file.
//! - Any number of lines tell what a file that ends there tells. So a file that is read in pieces and
//!   one that is read whole say the same (ADR-182).
//! - Every line is a response, a line of another kind, one without an id, the answer to a request that
//!   failed, or an unread input. Nothing is dropped unseen.
//! - Nothing is chosen here: a line of a response that says something else than the first, but for the
//!   time, gives a statement of its own, and the core decides what to keep of them (ADR-40).
//! - A member that serves only to find the prompt a call served costs the call nothing but that when
//!   it cannot be used (ADR-161). A response for which a way ended so is counted once.
//! - A commit belongs to the tool call that made it, and this to the response that asked for it. When no
//!   response of the file did, it is told of the tool call alone.
//!
//! What a file tells is a [`Read`], which also says what of it could not be read. A line that could not
//! be read before and is read now is told by the same digest, when who reads looks for it
//! ([`UnreadBefore`]).

mod calls;
mod line;
mod placement;
pub mod places;
mod result;
mod site;
mod skill;
mod tied;
mod walk;

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path as FilePath, PathBuf};

use tokenprobe_core::domain::call::{Answers, Commit, Notice, Path, Ran};
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::subagent::Parent;
use tokenprobe_core::domain::words::{AgentKey, CallId, Moment, PromptId, SessionId, SkillName};

use calls::{Later, read_calls};
use line::{Kind, Response, read_line};
use placement::{AgentsIn, NoMeta, Placement, agents_in, dir_of_workflow};
use skill::{Lines, SkillWays};
use walk::{Chain, FileShape, Found, Shape, Start, Walks};

// A listing passes these over, and it is told which they are.
pub(crate) use placement::is_journal;

use crate::adapters::claude_code::facts::{Telling, count};
use crate::adapters::shared::read::{Read, Unopened, UnreadAt, Unused};
use crate::adapters::shared::repos::Repos;
use crate::adapters::shared::unread::UnreadBefore;
use crate::adapters::wire::json::Member;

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
pub struct Reading {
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
    /// None of its lines yet, to read all of the file. The meta file of a subagent is read here, once.
    pub fn of(file: &FilePath) -> Reading {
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

    /// None of its lines yet, to read the file on as it grows. None at all when the meta file of the
    /// subagent is not there.
    pub fn begun(file: &FilePath) -> io::Result<Option<Reading>> {
        let reading = Reading::of(file);
        match reading.placement.no_meta() {
            Some(NoMeta::Missing) => Ok(None),
            Some(NoMeta::Unopened(error)) => Err(io::Error::new(error.kind(), error.to_string())),
            // Its lines say what is wrong with it, as when the whole file is read.
            Some(NoMeta::Form(_)) | None => Ok(Some(reading)),
        }
    }

    /// Everything the lines so far say: what the whole file says when it ends here. A last piece that
    /// is still being written is for who reads the file to tell.
    pub fn told(&self) -> Read {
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
    pub fn line(&mut self, line: &[u8], at: Moment, repos: &Repos, before: &UnreadBefore) {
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
            subagent.started_by(tool_call.clone(), KnownBy::SameId);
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
                // The id of the run the result names and that of the records in the directory
                // named for it are values the client wrote, and they are alike.
                subagent.started_by(workflow.tool_call.clone(), KnownBy::SameId);
                subagent.is_under(Parent::Main);
            }
        }
    }
}
