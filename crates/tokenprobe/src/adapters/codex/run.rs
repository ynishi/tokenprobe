//! Which run a thread of Codex is: the session itself, or a subagent. Every source that names a
//! session and a thread asks here.

use tokenprobe_core::domain::words::{AgentId, NotAWord, SessionId};

/// The run of a thread of a session. None: the session itself.
pub(super) fn run_of(session: &SessionId, thread: &str) -> Result<Option<AgentId>, NotAWord> {
    if thread == session.as_str() {
        Ok(None)
    } else {
        AgentId::new(thread).map(Some)
    }
}
