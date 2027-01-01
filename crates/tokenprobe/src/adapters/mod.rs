//! What tokenprobe knows of the agents it labels the work of. Each has a module of its own, which is
//! the one place that knows its words: what it writes and sends becomes values of the core there, or
//! those the adapters share ([`shared`]), and what is told it is put into its form.
//!
//! ```text
//! the records, the events, the hooks of an agent ─> its module ─> values of the core, and of `shared`
//!
//! the rest of the program ─> Agent ─> the module of that agent
//! ```
//!
//! | module | holds |
//! |---|---|
//! | [`claude_code`] | Claude Code |
//! | [`codex`] | Codex |
//! | [`antigravity`] | the Antigravity CLI |
//! | [`shared`] | the values every adapter makes or takes; it is of none of them |
//!
//! All of them are in the one program, whichever a user has: there is no feature to choose. A module
//! here names the core and itself and nothing else of this crate, so one agent is added beside
//! another and changes none; a test sees to it. The two exceptions name no agent, and an adapter may
//! name them: `shared`, and `wire`, which reads the forms that more than one of them reads, JSON and
//! the log export.
//!
//! This module is no adapter: it is the list of them. What is outside of the adapters asks an
//! [`Agent`] for its words, and what it is [`Recorded`] or [`Hooked`] as for its session records and
//! its hooks, and does not name the module for them. Each adapter makes the values of `shared`
//! itself, and this module only asks the right one. Which agent is meant is said here alone:
//!
//! - whose a hook is: the command `hook` is told it (`--for`, by [`Agent::typed`]), and `listen` knows
//!   it by the path ([`Hooked::place_path`]);
//! - whose a part of a delivery of the log export is: [`decode_logs`], which reads it and tells it
//!   by the service its resource names;
//! - whose a call of the ledger is: [`agent_of`], by the client kept with it ([`Agent::client`]);
//! - what each offers of the things a row can tell: [`Agent::offers`], which [`Known`] gives the
//!   core;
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
//! on an agent, and its module does not build until it says of every thing whether it offers it.
//! An agent whose sessions `import` and `listen` read is one of [`Recorded`], which
//! says where its records are ([`Kept`]) and what a line means ([`Reading`]): its module has the
//! `files`, or the places, that make [`shared::found::Looked`], and a `Reading` whose `line` takes
//! each line and whose `told` gives [`shared::read::Read`]. One that has hooks is one of [`Hooked`]:
//! the module of its hooks has `heard`, which gives [`shared::hook::Heard`], `notice`, which gives
//! [`shared::hook::FromHook`], and `written`, which puts a [`shared::hook::Answer`] into its form.
//!
//! The build does not stop at these, which have to be told of the new one: [`agent_of`],
//! [`decode_logs`] and [`Recorded::of_first_line`], which tell the agents apart;
//! [`Recorded::is_without_owner`] and [`without_owner`], which ask one agent alone;
//! [`record_files`], which passes over what one agent alone leaves among its records; and
//! [`covers`], which says more to the client of one agent alone. Nor does it stop at what names a
//! module by itself: the setup. The test of the borders lists these.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tokenprobe_core::domain::call::Client;
use tokenprobe_core::domain::offer::{Offering, Offers};
use tokenprobe_core::domain::words::{ClientName, Moment, NotAWord, Purpose, SessionId};
use tokenprobe_core::ports::Agents;

use self::antigravity::{
    event as antigravity_event, hook as antigravity_hook, provider as antigravity_provider,
};
use self::claude_code::{event, hook, provider, record, settings, stand};
use self::codex::{files, hook as codex_hook, provider as codex_provider, record as codex_record};
use self::shared::found::Looked;
use self::shared::hook::{Answer, FromHook, Heard, NotAnInput};
use self::shared::read::{Counted, Decoded, Listed, Read, SourceError};
use self::shared::repos::Repos;
use self::shared::request::Requested;
use self::shared::unread::UnreadBefore;
use crate::labelling;

pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod shared;
mod wire;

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
        parts.push((
            Agent::Antigravity,
            antigravity_event::decode(of_antigravity, at),
        ));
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
    Agent::ALL
        .into_iter()
        .find(|agent| agent.client().is_ok_and(|own| own.as_ref() == client))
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

    /// The client its calls are kept with: here alone is that said. Those of Claude Code are told
    /// with none.
    pub fn client(self) -> Result<Option<ClientName>, NotAWord> {
        match self {
            Agent::ClaudeCode => Ok(None),
            Agent::Codex | Agent::Antigravity => ClientName::new(self.name()).map(Some),
        }
    }

    /// What it offers of the things a row can tell.
    pub fn offers(self) -> Offers {
        match self {
            Agent::ClaudeCode => provider::OFFERS,
            Agent::Codex => codex_provider::OFFERS,
            Agent::Antigravity => antigravity_provider::OFFERS,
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

/// What each agent offers, as the core asks it.
pub struct Known;

impl Agents for Known {
    fn offering(&self) -> Offering {
        // The name of each is a word, which a test asks.
        let each = Agent::ALL
            .into_iter()
            .filter_map(|agent| Some((agent.client().ok()?, agent.offers())));
        Offering::new(each.collect())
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

/// What is counted of this many files that are named as records and whose first line does not say
/// whose they are ([`Recorded::is_without_owner`]), in the words of the agent that names the owner
/// there.
pub fn without_owner(count: u64) -> Counted {
    codex_record::without_owner(count)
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
            Hooked::ClaudeCode => hook::notice(body),
            Hooked::Codex => codex_hook::notice(body),
            Hooked::Antigravity => antigravity_hook::notice(body),
        }
    }

    /// Reads the input of a hook that runs a command.
    pub fn heard(self, input: &str) -> Result<Heard, NotAnInput> {
        match self {
            Hooked::ClaudeCode => {
                let label = settings::wanted::label_tool(labelling::SERVER, labelling::LABEL);
                hook::heard(input, &label)
            }
            Hooked::Codex => codex_hook::heard(input),
            Hooked::Antigravity => antigravity_hook::heard(input),
        }
    }

    /// The answer to a hook as it reads it; none when there is nothing to say to it.
    pub fn written(self, answer: &Answer) -> Result<Option<Value>, serde_json::Error> {
        match self {
            Hooked::ClaudeCode => hook::written(answer),
            Hooked::Codex => codex_hook::written(answer),
            Hooked::Antigravity => antigravity_hook::written(answer),
        }
    }

    /// The variable that says whether a person is there, and what it holds when one is; none for an
    /// agent that does not say, whose stop is not answered.
    pub fn attended(self) -> Option<(&'static str, &'static str)> {
        match self {
            Hooked::ClaudeCode => Some(hook::ATTENDED),
            Hooked::Codex | Hooked::Antigravity => None,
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

/// What the tool `label` says a label covers for the client of this name to an MCP server; none
/// where it covers what it does for the others.
pub fn covers(mcp_client: &str) -> Option<&'static str> {
    (mcp_client == antigravity_provider::MCP_CLIENT).then_some(antigravity_provider::COVERS)
}

/// The tool call in the `_meta` of a request. A member that is `null` is taken for one that is not
/// there.
pub fn tool_call_in(meta: &Value) -> Option<Requested<'_>> {
    Agent::ALL.into_iter().find_map(|agent| match agent {
        Agent::ClaudeCode => provider::requested(meta),
        Agent::Codex => codex_provider::requested(meta),
        Agent::Antigravity => antigravity_provider::requested(meta),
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
            Kept::ClaudeCode(directory) => record::places::of(directory, session),
            Kept::Codex(files) => files.of(session),
        }
    }

    /// Those of every session.
    pub fn all(&mut self) -> Looked {
        match self {
            Kept::ClaudeCode(directory) => record::places::all(directory),
            Kept::Codex(files) => files.all(),
        }
    }
}

/// The files of records that a path names, of whichever agent each is: its first line says that.
pub fn record_files(path: &Path) -> Result<Listed, SourceError> {
    // The notes Claude Code keeps of a workflow stand among its records and are none.
    shared::read::list(path, record::is_journal)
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
            Reading::Codex(reading) => reading.line(line, at, repos, before),
        }
    }

    /// All the lines so far tell.
    pub fn told(&self) -> Read {
        match self {
            Reading::ClaudeCode(reading) => reading.told(),
            Reading::Codex(reading) => reading.told(),
        }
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

    #[test]
    fn what_each_agent_offers_is_found_by_the_client_its_calls_are_kept_with() {
        let offering = Known.offering();
        for agent in Agent::ALL {
            let client = agent.client().expect("a word");
            assert_eq!(
                offering.of(client.as_ref()),
                Some(&agent.offers()),
                "{agent:?}"
            );
            assert_eq!(agent_named(client.as_ref()), Some(agent));
        }
    }

    #[test]
    fn claude_code_alone_says_whether_a_person_is_there() {
        for agent in Agent::ALL.into_iter().filter_map(Agent::hooked) {
            let says = agent.attended().is_some();
            assert_eq!(says, agent == Hooked::ClaudeCode, "{agent:?}");
        }
    }
}
