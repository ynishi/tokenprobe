//! Which run a conversation of the Antigravity CLI is: the session itself, or a subagent. Every
//! source that names the conversation of a run and that of all of it asks here.

use tokenprobe_core::domain::words::{AgentId, AgentKey, SessionId};

/// The run of a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOf {
    /// The session itself.
    Itself(SessionId),
    /// A subagent of it.
    Subagent(AgentKey),
}

/// Why a run cannot be said: this conversation is not there or cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untold {
    /// That of the run.
    Own,
    /// That all of it belongs to.
    Root,
}

/// The run of the conversation `own` of the session `root`. Where one of the two is not told, it is
/// taken for neither the session itself nor a subagent.
pub(super) fn run_of(own: Option<&str>, root: Option<&str>) -> Result<RunOf, Untold> {
    let own = own.ok_or(Untold::Own)?;
    let agent = AgentId::new(own).map_err(|_| Untold::Own)?;
    let root = root.ok_or(Untold::Root)?;
    let session = SessionId::new(root).map_err(|_| Untold::Root)?;
    if agent.as_str() == session.as_str() {
        Ok(RunOf::Itself(session))
    } else {
        Ok(RunOf::Subagent(AgentKey { session, agent }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_conversations_that_are_one_are_the_session_and_two_that_differ_a_subagent() {
        let session = SessionId::new("root").expect("a word");
        let agent = AgentId::new("child").expect("a word");
        assert_eq!(
            run_of(Some("root"), Some("root")),
            Ok(RunOf::Itself(session.clone()))
        );
        assert_eq!(
            run_of(Some("child"), Some("root")),
            Ok(RunOf::Subagent(AgentKey { session, agent }))
        );
        for (own, root, why) in [
            (None, Some("root"), Untold::Own),
            (Some(""), Some("root"), Untold::Own),
            (Some("child"), None, Untold::Root),
            (Some("child"), Some(""), Untold::Root),
        ] {
            assert_eq!(run_of(own, root), Err(why), "{own:?} {root:?}");
        }
    }
}
