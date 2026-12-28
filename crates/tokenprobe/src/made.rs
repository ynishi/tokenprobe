//! What the session records say tool calls made, as facts of the core. The reader hands over the
//! text of each; here it becomes a tool call and a hash the core takes, or it is counted.

use tokenprobe_core::domain::made::{Commit, How, Made};
use tokenprobe_core::domain::words::{CommitHash, ToolCallId};

use crate::reader::domain::made::HowMade;
use crate::reader::ports::MadeByToolCall;

/// The facts of those read, and how many are none: the tool call is no word, or the hash no hash.
pub fn made_of(read: &[MadeByToolCall]) -> (Vec<Made>, u64) {
    let mut refused: u64 = 0;
    let mut facts = Vec::new();
    for one in read {
        match made(one) {
            Some(fact) => facts.push(fact),
            None => refused = refused.saturating_add(1),
        }
    }
    (facts, refused)
}

fn made(read: &MadeByToolCall) -> Option<Made> {
    let how = read.commit.how.map(|how| match how {
        HowMade::New => How::New,
        HowMade::Amended => How::Amended,
        HowMade::CherryPicked => How::CherryPicked,
    });
    Some(Made {
        tool_call: ToolCallId::new(read.tool_call.as_str()).ok()?,
        commit: Commit {
            hash: CommitHash::new(&read.commit.hash).ok()?,
            how,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::domain::ids;
    use crate::reader::domain::made::MadeCommit;

    fn read(tool_call: &str, hash: &str) -> MadeByToolCall {
        MadeByToolCall {
            tool_call: ids::ToolCallId::try_from(tool_call).expect("an id of the reader"),
            commit: MadeCommit {
                hash: hash.to_string(),
                how: Some(HowMade::New),
            },
        }
    }

    #[test]
    fn a_hash_that_is_none_is_left_out_and_counted() {
        let (facts, refused) = made_of(&[read("t1", "not a hash"), read("t2", "a1b2c3d")]);
        let held: Vec<&str> = facts.iter().map(|fact| fact.tool_call.as_str()).collect();
        assert_eq!((held, refused), (vec!["t2"], 1));
    }

    /// The reader takes an id of space alone; the core takes none.
    #[test]
    fn a_tool_call_the_core_takes_no_id_of_is_left_out_and_counted() {
        let (facts, refused) = made_of(&[read("  ", "a1b2c3d")]);
        assert_eq!((facts.len(), refused), (0, 1));
    }
}
