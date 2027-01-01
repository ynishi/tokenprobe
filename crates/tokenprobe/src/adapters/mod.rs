//! What tokenprobe knows of the agents it labels the work of. Each has a module of its own, which is
//! the one place that knows its words: what it writes and sends becomes values of the core there, and
//! what is told it is put into its form.
//!
//! ```text
//! the records, the events, the hooks of an agent ─> its module ─> values of the core
//!
//! the rest of the program ─> Agent ─> the module of that agent
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`claude_code`] | Claude Code |
//! | [`codex`] | Codex |
//! | [`antigravity`] | the Antigravity CLI |
//!
//! All of them are in the one program, whichever a user has: there is no feature to choose. A module
//! here names the core and itself and nothing else of this crate, so one agent is added beside
//! another and changes none; a test sees to it. The one exception is `wire`, which reads the forms
//! that more than one of them reads, JSON and the log export, and names no agent: an adapter may
//! name it.
//!
//! This module is no adapter: it is the list of them. What is outside of the adapters asks an
//! [`Agent`] for its words, and what it is [`Recorded`] or [`Hooked`] as for its session records and
//! its hooks, and does not name the module for them. An adapter gives what it knows by its own
//! types, and the types that are the same for all are made of them here. Which agent is meant is
//! said here alone:
//!
//! - whose a hook is: the command `hook` is told it (`--for`, by [`Agent::typed`]), and `listen` knows
//!   it by the path ([`Hooked::place_path`]);
//! - whose a part of a delivery of the log export is: [`decode_logs`], which reads it and tells it
//!   by the service its resource names;
//! - whose a call of the ledger is: [`agent_of`], by the client kept with it;
//! - whose a record is that `import` is given: [`Recorded::of_first_line`];
//! - whether an agent writes session records, and whether it runs hooks: [`Agent::recorded`] and
//!   [`Agent::hooked`];
//! - what does not know which agent it serves asks all of them: [`around_the_work`],
//!   [`names_no_type`] and [`tool_call_in`]. So do `records`, where session records are looked for,
//!   and `listen`, which follows those of each;
//! - what the tool `label` says its label covers, by the name the client gives itself: [`covers`].
//!
//! # Adding an agent
//!
//! It gets a module here and a line in the list of [`Agent`]. The build then stops at every `match`
//! on an agent. It does not stop at [`agent_of`], [`decode_logs`] and [`Recorded::of_first_line`],
//! which tell the agents apart and so have to be told of the new one. An agent whose sessions
//! `import` and `listen` read is one of [`Recorded`], which says where its records are ([`Kept`])
//! and what a line means ([`Reading`]), and one that has hooks is one of [`Hooked`], which says what
//! is heard of them ([`Hooked::heard`]), how it is answered ([`Hooked::written`]) and what `listen`
//! takes of them ([`Hooked::notice`]). The build does not stop at what names a module by itself: the
//! setup, `labelling`, and what takes the text of a time or the names of the repositories. These
//! have to be looked for; the test of the borders lists them.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tokenprobe_core::app::intake::Told;
use tokenprobe_core::domain::call::{Client, Site};
use tokenprobe_core::domain::evidence::Strength;
use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::subagent::Subagent;
use tokenprobe_core::domain::words::{
    AgentId, ClientName, Moment, Purpose, SessionId, WorktreeName,
};

use self::antigravity::{
    event as antigravity_event, hook as antigravity_hook, provider as antigravity_provider,
};
use self::claude_code::{event, hook, provider, record, settings, stand, time};
use self::codex::{files, hook as codex_hook, provider as codex_provider, record as codex_record};
use crate::labelling;

pub mod antigravity;
pub mod claude_code;
pub mod codex;
mod wire;

pub use claude_code::event::Decoded;
pub use claude_code::facts::{UnreadBefore, Unused};
pub use claude_code::hook::{
    ATTENDED, Answer, Happened, Input, Labelled, NotAnInput, On, ToAgent, Within,
};
pub use claude_code::record::{Listed, SourceError, Unopened, UnreadAt};
pub use claude_code::repos::Repos;
pub use claude_code::stand::Noticed;
pub use codex::files::RecordName;

/// Declares the agents from one list, so that [`Agent::ALL`] cannot lack one.
macro_rules! agents {
    ($($(#[$doc:meta])* $agent:ident = ($typed:expr, $title:literal),)+) => {
        /// An agent whose work is labelled.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Agent {
            $($(#[$doc])* $agent,)+
        }

        impl Agent {
            /// Every one.
            pub const ALL: [Agent; [$(Agent::$agent),+].len()] = [$(Agent::$agent),+];

            /// What a user types to name it, after `--for`.
            pub fn typed(self) -> &'static str {
                match self {
                    $(Agent::$agent => $typed,)+
                }
            }

            /// What it is called where the values of `--for` are listed.
            pub fn title(self) -> &'static str {
                match self {
                    $(Agent::$agent => $title,)+
                }
            }
        }
    };
}

agents! {
    /// Claude Code.
    ClaudeCode = ("claude-code", "Claude Code"),
    /// Codex.
    Codex = (codex_provider::CLIENT, "Codex"),
    /// The Antigravity CLI.
    Antigravity = (antigravity_provider::CLIENT, "the Antigravity CLI"),
}

/// The agents whose session records are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Recorded {
    /// Claude Code.
    ClaudeCode,
    /// Codex.
    Codex,
}

/// The agents that run hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hooked {
    /// Claude Code.
    ClaudeCode,
    /// Codex.
    Codex,
    /// The Antigravity CLI.
    Antigravity,
}

/// What one delivery of the log export, received at `at`, holds: each part with the agent that sent
/// it. Whose a resource is, the service it names says; one that does not name that of the
/// Antigravity CLI is of Claude Code, and so is a delivery that cannot be read.
pub fn decode_logs(body: &[u8], at: Moment) -> Vec<(Agent, Decoded)> {
    let resources = match wire::otlp::resources(body) {
        Ok(resources) => resources,
        Err(why) => return vec![(Agent::ClaudeCode, event::unread(body, &why, at))],
    };
    let (of_antigravity, of_claude_code): (Vec<_>, Vec<_>) = resources
        .into_iter()
        .partition(|resource| sender_of(resource) == Agent::Antigravity);
    let mut parts = Vec::new();
    if !of_claude_code.is_empty() || of_antigravity.is_empty() {
        parts.push((Agent::ClaudeCode, event::decode(of_claude_code, at)));
    }
    if !of_antigravity.is_empty() {
        let heard = antigravity_event::decode(of_antigravity, at);
        let decoded = Decoded {
            told: heard.told,
            unused: Unused {
                ways: heard.unused_ways,
                ..Unused::default()
            },
            without_id: heard.without_id,
            untied: heard.untied,
        };
        parts.push((Agent::Antigravity, decoded));
    }
    parts
}

/// The one attribute of a resource by which its sender is told.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ServiceName;

impl wire::otlp::Key for ServiceName {
    const ALL: &'static [ServiceName] = &[ServiceName];

    fn name(self) -> &'static str {
        "service.name"
    }
}

/// Whose the records of a resource are. A resource that names its service not once is one of Claude
/// Code.
fn sender_of(resource: &wire::otlp::Resource) -> Agent {
    let named = wire::otlp::Attributes::<ServiceName>::of(&resource.attributes);
    let service = (!named.is_repeated(ServiceName))
        .then(|| named.text(ServiceName).ok().flatten())
        .flatten();
    match service.as_deref() {
        Some(antigravity_provider::SERVICE) => Agent::Antigravity,
        _ => Agent::ClaudeCode,
    }
}

/// The agent of a call, by the client kept with it. None: one a newer program knows.
pub fn agent_of(client: Option<&Client>) -> Option<Agent> {
    agent_named(client.map(|client| &client.name))
}

/// The same, by the name alone, as it is kept with where a tool call was asked for.
fn agent_named(client: Option<&ClientName>) -> Option<Agent> {
    match client {
        // The calls of Claude Code are told with no client.
        None => Some(Agent::ClaudeCode),
        Some(name) => Agent::ALL
            .into_iter()
            .find(|agent| agent.name() == name.as_str()),
    }
}

/// The name a row writes for the program that made a call or asked for a tool call: that of the
/// agent, or the name that was received when it is one of none.
pub fn client_name(client: Option<&ClientName>) -> &str {
    match (agent_named(client), client) {
        (Some(agent), _) => agent.name(),
        (None, Some(name)) => name.as_str(),
        // With no name it is one of the agents, so this is not reached.
        (None, None) => Agent::ClaudeCode.name(),
    }
}

/// The provider of a call, as the GenAI conventions name it: that of the agent whose calls are told
/// with no client, or the one that was received with it. None when none was.
pub fn provider_of(client: Option<&Client>) -> Option<&str> {
    let Some(client) = client else {
        return Some(provider::PROVIDER);
    };
    let received = client.provider.as_ref().map(|name| name.as_str());
    match agent_of(Some(client)) {
        // It names its providers otherwise than the conventions do.
        Some(Agent::Antigravity) => received.map(antigravity_provider::convention),
        Some(Agent::ClaudeCode | Agent::Codex) | None => received,
    }
}

impl Agent {
    /// The name its rows are written with.
    pub fn name(self) -> &'static str {
        match self {
            Agent::ClaudeCode => provider::CLIENT,
            Agent::Codex => codex_provider::CLIENT,
            Agent::Antigravity => antigravity_provider::CLIENT,
        }
    }

    /// What it is as one whose session records are read; none when none of it are. Here alone is
    /// that said.
    pub fn recorded(self) -> Option<Recorded> {
        match self {
            Agent::ClaudeCode => Some(Recorded::ClaudeCode),
            Agent::Codex => Some(Recorded::Codex),
            Agent::Antigravity => None,
        }
    }

    /// What it is as one that runs hooks; none when it runs none. Here alone is that said.
    pub fn hooked(self) -> Option<Hooked> {
        match self {
            Agent::ClaudeCode => Some(Hooked::ClaudeCode),
            Agent::Codex => Some(Hooked::Codex),
            Agent::Antigravity => Some(Hooked::Antigravity),
        }
    }

    /// Whether a call that the events alone told of, for this purpose, lacks no record: none of one
    /// whose records are not read does.
    pub fn never_records(self, purpose: Option<&Purpose>) -> bool {
        self.recorded()
            .is_none_or(|of| purpose.is_some_and(|one| of.never_records(one)))
    }
}

impl Recorded {
    /// The agent it is.
    pub fn agent(self) -> Agent {
        match self {
            Recorded::ClaudeCode => Agent::ClaudeCode,
            Recorded::Codex => Agent::Codex,
        }
    }

    /// Whether it writes no record of the calls for this purpose.
    pub fn never_records(self, purpose: &Purpose) -> bool {
        match self {
            Recorded::ClaudeCode => provider::is_never_recorded(purpose),
            Recorded::Codex => false,
        }
    }

    /// Whose the record is that begins with this line.
    pub fn of_first_line(line: &[u8]) -> Recorded {
        if codex_record::begins(line) {
            Recorded::Codex
        } else {
            Recorded::ClaudeCode
        }
    }

    /// Whether the file at `path`, whose first line is `first`, is named as a record of an agent that
    /// names the owner in that line, and the line does not.
    pub fn is_without_owner(path: &Path, first: &[u8]) -> bool {
        let name = path.file_name().and_then(|name| name.to_str());
        name.is_some_and(files::is_record_name) && codex_record::is_without_owner(first)
    }

    /// The directory it keeps its session records in, or why that cannot be told.
    pub fn records_directory(self) -> Result<PathBuf, String> {
        match self {
            Recorded::ClaudeCode => settings::file::directory().map_err(|why| why.to_string()),
            Recorded::Codex => files::directory().map_err(|why| why.to_string()),
        }
    }

    /// Its records below a directory it keeps them in, which need not be there.
    pub fn kept_below(self, directory: PathBuf) -> Kept {
        match self {
            Recorded::ClaudeCode => Kept::ClaudeCode(directory),
            Recorded::Codex => Kept::Codex(Box::new(files::Files::below(directory))),
        }
    }

    /// What the lines of its record at `path` are read into, when all of it is read.
    pub fn reading(self, path: &Path) -> Reading {
        match self {
            Recorded::ClaudeCode => Reading::ClaudeCode(Box::new(record::Reading::of(path))),
            Recorded::Codex => Reading::Codex(Box::new(codex_record::Reading::begun())),
        }
    }

    /// The same, when it is read on as it grows. None while what it is read by is not there.
    pub fn reading_on(self, path: &Path) -> io::Result<Option<Reading>> {
        match self {
            Recorded::ClaudeCode => {
                let reading = record::Reading::begun(path)?;
                Ok(reading.map(|reading| Reading::ClaudeCode(Box::new(reading))))
            }
            Recorded::Codex => Ok(Some(self.reading(path))),
        }
    }
}

impl Hooked {
    /// The agent it is.
    pub fn agent(self) -> Agent {
        match self {
            Hooked::ClaudeCode => Agent::ClaudeCode,
            Hooked::Codex => Agent::Codex,
            Hooked::Antigravity => Agent::Antigravity,
        }
    }

    /// The path what its hooks say is sent to.
    pub fn place_path(self) -> &'static str {
        match self {
            Hooked::ClaudeCode => stand::PATH,
            Hooked::Codex => codex_hook::PATH,
            Hooked::Antigravity => antigravity_hook::PATH,
        }
    }

    /// Reads what came to that path: none in it for a hook that tells `listen` nothing. Refused for
    /// one that cannot be read, which `listen` counts.
    pub fn notice(self, body: &[u8]) -> Result<Option<FromHook>, NotAnInput> {
        match self {
            Hooked::ClaudeCode => stand::read(body).map(|noticed| noticed.map(FromHook::Place)),
            // The command `hook` sends what tells of a place, or that it could not read one.
            Hooked::Codex => {
                let seen = codex_hook::Sent::read(body).map_err(|_| NotAnInput)?;
                let noticed = Noticed::at(seen.session, seen.look, seen.directory)?;
                Ok(Some(FromHook::Place(noticed)))
            }
            // The same, and what a tool call ties.
            Hooked::Antigravity => {
                match antigravity_hook::Sent::read(body).map_err(|_| NotAnInput)? {
                    antigravity_hook::Seen::Place {
                        session,
                        look,
                        directory,
                    } => {
                        let noticed = Noticed::at(session, look, directory)?;
                        Ok(Some(FromHook::Place(noticed)))
                    }
                    antigravity_hook::Seen::Tie(subagent) => Ok(Some(FromHook::Tie(subagent))),
                }
            }
        }
    }

    /// Reads the input of a hook that runs a command.
    pub fn heard(self, input: &str) -> Result<Heard, NotAnInput> {
        match self {
            Hooked::ClaudeCode => {
                let label = settings::wanted::label_tool(labelling::SERVER, labelling::LABEL);
                Input::read(input, &label).map(Heard::event)
            }
            Hooked::Antigravity => heard_of_antigravity(input),
            Hooked::Codex => {
                let heard = codex_hook::heard(input).map_err(|_| NotAnInput)?;
                // A value of texts alone is always written.
                let body = |sent: codex_hook::Sent| sent.written().map_err(|_| NotAnInput);
                let (happened, prompt) = match heard.happened {
                    codex_hook::Happened::Prompt(prompt) => (Happened::Prompt, prompt),
                    codex_hook::Happened::SubagentStart { agent } => {
                        (Happened::SubagentStart { agent }, None)
                    }
                    codex_hook::Happened::Place(place) => {
                        let body = body(codex_hook::Sent::Place(place))?;
                        return Ok(Heard::sent(body, None));
                    }
                    codex_hook::Happened::Unread(member) => {
                        let body = body(codex_hook::Sent::Unread(member))?;
                        return Ok(Heard::sent(body, Some(member.name())));
                    }
                    codex_hook::Happened::Other => (Happened::Other, None),
                };
                Ok(Heard::event(Input {
                    session: heard.session,
                    prompt,
                    happened,
                    unused: heard.unused,
                }))
            }
        }
    }

    /// The answer to a hook as it reads it; none when there is nothing to say to it.
    pub fn written(self, answer: &Answer) -> Result<Option<Value>, serde_json::Error> {
        match self {
            Hooked::ClaudeCode => answer.written(),
            Hooked::Codex => {
                let told = match &answer.agent {
                    Some(ToAgent::Tell(On::Prompt, text)) => Some((codex_hook::On::Prompt, text)),
                    Some(ToAgent::Tell(On::SubagentStart, text)) => {
                        Some((codex_hook::On::SubagentStart, text))
                    }
                    // Nothing of a hook of its is asked for after a tool call or at a stop.
                    Some(ToAgent::Tell(On::ToolDone, _) | ToAgent::Hold(_)) | None => None,
                };
                let told = told.map(|(on, text)| codex_hook::told_to_agent(on, text));
                told.map(serde_json::to_value).transpose()
            }
            Hooked::Antigravity => {
                let told = match &answer.agent {
                    // One hook tells both: before the first model call of a go.
                    Some(ToAgent::Tell(On::Prompt | On::SubagentStart, text)) => Some(text),
                    Some(ToAgent::Tell(On::ToolDone, _) | ToAgent::Hold(_)) | None => None,
                };
                let told = told.map(|text| antigravity_hook::told_to_agent(text));
                told.map(serde_json::to_value).transpose()
            }
        }
    }

    /// Whether it takes a context of this length from a hook as it is.
    pub fn takes(self, text: &str) -> bool {
        match self {
            Hooked::ClaudeCode => text.chars().count() <= hook::LIMIT,
            Hooked::Codex => text.len() <= codex_hook::LIMIT,
            Hooked::Antigravity => text.len() <= antigravity_hook::LIMIT,
        }
    }

    /// Whether the user is told when nothing receives what it sends. What `listen` reads of the
    /// records it reads at its next start. What the Antigravity CLI sends is lost as well, but no
    /// way to show the user that alone was checked, and an answer it does not know is dropped whole.
    pub fn tells_user_what_is_lost(self) -> bool {
        match self {
            Hooked::ClaudeCode => true,
            Hooked::Codex | Hooked::Antigravity => false,
        }
    }
}

/// What a hook of the Antigravity CLI says. Before the first model call of a go the agent is asked
/// for a label, beside what `listen` is sent.
fn heard_of_antigravity(input: &str) -> Result<Heard, NotAnInput> {
    use antigravity_hook::{Happened as Of, RunOf, Sent};
    // A value of texts and numbers alone is always written.
    let body = |sent: Sent| sent.written().map_err(|_| NotAnInput);
    Ok(
        match antigravity_hook::heard(input).map_err(|_| NotAnInput)? {
            Of::Call { place, opens, run } => {
                let event = opens.then(|| {
                    let (session, happened) = match run {
                        RunOf::Itself(session) => (session, Happened::Prompt),
                        RunOf::Subagent(key) => {
                            (key.session, Happened::SubagentGo { agent: key.agent })
                        }
                    };
                    // The go is not named, so the label of this one is given with the tool alone.
                    Input {
                        session: Some(session),
                        prompt: None,
                        happened,
                        unused: Vec::new(),
                    }
                });
                let sent = Heard::sent(body(Sent::Place(place))?, None);
                Heard { event, ..sent }
            }
            Of::Tie(tie) => Heard::sent(body(Sent::Tie(tie))?, None),
            Of::Unread(member) => Heard::sent(body(Sent::Unread(member))?, Some(member.name())),
            Of::Other => Heard::default(),
        },
    )
}

/// The purposes of the calls any of them makes around the work.
pub fn around_the_work() -> BTreeSet<Purpose> {
    Agent::ALL
        .into_iter()
        .flat_map(|agent| match agent {
            Agent::ClaudeCode => provider::never_recorded(),
            // Nothing is told of what a call of the others was for.
            Agent::Codex | Agent::Antigravity => BTreeSet::new(),
        })
        .collect()
}

/// Whether this is what one of them says of a subagent whose type it does not name.
pub fn names_no_type(word: &str) -> bool {
    Agent::ALL.into_iter().any(|agent| match agent {
        Agent::ClaudeCode => provider::names_no_type(word),
        Agent::Codex | Agent::Antigravity => false,
    })
}

/// What a hook that runs a command says: what `listen` is sent, and what is answered.
#[derive(Default)]
pub struct Heard {
    /// An event to answer; none when the agent is answered nothing.
    pub event: Option<Input>,
    /// What `listen` is sent first.
    pub sent: Option<ToListen>,
}

/// What `listen` is sent of a hook, at [`Hooked::place_path`].
pub struct ToListen {
    /// The body.
    pub body: Vec<u8>,
    /// The member a hook lacks, of one that could not be read: a word of the code of the adapter,
    /// and nothing of the input. `listen` is sent it to count it.
    pub lacks: Option<&'static str>,
}

impl Heard {
    fn event(input: Input) -> Heard {
        Heard {
            event: Some(input),
            sent: None,
        }
    }

    fn sent(body: Vec<u8>, lacks: Option<&'static str>) -> Heard {
        Heard {
            event: None,
            sent: Some(ToListen { body, lacks }),
        }
    }
}

/// What `listen` takes of a hook.
pub enum FromHook {
    /// A place, to ask the branch of.
    Place(Noticed),
    /// What a tool call ties of a subagent.
    Tie(Box<Subagent>),
}

/// What a request to the MCP server says of its tool call.
pub struct Requested<'a> {
    /// The member of `_meta` the id is in.
    pub member: &'static str,
    /// The id, of whatever type it is.
    pub id: &'a Value,
    /// The prompt or the subagent the tool call is in, when the request says it.
    pub within: Option<Placed>,
    /// How sure a label is that is kept on this id (REQ-49).
    pub strength: Strength,
}

/// What the tool `label` says a label covers for the client of this name to an MCP server; none
/// where it covers what it does for the others.
pub fn covers(mcp_client: &str) -> Option<&'static str> {
    (mcp_client == antigravity_provider::MCP_CLIENT).then_some(antigravity_provider::COVERS)
}

/// The tool call in the `_meta` of a request. A member that is `null` is taken for one that is not
/// there.
pub fn tool_call_in(meta: &Value) -> Option<Requested<'_>> {
    Agent::ALL.into_iter().find_map(|agent| match agent {
        Agent::ClaudeCode => {
            let id = meta.get(provider::TOOL_CALL).filter(|id| !id.is_null())?;
            Some(Requested {
                member: provider::TOOL_CALL,
                id,
                within: None,
                strength: Strength::Record,
            })
        }
        Agent::Codex => Some(Requested {
            member: codex_provider::TOOL_CALL,
            id: codex_provider::tool_call(meta)?,
            within: codex_provider::made_in(meta),
            strength: Strength::Record,
        }),
        // What stands for the tool call is in no document of the client (REQ-49).
        Agent::Antigravity => Some(Requested {
            member: antigravity_provider::TOOL_CALL,
            id: antigravity_provider::tool_call(meta)?,
            within: antigravity_provider::made_in(meta),
            strength: Strength::Estimate,
        }),
    })
}

// ---- where the records are ------------------------------------------------

/// The records of one agent on this machine.
#[derive(Clone, Debug)]
pub enum Kept {
    /// Those of Claude Code, below its directory.
    ClaudeCode(PathBuf),
    /// Those of Codex, with what was read of whose they are.
    Codex(Box<files::Files>),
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

impl Looked {
    fn of_claude_code(looked: record::places::Looked) -> Looked {
        let found = looked.found.into_iter().map(|record| Record {
            session: record.session,
            agent: record.agent,
            follow: Follow::Run(RestsOn {
                number: record.beside.number(),
                is_read_by: record.beside.is_what_lines_are_read_by(),
            }),
            size: record.size,
            modified: record.modified,
            path: record.path,
        });
        Looked {
            found: found.collect(),
            refused: looked.refused,
            unusable: looked.unusable,
            // The name of a record of Claude Code says whose it is.
            without_owner: BTreeSet::new(),
        }
    }

    fn of_codex(looked: files::Looked) -> Looked {
        let found = looked.found.into_iter().map(|record| Record {
            session: record.session,
            agent: record.agent,
            follow: Follow::File(record.name),
            size: record.size,
            modified: record.modified,
            path: record.path,
        });
        Looked {
            found: found.collect(),
            refused: looked.refused,
            unusable: looked.unusable,
            without_owner: looked.without_owner,
        }
    }
}

impl Kept {
    /// Whose they are.
    pub fn agent(&self) -> Recorded {
        match self {
            Kept::ClaudeCode(_) => Recorded::ClaudeCode,
            Kept::Codex(_) => Recorded::Codex,
        }
    }

    /// Whether it is of an agent that is heard by its records alone, and that has its directory here.
    /// Nothing of such an agent makes the ledger, so `listen` does.
    pub fn is_heard_by_records_alone(&self) -> bool {
        match self {
            Kept::ClaudeCode(_) => false,
            Kept::Codex(files) => files.is_there(),
        }
    }

    /// Those of a session and of its subagents.
    pub fn of(&mut self, session: &SessionId) -> Looked {
        match self {
            Kept::ClaudeCode(directory) => {
                Looked::of_claude_code(record::places::of(directory, session))
            }
            Kept::Codex(files) => Looked::of_codex(files.of(session)),
        }
    }

    /// Those of every session.
    pub fn all(&mut self) -> Looked {
        match self {
            Kept::ClaudeCode(directory) => Looked::of_claude_code(record::places::all(directory)),
            Kept::Codex(files) => Looked::of_codex(files.all()),
        }
    }
}

/// The files of records that a path names, of whichever agent each is: its first line says that.
pub fn record_files(path: &Path) -> Result<Listed, SourceError> {
    record::list(path)
}

// ---- what a record tells --------------------------------------------------

/// The lines of one record, as they are read.
pub enum Reading {
    /// Of one of Claude Code.
    ClaudeCode(Box<record::Reading>),
    /// Of one of Codex.
    Codex(Box<codex_record::Reading>),
}

impl Reading {
    /// Reads the next line, without its line break, at `at`. `before` holds what could not be read
    /// before.
    pub fn line(&mut self, line: &[u8], at: Moment, repos: &Repos, before: &UnreadBefore) {
        match self {
            Reading::ClaudeCode(reading) => reading.line(line, at, repos, before),
            Reading::Codex(reading) => {
                let site = |directory: &str, unused: &mut u64| site_of(directory, repos, unused);
                let with = codex_record::With {
                    at,
                    site: &site,
                    time: |text| time::parse_time(text).ok(),
                };
                reading.line(line, &with);
            }
        }
    }

    /// All the lines so far tell.
    pub fn told(&self) -> Read {
        match self {
            Reading::ClaudeCode(reading) => Read::of_claude_code(reading.told()),
            Reading::Codex(reading) => Read::of_codex(reading.told()),
        }
    }
}

/// The names of the worktree and of the repository a directory is in. A name of a worktree that is
/// no word is left out, and counted in `unused`.
fn site_of(directory: &str, repos: &Repos, unused: &mut u64) -> Site {
    let worktree = record::worktree_in(directory).and_then(|(name, _)| {
        let made = WorktreeName::new(name);
        if made.is_err() {
            *unused = unused.saturating_add(1);
        }
        made.ok()
    });
    Site {
        branch: None,
        worktree,
        repo: record::repo_of(directory, repos).cloned(),
    }
}

/// What one record told.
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
    /// What a record of Codex holds beside this; none of a record of another agent.
    pub beyond: Option<Beyond>,
}

/// What is counted of records of Codex alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Beyond {
    /// Records that hold responses of an earlier version, which have no id and are no call.
    pub older_version: u64,
    /// Items of a kind that is not known.
    pub items_passed_over: u64,
    /// Values that could not be used.
    pub values_unused: u64,
    /// Files named as records whose first line does not say whose they are, which are not read.
    pub without_owner: u64,
}

impl Beyond {
    fn add(&mut self, other: Beyond) {
        let Beyond {
            older_version,
            items_passed_over,
            values_unused,
            without_owner,
        } = other;
        self.older_version += older_version;
        self.items_passed_over += items_passed_over;
        self.values_unused += values_unused;
        self.without_owner += without_owner;
    }
}

impl Read {
    /// Of a file that is named as a record and whose first line does not say whose it is.
    pub fn without_owner() -> Read {
        Read {
            beyond: Some(Beyond {
                without_owner: 1,
                ..Beyond::default()
            }),
            ..Read::default()
        }
    }

    fn of_claude_code(read: record::Read) -> Read {
        let record::Read {
            told,
            unread_at,
            unfinished,
            gone,
            without_id,
            error_responses,
            blocks_passed_over,
            unused,
            unopened,
        } = read;
        Read {
            told,
            unread_at,
            unfinished,
            gone,
            without_id,
            error_responses,
            blocks_passed_over,
            unused,
            unopened,
            beyond: None,
        }
    }

    fn of_codex(read: codex_record::Read) -> Read {
        let unread_at = read.unread_at.into_iter();
        Read {
            told: read.told,
            unread_at: unread_at
                .map(|(line, why)| UnreadAt { line, why })
                .collect(),
            beyond: Some(Beyond {
                older_version: u64::from(read.of_older_version),
                items_passed_over: read.items_passed_over,
                values_unused: read.unused,
                without_owner: 0,
            }),
            unused: Unused {
                sites: read.unused_sites,
                ..Unused::default()
            },
            ..Read::default()
        }
    }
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
    /// As [`Read::beyond`]; none while no record of Codex is counted.
    pub beyond: Option<Beyond>,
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
            beyond: read.beyond,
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
            beyond,
        } = *other;
        self.unread += unread;
        self.unfinished += unfinished;
        self.without_id += without_id;
        self.error_responses += error_responses;
        self.blocks_passed_over += blocks_passed_over;
        self.unused.add(unused);
        if let Some(beyond) = beyond {
            self.beyond.get_or_insert_default().add(beyond);
        }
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

    /// What is said of the records of Codex alone, each count after what it is of; nothing while no
    /// record of Codex is counted.
    pub fn of_codex_alone(&self) -> impl Iterator<Item = (&'static str, u64)> {
        let lines = self.beyond.map(|beyond| {
            [
                (
                    "records with responses of an earlier version of Codex, which have no id",
                    beyond.older_version,
                ),
                (
                    "items of records of a kind that is not known, passed over",
                    beyond.items_passed_over,
                ),
                (
                    "values of records of Codex that could not be used",
                    beyond.values_unused,
                ),
                (
                    "records of Codex whose first line does not say whose they are, not read",
                    beyond.without_owner,
                ),
            ]
        });
        lines.into_iter().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The member of Claude Code is looked at first.
    #[test]
    fn a_request_that_has_the_members_of_both_agents_is_taken_for_one_of_claude_code() {
        let meta = serde_json::json!({
            provider::TOOL_CALL: "one",
            codex_provider::TOOL_CALL: "two",
            codex_provider::TURN_METADATA: {},
        });
        let found = tool_call_in(&meta).expect("a tool call");
        assert_eq!((found.member, found.within), (provider::TOOL_CALL, None));
    }

    #[test]
    fn a_resource_is_of_another_agent_only_when_it_names_that_service_once() {
        let named = |value: &str| serde_json::json!({ "key": "service.name", "value": { "stringValue": value } });
        let other = antigravity_provider::SERVICE;
        for (attributes, whose) in [
            (vec![], Agent::ClaudeCode),
            (vec![named("some-service")], Agent::ClaudeCode),
            (vec![named(other)], Agent::Antigravity),
            (vec![named(other), named(other)], Agent::ClaudeCode),
        ] {
            let body = serde_json::json!({ "resourceLogs": [
                { "resource": { "attributes": attributes }, "scopeLogs": [] },
            ] });
            let parts = decode_logs(body.to_string().as_bytes(), Moment::at(1));
            let of: Vec<Agent> = parts.iter().map(|(agent, _)| *agent).collect();
            assert_eq!(of, [whose], "{body}");
        }
    }

    /// A newer program can keep the calls of a client this one does not know.
    #[test]
    fn a_client_that_is_none_of_the_agents_is_written_as_it_is_named() {
        let name = ClientName::new("another-client").expect("a word");
        let client = Client {
            name: name.clone(),
            provider: None,
        };
        assert_eq!(agent_of(Some(&client)), None);
        assert_eq!(client_name(Some(&name)), "another-client");
        assert_eq!(provider_of(Some(&client)), None);
        assert_eq!(agent_of(None), Some(Agent::ClaudeCode));
        assert_eq!(client_name(None), Agent::ClaudeCode.name());
    }
}
