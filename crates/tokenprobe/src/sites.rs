//! Where the session records say calls were made, as facts of the core.

use tokenprobe_core::domain::site::{MadeIn, Site};
use tokenprobe_core::domain::words::{BranchName, CallId, WorktreeName};

use crate::reader::ports::CallSite;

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
        let bad = [
            matches!(branch, Some(Err(_))),
            matches!(worktree, Some(Err(_))),
        ];
        refused = refused.saturating_add(bad.into_iter().map(u64::from).sum());
        let site = Site {
            branch: branch.and_then(Result::ok),
            worktree: worktree.and_then(Result::ok),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::domain::ids::RequestId;

    #[test]
    fn a_value_that_is_no_word_is_left_out_and_counted_and_a_repeat_is_none() {
        let site = |branch: &str| CallSite {
            call: RequestId::try_from("r1").expect("an id"),
            branch: Some(branch.to_owned()),
            worktree: Some("login".to_owned()),
        };
        let (facts, refused) = sites_of(&[site("a\nb"), site("feat/login"), site("feat/login")]);
        let branches: Vec<_> = facts
            .iter()
            .map(|fact| fact.site.branch.as_ref().map(|name| name.as_str()))
            .collect();
        assert_eq!((branches, refused), (vec![None, Some("feat/login")], 1));
    }
}
