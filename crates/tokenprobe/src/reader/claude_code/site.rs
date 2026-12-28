//! Where Claude Code says a response was received: the one place the members it says it in are
//! written.
//!
//! ```text
//! a response line ──> gitBranch ──> the branch; none when it is `HEAD`, which is no branch
//!                 ──> cwd ────────> the name after the last `worktrees` in it, with a dot before it or not
//! ```
//!
//! Of the directory that name alone is read, and the path goes no further than this module. A
//! session that works outside such a directory gives no name. A member that is there and is no text
//! says nothing, and is counted.

use super::shape::Member;

/// The directories worktrees are kept in: the one Claude Code makes them in, and the hidden one
/// that is a habit.
const HOLD_WORKTREES: [&str; 2] = ["worktrees", ".worktrees"];

/// The branch a line names.
pub(super) fn branch_of(git_branch: &Member<String>) -> Option<String> {
    match git_branch {
        Member::Is(branch) if !branch.is_empty() && branch != "HEAD" => Some(branch.clone()),
        _ => None,
    }
}

/// The name of the worktree the directory of a line is in.
pub(super) fn worktree_of(cwd: &Member<String>) -> Option<String> {
    let Member::Is(cwd) = cwd else {
        return None;
    };
    let parts: Vec<&str> = cwd.split(['/', '\\']).collect();
    parts
        .windows(2)
        .rev()
        .find(|two| HOLD_WORKTREES.contains(&two[0]) && !two[1].is_empty())
        .map(|two| two[1].to_owned())
}

/// How many of the two members are there and cannot be used.
pub(super) fn unusable(git_branch: &Member<String>, cwd: &Member<String>) -> u64 {
    [git_branch, cwd]
        .into_iter()
        .map(|member| u64::from(*member == Member::Wrong))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worktree(cwd: &str) -> Option<String> {
        worktree_of(&Member::Is(cwd.to_owned()))
    }

    #[test]
    fn the_name_of_the_worktree_is_all_that_is_read_of_a_directory() {
        for cwd in [
            "/work/demo/.worktrees/login",
            "/work/demo/.worktrees/login/crates/x",
            "/work/demo/.claude/worktrees/login/src",
            "C:\\work\\demo\\.worktrees\\login\\src",
            "/work/.worktrees/other/.worktrees/login",
        ] {
            assert_eq!(worktree(cwd).as_deref(), Some("login"), "{cwd}");
        }
        for cwd in [
            "/work/demo",
            "/work/demo/.worktrees",
            "/work/demo/.worktrees/",
            "",
        ] {
            assert_eq!(worktree(cwd), None, "{cwd}");
        }
    }

    #[test]
    fn no_branch_is_not_a_branch() {
        for branch in ["HEAD", ""] {
            assert_eq!(branch_of(&Member::Is(branch.to_owned())), None);
        }
        assert_eq!(branch_of(&Member::Wrong), None);
        let branch = Member::Is("feat/login".to_owned());
        assert_eq!(branch_of(&branch).as_deref(), Some("feat/login"));
    }
}
