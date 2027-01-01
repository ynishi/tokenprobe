//! What is known of Claude Code and is asked by more than one part, within this adapter or through
//! the list of the agents.

use std::collections::BTreeSet;

use serde_json::Value;
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::words::Purpose;

use crate::adapters::shared::request::Requested;

/// The provider of its calls, as the GenAI conventions name it.
pub const PROVIDER: &str = "anthropic";

/// The name its rows are written with. Its calls are kept with no client.
pub const CLIENT: &str = "claude_code";

/// The member of `_meta` Claude Code puts the id of the tool call in.
pub const TOOL_CALL: &str = "claudecode/toolUseId";

/// What a request of Claude Code says of its tool call; none of one that has no such member, a
/// `null` taken for none. The id is the one its records have.
pub fn requested(meta: &Value) -> Option<Requested<'_>> {
    Some(Requested {
        member: TOOL_CALL,
        id: meta.get(TOOL_CALL).filter(|id| !id.is_null())?,
        within: None,
        known_by: KnownBy::SameId,
    })
}

/// What the events say of the type of every subagent they do not name.
const NO_NAME: &str = "custom";

/// Whether this is what Claude Code says of a subagent whose type it does not name.
pub fn names_no_type(word: &str) -> bool {
    word == NO_NAME
}

/// The purposes of the calls Claude Code does not write in its session records, as measured with it.
/// A purpose not listed is taken for one it writes, so that a new one is seen as missing.
const NOT_IN_RECORDS: [&str; 3] = ["generate_session_title", "agent_summary", "compact"];

/// Whether Claude Code writes no record of the calls for this purpose.
pub fn is_never_recorded(purpose: &Purpose) -> bool {
    NOT_IN_RECORDS.contains(&purpose.as_str())
}

/// The purposes of the calls it writes no record of: those it makes around the work, whose accounts
/// an agent is not offered.
pub fn never_recorded() -> BTreeSet<Purpose> {
    // Each is a word, which a test asks.
    NOT_IN_RECORDS
        .iter()
        .filter_map(|purpose| Purpose::new(purpose).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_purpose_with_no_record_is_a_word() {
        let all = never_recorded();
        assert_eq!(all.len(), NOT_IN_RECORDS.len());
        assert!(all.iter().all(is_never_recorded));
        assert!(!is_never_recorded(
            &Purpose::new("repl_main_thread").expect("a word")
        ));
    }
}
