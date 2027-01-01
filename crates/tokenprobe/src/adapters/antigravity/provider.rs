//! What is known of the Antigravity CLI and is asked through the list of the agents.

use serde_json::Value;
use tokenprobe_core::domain::evidence::KnownBy;
use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::offer::{Lack, Offer, Offers};

use super::run::{RunOf, run_of};
use crate::adapters::shared::request::Requested;

/// The name its calls and its tool calls are kept and written with.
pub const CLIENT: &str = "antigravity";

/// What the resource of its events names as the service.
pub const SERVICE: &str = "antigravity";

/// The name it gives itself to an MCP server.
pub const MCP_CLIENT: &str = "antigravity-client";

/// What the Antigravity CLI offers of the things a row can tell. `NotTold` and `NoId` are what was
/// checked with the client (ADR-187, ADR-188); `NotRead` says nothing of whether it tells one.
pub const OFFERS: Offers = Offers {
    model: Offer::Offered,
    at: Offer::Offered,
    purpose: Offer::Not(Lack::NotTold),
    reported_cost: Offer::Not(Lack::NotRead),
    cache_lifetime: Offer::Not(Lack::NotRead),
    skill: Offer::Not(Lack::NotRead),
    skill_loader: Offer::Not(Lack::NotRead),
    branch: Offer::Offered,
    worktree: Offer::Offered,
    repo: Offer::Offered,
    prompt: Offer::Offered,
    prompt_of_subagent: Offer::Not(Lack::NotTold),
    agent_name: Offer::Not(Lack::NotRead),
    started_by: Offer::Offered,
    later_instruction: Offer::Not(Lack::NoId),
    continued: Offer::Not(Lack::NotTold),
    tool: Offer::Offered,
    asked_by: Offer::Not(Lack::NoId),
    worked_on: Offer::Not(Lack::NotRead),
    made: Offer::Not(Lack::NotRead),
    made_how: Offer::Not(Lack::NotRead),
};

/// The member of `_meta` that stands for the tool call. It is a member of the protocol that other
/// clients send too, so it is read only where a member of this one is there.
pub const TOOL_CALL: &str = "progressToken";

/// The member of `_meta` that names the conversation of the run that asks.
const CONVERSATION: &str = "antigravity.google/conversation_id";

/// The member of `_meta` that names the conversation all of it belongs to.
const ROOT: &str = "antigravity.google/root_conversation_id";

/// What the tool `label` says a label of this client covers.
pub const COVERS: &str = "Say what the work you are doing is for, when you start it. It covers \
                          what you do until you end your turn: call it again when you go on after \
                          a subagent reported back. Where the hooks of tokenprobe are set, it \
                          covers what the subagents you start do first; when you send one a further \
                          message, name its id in `agent`, or it calls it for itself. Where they \
                          are not, each calls it for itself, or you name its id in `agent`. Called \
                          by a subagent, it covers all that subagent does.";

/// What a request of this client says of its tool call; none of another client. What stands for the
/// tool call is in no document of the client: it is compared with what the trajectory and the step
/// of an event are put together to.
pub fn requested(meta: &Value) -> Option<Requested<'_>> {
    Some(Requested {
        member: TOOL_CALL,
        id: tool_call(meta)?,
        within: made_in(meta),
        known_by: KnownBy::PutTogether,
    })
}

/// What stands for the tool call in the `_meta` of a request of this client, of whatever type it is.
pub fn tool_call(meta: &Value) -> Option<&Value> {
    meta.get(CONVERSATION).filter(|said| !said.is_null())?;
    meta.get(TOOL_CALL).filter(|token| !token.is_null())
}

/// The subagent a request is made in, when it is made in one. The session itself is not placed: its
/// request does not name the go it is in. None too where one of the two conversations is not there
/// or cannot be used.
pub fn made_in(meta: &Value) -> Option<Placed> {
    let text = |member: &str| meta.get(member).and_then(Value::as_str);
    match run_of(text(CONVERSATION), text(ROOT)) {
        Ok(RunOf::Subagent(key)) => Some(Placed::InAgent(key.agent)),
        Ok(RunOf::Itself(_)) | Err(_) => None,
    }
}

/// The provider as the GenAI conventions name it. One that is not known is as it was received.
pub fn convention(received: &str) -> &str {
    match received {
        "API_PROVIDER_GOOGLE_GEMINI" => "gcp.gemini",
        // The name of where it was called, as a model of another maker on Bedrock is named for
        // Bedrock.
        "API_PROVIDER_ANTHROPIC_VERTEX" => "gcp.vertex_ai",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokenprobe_core::domain::words::AgentId;

    use super::*;

    fn meta(own: &str, root: &str) -> Value {
        json!({ CONVERSATION: own, ROOT: root, TOOL_CALL: "strand-1:3" })
    }

    #[test]
    fn a_request_says_the_subagent_it_is_in_and_not_where_the_session_made_it() {
        let agent = AgentId::new("child").expect("a word");
        assert_eq!(
            made_in(&meta("child", "root")),
            Some(Placed::InAgent(agent))
        );
        assert_eq!(made_in(&meta("root", "root")), None);
        assert_eq!(made_in(&json!({ CONVERSATION: "child" })), None);
        assert_eq!(tool_call(&meta("root", "root")), Some(&json!("strand-1:3")));
    }

    /// The hook and the request tell the same two conversations apart by one rule.
    #[test]
    fn a_request_and_a_hook_say_one_run_of_the_same_two_conversations() {
        use crate::adapters::antigravity::hook::{Happened, said};
        for (own, root) in [("child", "root"), ("root", "root"), ("child", "")] {
            let input = json!({
                "hookEventName": "PreInvocation",
                "conversationId": own,
                "rootConversationId": root,
                "invocationNum": 0,
                "initialNumSteps": 0,
                "cwd": "/srv/demo",
            });
            let of_hook = match said(&input.to_string()).expect("an input") {
                Happened::Call {
                    run: RunOf::Subagent(key),
                    ..
                } => Some(Placed::InAgent(key.agent)),
                Happened::Call {
                    run: RunOf::Itself(_),
                    ..
                }
                | Happened::Unread(_) => None,
                other => panic!("{other:?}"),
            };
            assert_eq!(made_in(&meta(own, root)), of_hook, "{own} {root}");
        }
    }

    #[test]
    fn a_token_alone_is_that_of_any_client() {
        assert_eq!(tool_call(&json!({ TOOL_CALL: "strand-1:3" })), None);
        assert_eq!(tool_call(&json!({ CONVERSATION: "root" })), None);
    }

    #[test]
    fn a_provider_is_named_as_the_conventions_name_it_when_it_is_known() {
        assert_eq!(convention("API_PROVIDER_GOOGLE_GEMINI"), "gcp.gemini");
        assert_eq!(convention("API_PROVIDER_ANTHROPIC_VERTEX"), "gcp.vertex_ai");
        assert_eq!(convention("API_PROVIDER_OTHER"), "API_PROVIDER_OTHER");
    }
}
