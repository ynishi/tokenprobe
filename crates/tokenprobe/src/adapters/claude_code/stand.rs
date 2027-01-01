//! What a hook of Claude Code that is sent to an address says of a place: in which directory a tool
//! call was about to run, or a run stood at its end.
//!
//! ```text
//! PreToolUse ───> session, tool call, cwd; the subagent it is made in, else the prompt
//! Stop ─────────> session, the subagent it names, else the prompt, cwd
//! SubagentStop ─> session, subagent, cwd
//! another hook ─> nothing
//! Noticed + the branch of its directory + Repos ─> Sighting: names alone
//! ```
//!
//! Of the input the name of the event, the ids of the session, the prompt, the subagent and the tool
//! call, and the directory are read: no prompt, no command, nothing a tool was given or gave and no
//! answer is made a value. The directory goes no further than [`Noticed`].
//!
//! What always holds:
//!
//! - What a subagent did is never taken for the prompt of the session: with an id of a subagent that
//!   is no word, the run is not known.
//! - A name of a worktree that is no word is left unsaid, and counted.

use std::path::Path;

use serde::Deserialize;
use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::seen::{Look, Say, Sighting, Stand};
use tokenprobe_core::domain::words::{
    AgentId, BranchName, NotAWord, PromptId, SessionId, ToolCallId, WorktreeName,
};

use crate::adapters::claude_code::hook::NotAnInput;
use crate::adapters::claude_code::json::{Member, Obj};
use crate::adapters::claude_code::record::{repo_of, worktree_in};
use crate::adapters::claude_code::repos::{Dir, Repos};
use crate::adapters::claude_code::settings::wanted::event;

/// The path the hooks of a place are sent to.
pub const PATH: &str = "/v1/hooks/claude-code";

/// The members read of the input, as Claude Code writes them.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Written {
    hook_event_name: Member<String>,
    session_id: Member<String>,
    prompt_id: Member<String>,
    agent_id: Member<String>,
    tool_use_id: Member<String>,
    cwd: Member<String>,
}

/// What a hook noticed of a place. It holds a directory, so it is not written anywhere.
pub struct Noticed {
    session: SessionId,
    look: Look,
    cwd: String,
}

/// Reads the input of a hook. `None`: a hook that tells of no place.
pub fn read(body: &[u8]) -> Result<Option<Noticed>, NotAnInput> {
    let Obj(written): Obj<Written> = serde_json::from_slice(body).map_err(|_| NotAnInput)?;
    let name = written.hook_event_name.value().ok_or(NotAnInput)?;
    let look = match name.as_str() {
        event::PRE_TOOL => Look::Asked {
            tool_call: id(&written.tool_use_id, ToolCallId::new).ok_or(NotAnInput)?,
            within: within(&written),
        },
        event::STOP => Look::Ended(within(&written).ok_or(NotAnInput)?),
        event::SUBAGENT_STOP => {
            let agent = id(&written.agent_id, AgentId::new).ok_or(NotAnInput)?;
            Look::Ended(Placed::InAgent(agent))
        }
        _ => return Ok(None),
    };
    let session = id(&written.session_id, SessionId::new).ok_or(NotAnInput)?;
    let cwd = written.cwd.value().ok_or(NotAnInput)?.clone();
    Noticed::at(session, look, cwd).map(Some)
}

/// The id a member holds; none when it is not there, or cannot be used.
fn id<T>(member: &Member<String>, of: fn(&str) -> Result<T, NotAWord>) -> Option<T> {
    of(member.value()?).ok()
}

/// The subagent, when the hook names one, else the prompt of the session. `None`: which is not known.
fn within(written: &Written) -> Option<Placed> {
    match written.agent_id {
        Member::Missing => id(&written.prompt_id, PromptId::new).map(Placed::InPrompt),
        Member::Is(_) | Member::Wrong => id(&written.agent_id, AgentId::new).map(Placed::InAgent),
    }
}

impl Noticed {
    /// What a hook noticed of a place, of whichever agent it is: the names of a directory are told
    /// by one rule. Refused where the directory is not an absolute path.
    pub fn at(session: SessionId, look: Look, cwd: String) -> Result<Noticed, NotAnInput> {
        if Dir::absolute(&cwd).is_none() {
            return Err(NotAnInput);
        }
        Ok(Noticed { session, look, cwd })
    }

    /// Where it was noticed, to ask the branch of.
    pub fn directory(&self) -> &Path {
        Path::new(&self.cwd)
    }

    /// What was seen, by names alone. `unused` counts a name of a worktree that is no word: it is left
    /// unsaid.
    pub fn sighting(self, branch: Say<BranchName>, repos: &Repos, unused: &mut u64) -> Sighting {
        let worktree = match worktree_in(&self.cwd).map(|(name, _)| WorktreeName::new(name)) {
            None => Say::Isnt,
            Some(Ok(name)) => Say::Is(name),
            Some(Err(_)) => {
                *unused += 1;
                Say::Unsaid
            }
        };
        let repo = repo_of(&self.cwd, repos).cloned();
        Sighting {
            session: self.session,
            look: self.look,
            stand: Stand {
                branch,
                worktree,
                repo,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use tokenprobe_core::domain::words::RepoName;

    /// A hook as it is sent, with members that are not read.
    fn hook(event: &str, more: Value) -> Value {
        let mut hook = json!({
            "hook_event_name": event,
            "session_id": "s1",
            "prompt_id": "p1",
            "cwd": "/srv/demo/.worktrees/w/src",
            "prompt": "secret prompt",
            "tool_input": { "command": "cat /srv/secret" },
            "last_assistant_message": "secret answer",
        });
        for (name, value) in more.as_object().expect("members") {
            hook[name] = value.clone();
        }
        hook
    }

    fn noticed(hook: &Value) -> Result<Option<Noticed>, NotAnInput> {
        read(hook.to_string().as_bytes())
    }

    fn sighted(hook: &Value) -> Sighting {
        let repos = Repos::new(vec![(
            Dir::absolute("/srv/demo").expect("a path"),
            RepoName::new("acme/demo").expect("a name"),
        )]);
        let branch = Say::Is(BranchName::new("feat/x").expect("a name"));
        let noticed = noticed(hook).ok().flatten().expect("a hook of a place");
        noticed.sighting(branch, &repos, &mut 0)
    }

    fn prompt() -> Placed {
        Placed::InPrompt(PromptId::new("p1").expect("an id"))
    }

    fn agent() -> Placed {
        Placed::InAgent(AgentId::new("a1").expect("an id"))
    }

    fn asked(within: Option<Placed>) -> Look {
        Look::Asked {
            tool_call: ToolCallId::new("t1").expect("an id"),
            within,
        }
    }

    #[test]
    fn the_three_hooks_give_names_alone() {
        let tool = json!({ "tool_use_id": "t1" });
        let of_agent = json!({ "tool_use_id": "t1", "agent_id": "a1" });
        for (input, look) in [
            (hook("PreToolUse", tool), asked(Some(prompt()))),
            (hook("PreToolUse", of_agent), asked(Some(agent()))),
            (hook("Stop", json!({})), Look::Ended(prompt())),
            (
                hook("SubagentStop", json!({ "agent_id": "a1" })),
                Look::Ended(agent()),
            ),
        ] {
            let seen = sighted(&input);
            assert_eq!(seen.look, look, "{input}");
            assert_eq!(seen.stand.worktree.clone(), {
                Say::Is(WorktreeName::new("w").expect("a name"))
            });
            assert_eq!(
                seen.stand.repo.as_ref().map(RepoName::as_str),
                Some("acme/demo")
            );
            let written = format!("{seen:?}");
            assert!(
                !written.contains("secret") && !written.contains("/srv"),
                "{written}"
            );
        }
        let outside = sighted(&hook("Stop", json!({ "cwd": "/srv/demo" })));
        assert_eq!(outside.stand.worktree, Say::Isnt);
    }

    #[test]
    fn a_run_of_a_subagent_that_is_not_known_is_not_the_prompt() {
        for agent in [json!(""), json!(7)] {
            let input = json!({ "tool_use_id": "t1", "agent_id": agent });
            assert_eq!(sighted(&hook("PreToolUse", input)).look, asked(None));
        }
        let without = json!({ "tool_use_id": "t1", "prompt_id": null });
        assert_eq!(sighted(&hook("PreToolUse", without)).look, asked(None));
    }

    #[test]
    fn a_hook_of_no_place_is_passed_over_and_one_that_lacks_an_id_is_not_read() {
        for event in ["UserPromptSubmit", "PostToolUse", "SomethingElse"] {
            assert!(matches!(noticed(&hook(event, json!({}))), Ok(None)));
        }
        for input in [
            hook("PreToolUse", json!({})),
            hook("Stop", json!({ "prompt_id": null })),
            hook("Stop", json!({ "session_id": null })),
            hook("Stop", json!({ "cwd": "srv/demo" })),
            hook("Stop", json!({ "cwd": null })),
            hook("SubagentStop", json!({})),
            json!({ "session_id": "s1" }),
            json!(["Stop"]),
        ] {
            assert!(noticed(&input).is_err(), "{input}");
        }
    }
}
