//! What is known of Codex and is asked through the list of the agents.

use serde_json::Value;
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::offer::{Lack, Offer, Offers};
use tokenprobe_core::domain::words::{PromptId, SessionId};

use super::run::run_of;
use crate::adapters::shared::request::Requested;

/// The name its calls and its tool calls are kept and written with.
pub const CLIENT: &str = "codex";

/// What Codex offers of the things a row can tell. `NotTold` and `NoId` are what was checked with
/// the client (ADR-185); `NotRead` says nothing of whether it tells one.
pub const OFFERS: Offers = Offers {
    model: Offer::Offered,
    at: Offer::Offered,
    purpose: Offer::Not(Lack::NotRead),
    reported_cost: Offer::Not(Lack::NotTold),
    cache_lifetime: Offer::Not(Lack::NotRead),
    skill: Offer::Not(Lack::NotRead),
    skill_loader: Offer::Not(Lack::NotRead),
    branch: Offer::Offered,
    worktree: Offer::Offered,
    repo: Offer::Offered,
    prompt: Offer::Offered,
    prompt_of_subagent: Offer::Offered,
    agent_name: Offer::Offered,
    started_by: Offer::Offered,
    later_instruction: Offer::Offered,
    continued: Offer::Not(Lack::NotRead),
    tool: Offer::Offered,
    asked_by: Offer::Not(Lack::NoId),
    worked_on: Offer::Offered,
    made: Offer::Not(Lack::NotRead),
    made_how: Offer::Not(Lack::NotRead),
};

/// The member of `_meta` Codex puts the id of the tool call in: that of the item in its record.
pub const TOOL_CALL: &str = "callId";

/// The member of `_meta` that names the session, the thread and the turn of a request. A request
/// that lacks it is not one of Codex.
pub const TURN_METADATA: &str = "x-codex-turn-metadata";

/// What a request of Codex says of its tool call; none of another client. The id is the one its
/// records have.
pub fn requested(meta: &Value) -> Option<Requested<'_>> {
    Some(Requested {
        member: TOOL_CALL,
        id: tool_call(meta)?,
        within: made_in(meta),
        known_by: KnownBy::SameId,
    })
}

/// The id of the tool call in the `_meta` of a request of Codex, of whatever type it is.
pub fn tool_call(meta: &Value) -> Option<&Value> {
    meta.get(TURN_METADATA).filter(|said| said.is_object())?;
    meta.get(TOOL_CALL).filter(|id| !id.is_null())
}

/// What the tool call of a request was made in: the prompt, when the session itself made it, the
/// subagent, when one did. None where one of the three ids is not there or cannot be used.
pub fn made_in(meta: &Value) -> Option<Placed> {
    let said = meta.get(TURN_METADATA)?;
    let text = |member: &str| said.get(member).and_then(Value::as_str);
    let session = SessionId::new(text("session_id")?).ok()?;
    let turn = text("turn_id")?;
    match run_of(&session, text("thread_id")?).ok()? {
        Some(agent) => Some(Placed::InAgent(agent)),
        None => PromptId::new(turn).ok().map(Placed::InPrompt),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokenprobe_core::domain::words::AgentId;

    use super::*;

    fn meta(thread: &str) -> Value {
        json!({
            "callId": "call-1",
            "x-codex-turn-metadata": {
                "session_id": "s1", "thread_id": thread, "turn_id": "t1",
            },
        })
    }

    #[test]
    fn a_request_says_the_prompt_of_the_session_or_the_subagent() {
        let prompt = PromptId::new("t1").expect("a word");
        assert_eq!(made_in(&meta("s1")), Some(Placed::InPrompt(prompt)));
        let agent = AgentId::new("a1").expect("a word");
        assert_eq!(made_in(&meta("a1")), Some(Placed::InAgent(agent)));
        assert_eq!(tool_call(&meta("s1")), Some(&json!("call-1")));
    }

    #[test]
    fn an_id_that_is_missing_leaves_the_place_untold_and_without_the_member_it_is_not_codex() {
        for member in ["session_id", "thread_id", "turn_id"] {
            let mut meta = meta("s1");
            meta[TURN_METADATA]
                .as_object_mut()
                .expect("an object")
                .remove(member);
            assert_eq!(made_in(&meta), None, "{member}");
            assert!(tool_call(&meta).is_some(), "{member}");
        }
        assert_eq!(tool_call(&json!({ "callId": "call-1" })), None);
    }
}
