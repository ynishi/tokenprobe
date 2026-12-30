//! The skills the session records say calls were made in, as facts of the core.

use tokenprobe_core::domain::skill::{MadeInSkill, Ran};
use tokenprobe_core::domain::words::{CallId, SkillName, ToolCallId};

use crate::reader::ports::CallSkill;

/// The facts of those read, each once, and how many names are no word of the core. A call whose
/// id is none was not kept either.
pub fn skills_of(read: &[CallSkill]) -> (Vec<MadeInSkill>, u64) {
    let mut refused: u64 = 0;
    let mut facts: Vec<MadeInSkill> = Vec::new();
    for one in read {
        let Ok(call) = CallId::new(one.call.as_str()) else {
            continue;
        };
        let Ok(name) = SkillName::new(&one.skill) else {
            refused = refused.saturating_add(1);
            continue;
        };
        let by = one.loaded_by.as_ref();
        let by = by.and_then(|id| ToolCallId::new(id.as_str()).ok());
        facts.push(MadeInSkill {
            call,
            ran: Ran { name, by },
        });
    }
    facts.sort_unstable();
    facts.dedup();
    (facts, refused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::domain::ids::RequestId;

    #[test]
    fn a_name_that_is_no_word_is_left_out_and_counted_and_a_repeat_is_none() {
        let read = |skill: &str| CallSkill {
            call: RequestId::try_from("r1").expect("an id"),
            skill: skill.to_owned(),
            loaded_by: None,
        };
        let (facts, refused) = skills_of(&[read("a\nb"), read("draft"), read("draft")]);
        let names: Vec<_> = facts.iter().map(|fact| fact.ran.name.as_str()).collect();
        assert_eq!((names, refused), (vec!["draft"], 1));
    }
}
