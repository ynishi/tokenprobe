//! Where the session records say calls were made and what their tool calls worked on, as facts of
//! the core.

use tokenprobe_core::domain::site::{MadeIn, Site, WorkPlace, WorkedOn};
use tokenprobe_core::domain::words::{BranchName, CallId, RepoName, ToolCallId, WorktreeName};

use crate::reader::ports::{CallSite, NamedPlace, WorkedByToolCall};

/// The facts of those read, each once, and how many values are no word of the core. A call whose
/// id is none was not kept either.
pub fn sites_of(read: &[CallSite]) -> (Vec<MadeIn>, u64) {
    let mut refused: u64 = 0;
    let mut facts: Vec<MadeIn> = Vec::new();
    for one in read {
        let Ok(call) = CallId::new(one.call.as_str()) else {
            continue;
        };
        let branch = one.branch.as_deref().map(BranchName::new);
        let worktree = one.worktree.as_deref().map(WorktreeName::new);
        let repo = one.repo.as_deref().map(RepoName::new);
        let bad = [
            matches!(branch, Some(Err(_))),
            matches!(worktree, Some(Err(_))),
            matches!(repo, Some(Err(_))),
        ];
        refused = refused.saturating_add(bad.into_iter().map(u64::from).sum());
        let site = Site {
            branch: branch.and_then(Result::ok),
            worktree: worktree.and_then(Result::ok),
            repo: repo.and_then(Result::ok),
        };
        if site != Site::default() {
            facts.push(MadeIn { call, site });
        }
    }
    // A response stands on several lines that say the same.
    facts.sort_unstable();
    facts.dedup();
    (facts, refused)
}

/// The places tool calls worked on, each once for its tool call, and how many names are no word of
/// the core. An id that is none ties nothing: its call was not kept either.
pub fn worked_of(read: &[WorkedByToolCall]) -> (Vec<WorkedOn>, u64) {
    let mut refused: u64 = 0;
    let mut facts: Vec<WorkedOn> = Vec::new();
    for one in read {
        let (Ok(call), Ok(tool_call)) = (
            CallId::new(one.call.as_str()),
            ToolCallId::new(one.tool_call.as_str()),
        ) else {
            continue;
        };
        let (worktree, repo) = match &one.place {
            NamedPlace::Worktree { name, repo } => (Some(name), repo.as_ref()),
            NamedPlace::Repo(repo) => (None, Some(repo)),
        };
        let worktree = worktree.map(|name| WorktreeName::new(name));
        let repo = repo.map(|name| RepoName::new(name));
        let bad = [
            matches!(worktree, Some(Err(_))),
            matches!(repo, Some(Err(_))),
        ];
        refused = refused.saturating_add(bad.into_iter().map(u64::from).sum());
        let place = WorkPlace::of(repo.and_then(Result::ok), worktree.and_then(Result::ok));
        facts.extend(place.map(|place| WorkedOn {
            call,
            tool_call,
            place,
        }));
    }
    facts.sort_unstable();
    facts.dedup();
    (facts, refused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::domain::ids::{RequestId, ToolCallId as ReadToolCallId};

    #[test]
    fn a_name_of_a_worktree_that_is_no_word_is_left_out_and_counted() {
        let worked = |worktree: &str| WorkedByToolCall {
            tool_call: ReadToolCallId::try_from("t1").expect("an id"),
            call: RequestId::try_from("r1").expect("an id"),
            place: NamedPlace::Worktree {
                name: worktree.to_owned(),
                repo: None,
            },
        };
        let too_long = "a".repeat(257);
        let (facts, refused) = worked_of(&[worked(&too_long), worked("login"), worked("login")]);
        let names: Vec<_> = facts
            .iter()
            .map(|fact| fact.place.worktree().map(|name| name.as_str()))
            .collect();
        assert_eq!((names, refused), (vec![Some("login")], 1));
    }

    #[test]
    fn a_value_that_is_no_word_is_left_out_and_counted_and_a_repeat_is_none() {
        let site = |branch: &str| CallSite {
            call: RequestId::try_from("r1").expect("an id"),
            branch: Some(branch.to_owned()),
            worktree: Some("login".to_owned()),
            repo: None,
        };
        let (facts, refused) = sites_of(&[site("a\nb"), site("feat/login"), site("feat/login")]);
        let branches: Vec<_> = facts
            .iter()
            .map(|fact| fact.site.branch.as_ref().map(|name| name.as_str()))
            .collect();
        assert_eq!((branches, refused), (vec![None, Some("feat/login")], 1));
    }
}
