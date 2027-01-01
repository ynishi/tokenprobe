//! The lines of one session record of Codex, read into facts (ADR-185).
//!
//! ```text
//! the first line ─> whose the record is: the session, the thread, the provider
//! token_usage_record ─> a call: its id, its run, its turn, its tokens
//! task_started ───────> in which turn the instruction of a turn was given
//! turn_context ───────> where the calls of a turn were made
//! item_completed ─────> a tool call: the run and turn that asked for it, what it worked on
//! token_count ────────> whether an earlier version wrote the record
//! response_item ──────> not read: it holds the conversation
//! ```
//!
//! What is read of each line is what [`Reading`] names; every other member is passed over.
//!
//! What always holds:
//!
//! - A record can begin with a copy of that of another thread. A line that names a thread counts
//!   when it names that of the first line. A line that names none, of a turn, counts for the turns
//!   the lines of this thread name. So the order of the lines past the first changes nothing.
//! - A line that cannot be read is kept by its digest and size, with a reason that quotes nothing.
//! - Of a directory the names of the worktree and of the repository alone are handed on.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{
    Answers, AskedIn, Asker, Call, Client, Path, Run, Site, Source, Statement, Tokens, Unasked,
    Unread, WorkPlace,
};
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::subagent::{Parent, Subagent};
use tokenprobe_core::domain::words::{
    AgentId, AgentKey, AgentName, CallId, ClientName, Model, Moment, PromptId, ProviderName,
    SessionId, ToolCallId, ToolName, TurnId,
};

use super::provider::CLIENT;
use super::run::run_of;
use crate::adapters::shared::place::site_of;
use crate::adapters::shared::read::{Counted, Read, UnreadAt, Unused};
use crate::adapters::shared::repos::Repos;
use crate::adapters::shared::time::parse_time;
use crate::adapters::shared::unread::{self, UnreadBefore};

/// The items that are tool calls, each named by its kind.
const TOOLS: [&str; 5] = [
    "CommandExecution",
    "FileChange",
    "McpToolCall",
    "DynamicToolCall",
    "CollabAgentToolCall",
];
/// The tool call whose directory says what it worked on.
const COMMAND: &str = "CommandExecution";
/// The item of what was done with a subagent.
const SUBAGENT: &str = "SubAgentActivity";
/// The items of the conversation.
const CONVERSATION: [&str; 5] = [
    "UserMessage",
    "AgentMessage",
    "Reasoning",
    "Plan",
    "HookPrompt",
];

/// What records of Codex hold beside what they tell, each count after the words it is said in:
/// always all of them, in this order.
fn counted(
    older_version: u64,
    items_passed_over: u64,
    values_unused: u64,
    without_owner: u64,
) -> Counted {
    Counted::of(vec![
        (
            "records with responses of an earlier version of Codex, which have no id",
            older_version,
        ),
        (
            "items of records of a kind that is not known, passed over",
            items_passed_over,
        ),
        (
            "values of records of Codex that could not be used",
            values_unused,
        ),
        (
            "records of Codex whose first line does not say whose they are, not read",
            without_owner,
        ),
    ])
}

/// What is counted of this many files that are named as records and whose first line does not say
/// whose they are.
pub(crate) fn without_owner(count: u64) -> Counted {
    counted(0, 0, 0, count)
}

/// Whether a record that begins with this line is one of Codex.
pub fn begins(first: &[u8]) -> bool {
    meta_of(first).is_some()
}

/// What the first line of a file says of whose it is.
pub(super) enum First {
    /// Of this session, and of this thread of it.
    Of(SessionId, String),
    /// It is a line of another kind of record.
    OfAnother,
    /// It does not say: it is no JSON object that has a type, or it names the owner of a record of
    /// Codex and the ids cannot be used.
    Unsaid,
}

pub(super) fn first_of(first: &[u8]) -> First {
    let line: Option<Line> = std::str::from_utf8(first).ok().and_then(object);
    match line {
        None => First::Unsaid,
        Some(line) if line.kind != "session_meta" => First::OfAnother,
        Some(_) => {
            let owner = meta_of(first).and_then(|meta| {
                let session = SessionId::new(meta.session_id.as_deref()?).ok()?;
                Some(First::Of(session, meta.id))
            });
            owner.unwrap_or(First::Unsaid)
        }
    }
}

/// Whether the first line of a file that is named as a record does not say whose it is.
pub fn is_without_owner(first: &[u8]) -> bool {
    matches!(first_of(first), First::Unsaid)
}

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<Value>,
    #[serde(borrow)]
    payload: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct MetaLine {
    session_id: Option<String>,
    id: String,
    parent_thread_id: Option<String>,
    model_provider: Option<String>,
    agent_role: Option<String>,
}

#[derive(Deserialize)]
struct UsageLine {
    thread_id: String,
    turn_id: String,
    session_id: String,
    root_turn_id: Option<String>,
    response_id: String,
    model: Option<Value>,
    usage: Usage,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    cached_input_tokens: u64,
    cache_write_input_tokens: u64,
    output_tokens: u64,
    total_tokens: u64,
}

#[derive(Deserialize)]
struct ContextLine {
    turn_id: String,
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct EventLine {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct StartedLine {
    turn_id: String,
    turn_attribution: Option<Attribution>,
}

#[derive(Deserialize)]
struct Attribution {
    parent_turn_id: Option<String>,
}

#[derive(Deserialize)]
struct ItemLine {
    thread_id: String,
    turn_id: String,
    item: Item,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    cwd: Option<Value>,
    #[serde(rename = "kind")]
    activity: Option<Value>,
    agent_thread_id: Option<Value>,
}

#[derive(Deserialize)]
struct CountLine {
    info: Option<Value>,
}

/// A structure from a JSON object, and never by position from an array.
fn object<'a, T: Deserialize<'a>>(text: &'a str) -> Option<T> {
    if !text.trim_start().starts_with('{') {
        return None;
    }
    serde_json::from_str(text).ok()
}

/// The first line of a record, when it is one of Codex.
fn meta_of(first: &[u8]) -> Option<MetaLine> {
    let line: Line = object(std::str::from_utf8(first).ok()?)?;
    if line.kind != "session_meta" {
        return None;
    }
    object(line.payload?.get())
}

/// Whose a record is, as its first line says.
struct Meta {
    session: SessionId,
    thread: String,
    /// None: the session itself.
    agent: Option<AgentId>,
    name: Option<AgentName>,
    parent: Option<Parent>,
    client: Client,
}

/// A response of this thread.
struct Response {
    call: CallId,
    turn: TurnId,
    said: Statement,
}

/// A tool call this thread asked for.
struct Tool {
    id: ToolCallId,
    turn: TurnId,
    asked: AskedIn,
    name: Option<ToolName>,
    worked_on: Option<WorkPlace>,
    sent_to: Option<AgentId>,
}

/// What the lines that name no thread say of a turn.
#[derive(Default)]
struct Turn {
    sites: BTreeSet<Site>,
    given_in: BTreeSet<TurnId>,
}

/// One record, as its lines are put together.
#[derive(Default)]
pub struct Reading {
    lines: u64,
    meta: Option<Meta>,
    responses: Vec<Response>,
    tools: Vec<Tool>,
    /// The subagents that were started, each with the tool call.
    started: Vec<(AgentId, ToolCallId)>,
    turns: BTreeMap<TurnId, Turn>,
    unread: Vec<Unread>,
    unread_at: Vec<UnreadAt>,
    has_usage: bool,
    /// It holds tokens of a response that has no id, as an earlier version writes them. They are no
    /// call.
    of_older_version: bool,
    /// Items of a kind that is not known.
    items_passed_over: u64,
    /// Values that could not be used. What held one is told without it.
    unused: u64,
    /// Names of worktrees that are no word.
    unused_sites: u64,
}

impl Reading {
    /// None of its lines yet.
    pub fn begun() -> Reading {
        Reading::default()
    }

    /// Reads the next line, without its line break, at `at`. What could not be read before is not
    /// looked for in a record of Codex.
    pub fn line(&mut self, line: &[u8], at: Moment, repos: &Repos, _before: &UnreadBefore) {
        self.lines = self.lines.saturating_add(1);
        if self.lines == 1 {
            self.first(line, at);
            return;
        }
        let read: Option<Line> = std::str::from_utf8(line).ok().and_then(object);
        let Some(read) = read else {
            return self.not_read(line, "it is not a JSON object that has a type", at);
        };
        let payload = read.payload.map_or("", RawValue::get);
        let taken = match read.kind.as_str() {
            "token_usage_record" => {
                self.has_usage = true;
                self.usage(payload, read.timestamp.as_ref())
            }
            "turn_context" => {
                self.context(payload, repos);
                Ok(())
            }
            "event_msg" => {
                self.event(payload, repos);
                Ok(())
            }
            // Lines of another type are passed over unread: the conversation is in some of them.
            _ => Ok(()),
        };
        if let Err(why) = taken {
            self.not_read(line, why, at);
        }
    }

    fn first(&mut self, line: &[u8], at: Moment) {
        let meta = meta_of(line).and_then(|said| {
            let session = SessionId::new(said.session_id.as_deref()?).ok()?;
            let agent = run_of(&session, &said.id).ok()?;
            Some((session, agent, said))
        });
        let Some((session, agent, said)) = meta else {
            return self.not_read(line, "it does not say whose the record is", at);
        };
        let Ok(name) = ClientName::new(CLIENT) else {
            return;
        };
        let provider = self.used(said.model_provider.as_deref(), ProviderName::new);
        let role = self.used(said.agent_role.as_deref(), AgentName::new);
        let parent =
            said.parent_thread_id
                .as_deref()
                .and_then(|parent| match run_of(&session, parent) {
                    Ok(Some(agent)) => Some(Parent::Agent(agent)),
                    Ok(None) => Some(Parent::Main),
                    Err(_) => {
                        self.pass_by();
                        None
                    }
                });
        self.meta = Some(Meta {
            session,
            thread: said.id,
            parent: agent.as_ref().and(parent),
            name: agent.as_ref().and(role),
            agent,
            client: Client { name, provider },
        });
    }

    fn usage(&mut self, payload: &str, timestamp: Option<&Value>) -> Result<(), &'static str> {
        let read: UsageLine = object(payload).ok_or("a line of tokens lacks an id or a count")?;
        let Some(meta) = &self.meta else {
            return Ok(());
        };
        if read.thread_id != meta.thread {
            return Ok(());
        }
        let Usage {
            input_tokens,
            cached_input_tokens: cache_read,
            cache_write_input_tokens: cache_write,
            output_tokens: output,
            total_tokens,
        } = read.usage;
        if input_tokens.checked_add(output) != Some(total_tokens) {
            return Err("the tokens do not add up to their total");
        }
        let input = input_tokens
            .checked_sub(cache_read)
            .and_then(|input| input.checked_sub(cache_write))
            .ok_or("the input is less than what of it went through the cache")?;
        let no_id = "an id of a line of tokens cannot be used";
        let call = CallId::new(&read.response_id).map_err(|_| no_id)?;
        let session = SessionId::new(&read.session_id).map_err(|_| no_id)?;
        let turn = TurnId::new(&read.turn_id).map_err(|_| no_id)?;
        let (run, prompt) = match meta.agent.clone() {
            None => {
                let prompt = PromptId::new(&read.turn_id).map_err(|_| no_id)?;
                (Run::Main, Some(prompt))
            }
            Some(id) => {
                let run = Run::Agent {
                    id,
                    name: meta.name.clone(),
                };
                (run, None)
            }
        };
        // What the record of a subagent names, and not what the call served: the way up tells that.
        let root = meta.agent.as_ref().and(read.root_turn_id.as_deref());
        let client = meta.client.clone();
        let prompt = prompt.or_else(|| self.used(root, PromptId::new));
        let timestamp = timestamp.filter(|said| !said.is_null());
        let at = timestamp.and_then(|said| {
            let at = said.as_str().and_then(|text| parse_time(text).ok());
            if at.is_none() {
                self.pass_by();
            }
            at
        });
        let model = read.model.as_ref().filter(|model| !model.is_null());
        let model = model.and_then(|model| {
            let model = model.as_str().and_then(|model| Model::new(model).ok());
            if model.is_none() {
                self.pass_by();
            }
            model
        });
        let said = Statement {
            from: Source::Record,
            session,
            run,
            prompt,
            model,
            at,
            tokens: Tokens {
                input,
                output,
                cache_read,
                cache_write,
                cache_write_split: None,
            },
            client: Some(client),
        };
        self.responses.push(Response { call, turn, said });
        Ok(())
    }

    fn context(&mut self, payload: &str, repos: &Repos) {
        let Some(read) = object::<ContextLine>(payload) else {
            return self.pass_by();
        };
        let Ok(turn) = TurnId::new(&read.turn_id) else {
            return self.pass_by();
        };
        let Some(cwd) = read.cwd else {
            return;
        };
        match directory_of(&cwd) {
            Some(directory) => {
                let site = site_of(&directory, repos, &mut self.unused_sites);
                self.turns.entry(turn).or_default().sites.insert(site);
            }
            None => self.pass_by(),
        }
    }

    fn event(&mut self, payload: &str, repos: &Repos) {
        let Some(event) = object::<EventLine>(payload) else {
            return self.pass_by();
        };
        match event.kind.as_str() {
            "task_started" => self.started_turn(payload),
            "item_completed" => self.item(payload, repos),
            "token_count" => {
                let read = object::<CountLine>(payload);
                let has_tokens = read
                    .and_then(|read| read.info)
                    .is_some_and(|info| info.is_object());
                // Every response of a version that names them is told before its count.
                self.of_older_version |= has_tokens && !self.has_usage;
            }
            _ => {}
        }
    }

    fn started_turn(&mut self, payload: &str) {
        let Some(read) = object::<StartedLine>(payload) else {
            return self.pass_by();
        };
        let Some(parent) = read.turn_attribution.and_then(|one| one.parent_turn_id) else {
            return;
        };
        match (TurnId::new(&read.turn_id), TurnId::new(&parent)) {
            (Ok(turn), Ok(parent)) => {
                self.turns.entry(turn).or_default().given_in.insert(parent);
            }
            _ => self.pass_by(),
        }
    }

    fn item(&mut self, payload: &str, repos: &Repos) {
        let Some(read) = object::<ItemLine>(payload) else {
            return self.pass_by();
        };
        let Some(meta) = &self.meta else {
            return;
        };
        if read.thread_id != meta.thread {
            return;
        }
        let item = read.item;
        let kind = item.kind.as_str();
        let activity = item.activity.as_ref().and_then(Value::as_str);
        let is_tool = TOOLS.contains(&kind);
        let is_of_subagent = kind == SUBAGENT && matches!(activity, Some("started" | "interacted"));
        if !is_tool && !is_of_subagent {
            // The end of a subagent is known, and is no tool call.
            let is_known =
                CONVERSATION.contains(&kind) || (kind == SUBAGENT && activity == Some("completed"));
            if !is_known {
                self.items_passed_over = self.items_passed_over.saturating_add(1);
            }
            return;
        }
        let id = item.id.as_deref().and_then(|id| ToolCallId::new(id).ok());
        let turn = TurnId::new(&read.turn_id).ok();
        let by = match &meta.agent {
            None => PromptId::new(&read.turn_id).ok().map(Asker::Main),
            Some(id) => turn.clone().map(|turn| Asker::Agent {
                id: id.clone(),
                turn,
            }),
        };
        let (Some(id), Some(turn), Some(by)) = (id, turn, by) else {
            return self.pass_by();
        };
        let asked = AskedIn {
            session: meta.session.clone(),
            client: Some(meta.client.name.clone()),
            by,
        };
        let other = item.agent_thread_id.as_ref().and_then(Value::as_str);
        // The session itself is no subagent: nothing is started as it, and a message to it is none
        // to a subagent.
        let subagent = other.map(|thread| run_of(&meta.session, thread));
        let mut tool = Tool {
            id,
            turn,
            asked,
            name: is_tool.then(|| ToolName::new(kind).ok()).flatten(),
            worked_on: None,
            sent_to: None,
        };
        match subagent {
            Some(Ok(Some(agent))) if activity == Some("started") => {
                self.started.push((agent, tool.id.clone()));
            }
            Some(Ok(agent)) if activity == Some("interacted") => tool.sent_to = agent,
            Some(Err(_)) => self.pass_by(),
            // What was done with a subagent names its thread.
            None if is_of_subagent => self.pass_by(),
            _ => {}
        }
        if kind == COMMAND
            && let Some(cwd) = &item.cwd
        {
            match cwd.as_str().and_then(directory_of) {
                Some(directory) => {
                    let site = site_of(&directory, repos, &mut self.unused_sites);
                    tool.worked_on = WorkPlace::of(site.repo, site.worktree);
                }
                None => self.pass_by(),
            }
        }
        self.tools.push(tool);
    }

    /// All the lines so far tell.
    pub fn told(&self) -> Read {
        let mut calls: BTreeMap<&CallId, Call> = BTreeMap::new();
        let mut unasked = Unasked::default();
        let mut subagents: BTreeMap<AgentKey, Subagent> = BTreeMap::new();
        if let Some(meta) = &self.meta {
            let key = |agent: &AgentId| AgentKey {
                session: meta.session.clone(),
                agent: agent.clone(),
            };
            let own = meta.agent.as_ref().map(key);
            let mut named = BTreeSet::new();
            for response in &self.responses {
                named.insert(&response.turn);
                let call = calls
                    .entry(&response.call)
                    .or_insert_with(|| Call::named(response.call.clone()));
                call.says(response.said.clone());
                if let Some(own) = &own {
                    call.answered(own.clone(), Answers::OfTurn(response.turn.clone()));
                }
                let turn = self.turns.get(&response.turn);
                for site in turn.into_iter().flat_map(|turn| &turn.sites) {
                    call.made_at(site.clone());
                }
            }
            for tool in &self.tools {
                named.insert(&tool.turn);
                let told = unasked.asked_in(tool.id.clone(), tool.asked.clone());
                if let Some(name) = &tool.name {
                    told.is_of(name.clone());
                }
                if let Some(place) = &tool.worked_on {
                    told.worked_on(place.clone());
                }
                if let Some(to) = &tool.sent_to {
                    told.sent(to.clone());
                }
            }
            if let Some(own) = own {
                let mut subagent = Subagent::named(own.clone());
                if let Some(parent) = &meta.parent {
                    subagent.is_under(parent.clone());
                }
                for turn in named {
                    let given = self.turns.get(turn);
                    for in_turn in given.into_iter().flat_map(|one| &one.given_in) {
                        subagent.was_given(turn.clone(), in_turn.clone());
                    }
                }
                subagents.insert(own, subagent);
            }
            for (agent, tool_call) in &self.started {
                let key = key(agent);
                subagents
                    .entry(key.clone())
                    .or_insert_with(|| Subagent::named(key))
                    .started_by(tool_call.clone(), KnownBy::SameId);
            }
        }
        Read {
            told: Told {
                calls: calls.into_values().collect(),
                unasked,
                subagents: subagents.into_values().collect(),
                unread: self.unread.clone(),
                ..Told::default()
            },
            unread_at: self.unread_at.clone(),
            beside: counted(
                u64::from(self.of_older_version),
                self.items_passed_over,
                self.unused,
                0,
            ),
            unused: Unused {
                sites: self.unused_sites,
                ..Unused::default()
            },
            ..Read::default()
        }
    }

    /// Counts a value that could not be used.
    fn pass_by(&mut self) {
        self.unused = self.unused.saturating_add(1);
    }

    /// The word of a text that is there; counted when it is none.
    fn used<T, E>(&mut self, text: Option<&str>, word: fn(&str) -> Result<T, E>) -> Option<T> {
        let made = word(text?);
        if made.is_err() {
            self.pass_by();
        }
        made.ok()
    }

    /// Keeps a line that cannot be read by the digest and the size of its bytes.
    fn not_read(&mut self, line: &[u8], why: &str, at: Moment) {
        self.unread_at.push(UnreadAt {
            line: self.lines,
            why: why.to_owned(),
        });
        self.unread
            .extend(unread::input(line, why, Path::Record, at));
    }
}

/// The directory a member names: a path as it stands, or the path of a `file://` URL. None when the
/// URL names none.
fn directory_of(text: &str) -> Option<String> {
    let Some(rest) = text.strip_prefix("file://") else {
        return Some(text.to_owned());
    };
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digit = |byte: Option<u8>| char::from(byte?).to_digit(16);
            let (high, low) = (digit(bytes.next())?, digit(bytes.next())?);
            decoded.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    let decoded = String::from_utf8(decoded).ok()?;
    // Of a drive of Windows the slash before it is no part of the path.
    let has_drive = decoded.as_bytes().get(2) == Some(&b':');
    Some(if has_drive {
        decoded[1..].to_owned()
    } else {
        decoded
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_of_a_directory_is_decoded_and_one_that_names_none_is_refused() {
        for (text, directory) in [
            ("/srv/work", Some("/srv/work")),
            ("file:///srv/a%20b", Some("/srv/a b")),
            ("file://localhost/srv", Some("/srv")),
            ("file:///C:/work", Some("C:/work")),
            ("file://host/srv", None),
            ("file:///srv/%2", None),
            ("file:///srv/%zz", None),
            ("file:///srv/%ff", None),
        ] {
            assert_eq!(directory_of(text).as_deref(), directory, "{text}");
        }
    }

    #[test]
    fn a_line_that_cannot_be_read_is_kept_by_its_digest_and_size() {
        let mut reading = Reading::begun();
        let at = Moment::at(7);
        reading.line(b"abc", at, &Repos::default(), &UnreadBefore::default());
        let read = reading.told();
        let [unread] = read.told.unread.as_slice() else {
            panic!("one line: {read:?}")
        };
        assert_eq!(
            unread.digest.as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!((unread.size, unread.path, unread.at), (3, Path::Record, at));
        let why = "it does not say whose the record is";
        assert_eq!(unread.why.as_str(), why);
        let why = why.to_owned();
        assert_eq!(read.unread_at, [UnreadAt { line: 1, why }]);
    }

    #[test]
    fn every_count_of_the_records_is_said_also_when_it_is_none() {
        let counts = |of: &Counted| of.each().map(|(_, count)| count).collect::<Vec<_>>();
        let mut all = Reading::begun().told().beside;
        assert_eq!(counts(&all), [0, 0, 0, 0]);
        assert_eq!(counts(&without_owner(2)), [0, 0, 0, 2]);
        all.add(&without_owner(2));
        all.add(&without_owner(1));
        let each: Vec<_> = all.each().collect();
        assert_eq!(
            each,
            [
                (
                    "records with responses of an earlier version of Codex, which have no id",
                    0
                ),
                (
                    "items of records of a kind that is not known, passed over",
                    0
                ),
                ("values of records of Codex that could not be used", 0),
                (
                    "records of Codex whose first line does not say whose they are, not read",
                    3
                ),
            ]
        );
    }
}
