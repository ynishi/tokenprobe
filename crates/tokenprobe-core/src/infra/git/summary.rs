//! The summary line git prints when it makes a commit, and the short hash in it.
//!
//! Only that line names a commit made (ADR-70). The lines git prints when it only
//! moves HEAD say where HEAD now is, and are not read.

use crate::domain::commit::ShortHash;

/// The short hashes of the summary lines in `text`, in the order printed.
///
/// A summary line is `[<branch> <short>] <subject>`, with ` (root-commit)` after
/// the branch for the first commit of a history, and `[detached HEAD <short>]
/// <subject>` where HEAD points to no branch. The branch ends at the first space,
/// not at a `]`: a name of a branch may hold a `]` and may not hold a space.
/// Nothing but the short hashes leaves this function: not the branch, not the
/// subject.
///
/// A line of that form is read wherever it is, so a commit's log shown by another
/// command is read too. That is a limit ADR-60 accepts: what the short hash names
/// is told by the repository, and only a commit is linked.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the reader of an agent's tool output takes the output of a call through it"
    )
)]
pub(crate) fn short_hashes(text: &str) -> Vec<ShortHash> {
    text.lines().filter_map(short_hash_of).collect()
}

/// The short hash of one summary line, if the line is one.
fn short_hash_of(line: &str) -> Option<ShortHash> {
    let body = line.strip_prefix('[')?;
    let (branch, rest) = body.split_once(' ')?;
    if branch.is_empty() {
        return None;
    }
    let rest = if branch == "detached" {
        rest.strip_prefix("HEAD ").unwrap_or(rest)
    } else {
        rest.strip_prefix("(root-commit) ").unwrap_or(rest)
    };
    let (short, after) = rest.split_once(']')?;
    if !after.is_empty() && !after.starts_with(' ') {
        return None;
    }
    ShortHash::try_from(short).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shorts(text: &str) -> Vec<String> {
        short_hashes(text)
            .iter()
            .map(|short| short.as_str().to_owned())
            .collect()
    }

    #[test]
    fn the_lines_git_prints_when_it_makes_a_commit_give_their_short_hash() {
        let cases = [
            ("[main (root-commit) 8e20e5d] first", "8e20e5d"),
            ("[main cf014b1] second subject", "cf014b1"),
            ("[detached HEAD d189244] detached one", "d189244"),
            ("[wtb 2aa25b3] in the other worktree", "2aa25b3"),
            ("[main cf014b1]", "cf014b1"),
            ("[main cf014b1] ", "cf014b1"),
            // A `]` in the name of a branch does not end the name.
            ("[fe]at abc1234] s", "abc1234"),
            ("[feat/x abc1234] a [b] c", "abc1234"),
        ];
        for (line, short) in cases {
            assert_eq!(shorts(line), [short], "{line}");
        }
    }

    #[test]
    fn a_full_name_is_a_short_hash_too() {
        let full = "ab".repeat(20);
        assert_eq!(shorts(&format!("[main {full}] long")), [full]);
    }

    #[test]
    fn an_amend_and_a_cherry_pick_print_one_summary_line_and_a_date() {
        let amended = "[main c8b60af] third amended\n Date: Sat Dec 12 00:00:00 2026 +0000\n";
        let picked = "[main 6c9cb26] on feat\n Date: Sat Dec 12 00:00:00 2026 +0000\n 1 file changed, 1 insertion(+)\n";
        assert_eq!(shorts(amended), ["c8b60af"]);
        assert_eq!(shorts(picked), ["6c9cb26"]);
    }

    #[test]
    fn the_lines_git_prints_when_it_only_moves_head_give_none() {
        let lines = [
            "HEAD is now at c8b60af third amended",
            "HEAD is now at 6c9cb26 on feat",
            "Updating c8b60af..6c9cb26",
            "Fast-forward",
            "Switched to branch 'main'",
            "Switched to a new branch 'feat'",
            "Rebasing (1/1)",
            "Successfully rebased and updated refs/heads/side.",
            "[main] x",
            "[main abc] x",
            "[main ABCDEF1] x",
            "[main abc1234x] x",
            "[main abc1234]x",
            "[ abc1234] x",
            "main abc1234] x",
            "",
        ];
        for line in lines {
            assert!(shorts(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn short_hashes_come_in_the_order_printed() {
        let output = "[main (root-commit) 1111111] a\nHEAD is now at 9999999 z\n[main 2222222] b\n[main 3333333] c\n";
        assert_eq!(shorts(output), ["1111111", "2222222", "3333333"]);
    }
}
