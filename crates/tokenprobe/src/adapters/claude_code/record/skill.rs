//! The tool call that loaded the skill a response was received in, by the lines of one file (ADR-167).
//!
//! What is done in a skill follows the line of the tool call that loaded it. So the way goes from a
//! response up its parent links, and past a compaction as the walk to an instruction does, to the
//! first line that loads the skill of that name. The lines after that one do not serve: of tool calls
//! that are asked for together, the links pass the result of one alone, and the text of a skill has a
//! line only the first time it is loaded. No order of lines is read, by which a skill a person begins
//! would be taken for one a tool call before had loaded.
//!
//! - Among the lines of a session, and in a copy of them, the way ends with the prompt: a skill that a
//!   person begins opens one. Where a line cannot be told to be of the same prompt as the tool call,
//!   there is none.
//! - Among those of a subagent it goes past every prompt, which are those of the session (ADR-149), and
//!   ends at the copy: what the subagent was started in is told by what started it.
//! - A tool call that loads a skill it does not name ends the way, and so do two on one line that load
//!   the same one.

use std::collections::{HashMap, HashSet};

use tokenprobe_core::domain::words::ToolCallId;

use super::line::Block;
use super::walk::{Chain, Link, Start};
use crate::adapters::claude_code::json::{Member, Obj};

/// The tool that loads a skill.
const SKILL: &str = "Skill";

/// A tool call that loads a skill.
#[derive(Clone, PartialEq)]
pub(super) struct Load {
    /// The id of the tool call.
    id: String,
    /// The skill; none when the input names none that is text.
    pub(super) skill: Option<String>,
}

/// What a `tool_use` block of this id loads, when it is one that does.
pub(super) fn load_of(id: &str, block: &Block) -> Option<Load> {
    if block.name.value().is_none_or(|name| name != SKILL) {
        return None;
    }
    let skill = block
        .input
        .value()
        .and_then(|Obj(input)| input.skill.value())
        .cloned();
    Some(Load {
        id: id.to_owned(),
        skill,
    })
}

/// What the way up from a line says of what loaded a skill.
#[derive(Clone, Copy, Default)]
struct Loaded<'a> {
    /// The prompt the line is known to be of, in the record of a session.
    prompt: Option<&'a str>,
    /// The tool call that loaded the skill, in that prompt.
    by: Option<&'a str>,
}

/// Whose the lines of a file are.
#[derive(Clone, Copy)]
pub(super) enum Lines<'a> {
    /// All of the session itself.
    Session,
    /// Of a subagent, but for these, a copy of what the session or the run that started it had said
    /// before (ADR-149).
    Agent { copy: &'a HashSet<String> },
    /// Of a subagent, and which of them are copies cannot be told.
    Unsure,
}

/// The ways up one file.
pub(super) struct SkillWays<'a> {
    chain: &'a Chain,
    lines: Lines<'a>,
    /// What is known of each skill, by the lines passed.
    found: HashMap<String, HashMap<&'a str, Loaded<'a>>>,
}

impl<'a> SkillWays<'a> {
    pub(super) fn new(chain: &'a Chain, lines: Lines<'a>) -> SkillWays<'a> {
        SkillWays {
            chain,
            lines,
            found: HashMap::new(),
        }
    }

    /// The tool call that loaded `skill` for the response that starts at `start`.
    pub(super) fn loaded_by(&mut self, start: &Start, skill: &str) -> Option<ToolCallId> {
        let uuid = start.uuid.value().map(String::as_str);
        // What the response itself loads is loaded after it, so it is not asked.
        let parent = self.chain.above(&start.link)?;
        let above = self.from(parent, skill);
        let by = self.below(above, parent, uuid, &start.link).by?;
        // One that is no id is not told: the block that holds it is counted where it is read.
        ToolCallId::new(by).ok()
    }

    /// What the way from the line `uuid` says. Every line passed is kept, so that a line is walked from
    /// once.
    fn from(&mut self, uuid: &'a str, skill: &str) -> Loaded<'a> {
        let mut known = self.found.remove(skill).unwrap_or_default();
        let mut way: Vec<(&'a str, &'a Link)> = Vec::new();
        let mut visited: HashSet<&'a str> = HashSet::new();
        // The line above the last one of the way, and what is known of it.
        let mut above: Option<(&'a str, Loaded<'a>)> = None;
        let mut next = Some(uuid);
        while let Some(uuid) = next {
            if let Some(told) = known.get(uuid) {
                above = Some((uuid, *told));
                break;
            }
            let Some(link) = self.chain.get(uuid) else {
                break;
            };
            // A loop leads to nothing else.
            if !visited.insert(uuid) {
                break;
            }
            way.push((uuid, link));
            next = self.chain.above(link);
        }
        for (uuid, link) in way.into_iter().rev() {
            let (before, told) = above.unwrap_or((uuid, Loaded::default()));
            let mut told = self.below(told, before, Some(uuid), link);
            let mut loads = link
                .shape
                .loads
                .iter()
                .filter(|load| load.skill.as_deref().is_none_or(|loaded| loaded == skill));
            if let Some(load) = loads.next() {
                let alone = load.skill.is_some() && loads.next().is_none();
                told.by = alone.then_some(load.id.as_str());
            }
            known.insert(uuid, told);
            above = Some((uuid, told));
        }
        self.found.insert(skill.to_owned(), known);
        above.map_or_else(Loaded::default, |(_, told)| told)
    }

    /// What the way from a line that loads nothing says, when that from `before`, the one above it,
    /// says `above`.
    fn below<'b>(
        &self,
        above: Loaded<'b>,
        before: &str,
        uuid: Option<&str>,
        link: &'b Link,
    ) -> Loaded<'b> {
        match self.lines {
            Lines::Unsure => return Loaded::default(),
            Lines::Agent { copy } => {
                let copied = uuid.is_some_and(|uuid| copy.contains(uuid));
                if copied != copy.contains(before) {
                    return Loaded::default();
                }
                if !copied {
                    return above;
                }
            }
            Lines::Session => {}
        }
        match &link.prompt {
            Member::Is(own) => Loaded {
                prompt: Some(own),
                by: above.by.filter(|_| above.prompt == Some(own.as_str())),
            },
            Member::Missing => above,
            Member::Wrong => Loaded::default(),
        }
    }
}
