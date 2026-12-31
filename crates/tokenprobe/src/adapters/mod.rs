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
//!
//! All of them are in the one program, whichever a user has: there is no feature to choose. A module
//! here names the core and nothing else of this crate, so one agent is added beside another and
//! changes none; a test sees to it.
//!
//! This module is no adapter: it is the list of them. What is outside of the adapters asks an
//! [`Agent`] for its events, its hooks of a place and its words, and does not name the module for
//! them. Which agent is meant is said here alone:
//!
//! - whose a delivery of the log export is: [`Agent::of_logs`];
//! - whose the calls of the ledger are: [`Agent::of_calls`];
//! - what does not know which agent it serves asks all of them: [`around_the_work`],
//!   [`names_no_type`] and [`tool_call_in`].
//!
//! # Adding an agent
//!
//! It gets a module here and a line in the list of [`Agent`]. The build then stops at every `match`
//! on an agent, and at [`Agent::of_logs`] and [`Agent::of_calls`], whose answers hold while there is
//! one agent alone. It does not stop at what names a module by itself: the reader of the session
//! records, the import, the setup, the command `hook`, and what takes the text of a time, the names of
//! the repositories or those of the MCP server and its tool. These have to be looked for; the test of
//! the borders lists them.

use std::collections::BTreeSet;

use serde_json::Value;
use tokenprobe_core::domain::words::{Moment, Purpose};

use self::claude_code::{event, provider, stand};

pub mod claude_code;

pub use claude_code::event::Decoded;
pub use claude_code::facts::Unused;
pub use claude_code::hook::NotAnInput;
pub use claude_code::stand::Noticed;

/// Declares the agents from one list, so that [`Agent::ALL`] cannot lack one.
macro_rules! agents {
    ($($(#[$doc:meta])* $agent:ident,)+) => {
        /// An agent whose work is labelled.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Agent {
            $($(#[$doc])* $agent,)+
        }

        impl Agent {
            /// Every one.
            pub const ALL: [Agent; [$(Agent::$agent),+].len()] = [$(Agent::$agent),+];
        }
    };
}

agents! {
    /// Claude Code.
    ClaudeCode,
}

impl Agent {
    /// Whose events come to the path of the log export.
    pub fn of_logs() -> Agent {
        // Holds for a list of one alone: with another, what was received has to say whose it is.
        let [only] = Agent::ALL;
        only
    }

    /// Whose the calls of the ledger are.
    pub fn of_calls() -> Agent {
        // Holds for a list of one alone: with another, the ledger has to say whose a call is.
        let [only] = Agent::ALL;
        only
    }

    /// Reads one body of its log export, received at `at`.
    pub fn decode(self, body: &[u8], at: Moment) -> Decoded {
        match self {
            Agent::ClaudeCode => event::decode(body, at),
        }
    }

    /// The path its hooks of a place are sent to.
    pub fn place_path(self) -> &'static str {
        match self {
            Agent::ClaudeCode => stand::PATH,
        }
    }

    /// Reads the input of a hook of a place. `None`: a hook that tells of no place.
    pub fn notice(self, body: &[u8]) -> Result<Option<Noticed>, NotAnInput> {
        match self {
            Agent::ClaudeCode => stand::read(body),
        }
    }

    /// The provider of its calls, as the GenAI conventions name it.
    pub fn provider(self) -> &'static str {
        match self {
            Agent::ClaudeCode => provider::PROVIDER,
        }
    }

    /// Whether it writes no record of the calls for this purpose.
    pub fn never_records(self, purpose: &Purpose) -> bool {
        match self {
            Agent::ClaudeCode => provider::is_never_recorded(purpose),
        }
    }
}

/// The purposes of the calls any of them makes around the work.
pub fn around_the_work() -> BTreeSet<Purpose> {
    Agent::ALL
        .into_iter()
        .flat_map(|agent| match agent {
            Agent::ClaudeCode => provider::never_recorded(),
        })
        .collect()
}

/// Whether this is what one of them says of a subagent whose type it does not name.
pub fn names_no_type(word: &str) -> bool {
    Agent::ALL.into_iter().any(|agent| match agent {
        Agent::ClaudeCode => provider::names_no_type(word),
    })
}

/// The id of the tool call in the `_meta` of a request, of whatever type it is, with the member it
/// is in. A member that is `null` is taken for one that is not there.
pub fn tool_call_in(meta: &Value) -> Option<(&'static str, &Value)> {
    Agent::ALL.into_iter().find_map(|agent| {
        let member = match agent {
            Agent::ClaudeCode => provider::TOOL_CALL,
        };
        let id = meta.get(member).filter(|id| !id.is_null())?;
        Some((member, id))
    })
}
