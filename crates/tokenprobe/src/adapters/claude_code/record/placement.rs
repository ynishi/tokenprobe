//! Whose a file is: that of a session itself, or that of a subagent (ADR-21).
//!
//! ```text
//! <session>.jsonl                                       the session itself
//! <session>/subagents/agent-<id>.jsonl                  a subagent, with agent-<id>.meta.json beside it
//! <session>/subagents/workflows/<run>/agent-<id>.jsonl  a subagent of a workflow, the same way
//! <session>/subagents/workflows/<run>/journal*.jsonl    notes of the workflow, and no record
//! ```
//!
//! In a file that is not a subagent's, a line with no agent id is of the session itself. In a
//! subagent's, every line must name the agent the file is named for, and the meta file says the type
//! it was started as, what started it and the run that was in. A line that does not fit (an agent id
//! in a file that is not a subagent's, none or another one in a subagent's, no meta file, or one that
//! cannot be read) cannot be placed, and says why. A type that cannot be used gives the calls no name,
//! and is counted with each.
//!
//! The meta file of a subagent of a workflow names no tool call. The record of the session says which
//! one ran the workflow, beside the name of its directory, and [`agents_in`] says which subagents have
//! their records there. One that is named for an id that cannot be used is counted.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use tokenprobe_core::domain::subagent::Parent;
use tokenprobe_core::domain::words::{AgentId, AgentName, ToolCallId};

use super::line::{is_blank, optional_word};
use crate::adapters::claude_code::facts::{agent_name, count};
use crate::adapters::claude_code::json::{Member, opens_an_object};

/// The directory of the records of the subagents of a session.
const SUBAGENTS: &str = "subagents";
/// The one in it of the records of those of workflows, by the names of these.
const WORKFLOWS: &str = "workflows";
/// How the notes of a workflow are named, which stand beside the records of its subagents.
const JOURNAL: &str = "journal";

/// What the meta file of a subagent is read for.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct MetaFile {
    parent_agent_id: Member<String>,
    agent_type: Member<String>,
    tool_use_id: Member<String>,
}

/// What a subagent's meta file says.
pub(super) struct Meta {
    /// The type it was started as, when it says one.
    pub(super) agent_name: Option<AgentName>,
    /// It gives a type that cannot be used.
    agent_name_is_unused: bool,
    /// The tool call that started it, and the run that was made in; none when it names no tool call.
    pub(super) started_by: Option<(ToolCallId, Parent)>,
}

/// The subagent the record of a file is of.
struct Subagent {
    /// The agent the file is named for; none when that is no id, and then no line can be placed.
    agent: Option<AgentId>,
    meta_path: PathBuf,
}

/// Where the lines of a file are placed. The meta file is read once, when it is first asked for.
pub(super) struct Placement {
    subagent: Option<Subagent>,
    meta: Option<Result<Meta, String>>,
}

impl Placement {
    pub(super) fn of(file: &Path) -> Placement {
        Placement {
            subagent: subagent_of(file),
            meta: None,
        }
    }

    /// Whether the file is the record of a session itself.
    pub(super) fn is_of_session(&self) -> bool {
        self.subagent.is_none()
    }

    /// Whether the meta file gives a type that cannot be used, once a line was placed by it.
    pub(super) fn has_unused_agent_name(&self) -> bool {
        matches!(&self.meta, Some(Ok(meta)) if meta.agent_name_is_unused)
    }

    /// The agent of a subagent's file, with what its meta file says; none for a file that is not a
    /// subagent's, one named for no id, or one whose meta file cannot be read: its lines say why,
    /// when they are placed.
    pub(super) fn agent(&mut self) -> Option<(&AgentId, &Meta)> {
        let Subagent { agent, meta_path } = self.subagent.as_ref()?;
        let agent = agent.as_ref()?;
        let meta = self.meta.get_or_insert_with(|| read_meta(meta_path));
        meta.as_ref().ok().map(|meta| (agent, meta))
    }

    /// The subagent a line that names `line_agent` is of, none for the session itself; or why that
    /// cannot be told.
    pub(super) fn run(
        &mut self,
        line_agent: Option<AgentId>,
    ) -> Result<Option<(AgentId, &Meta)>, String> {
        let cannot = |why: &str| Err(format!("the run of this line cannot be told: {why}"));
        let Some(Subagent { agent, meta_path }) = &self.subagent else {
            return match line_agent {
                None => Ok(None),
                Some(_) => cannot("it names an agent, and the file is not a subagent's record"),
            };
        };
        let Some(agent) = agent else {
            return cannot("the file is named for an agent id that cannot be used");
        };
        let Some(line_agent) = line_agent else {
            return cannot("it names no agent, and the file is a subagent's record");
        };
        if line_agent != *agent {
            return cannot("its agent is not the one the file is named for");
        }
        match self.meta.get_or_insert_with(|| read_meta(meta_path)) {
            Ok(meta) => Ok(Some((line_agent, meta))),
            Err(why) => cannot(why),
        }
    }
}

/// The name of the last part of a path.
fn name_of(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

/// Whether the directory is that of one workflow.
fn is_of_workflow(dir: &Path) -> bool {
    let above = dir.parent();
    let subagents = above.and_then(Path::parent);
    above.and_then(name_of) == Some(WORKFLOWS) && subagents.and_then(name_of) == Some(SUBAGENTS)
}

/// The id the record of a subagent is named for.
fn id_in(name: &str) -> Option<&str> {
    name.strip_prefix("agent-")?.strip_suffix(".jsonl")
}

/// The subagent whose record is at `file`, when it is one, whatever the id.
fn subagent_of(file: &Path) -> Option<Subagent> {
    let id = id_in(name_of(file)?)?;
    let dir = file.parent()?;
    (name_of(dir) == Some(SUBAGENTS) || is_of_workflow(dir)).then(|| Subagent {
        // One that cannot be used is kept as none, and no line of the file is then placed.
        agent: AgentId::new(id).ok(),
        meta_path: dir.join(format!("agent-{id}.meta.json")),
    })
}

/// Whether a file is the notes of a workflow, which are no record.
pub(super) fn is_journal(file: &Path) -> bool {
    name_of(file).is_some_and(|name| name.starts_with(JOURNAL))
        && file.parent().is_some_and(is_of_workflow)
}

/// The directory of the records of this workflow, of the session whose record is at `file`.
pub(super) fn dir_of_workflow(file: &Path, run: &str) -> PathBuf {
    file.with_extension("")
        .join(SUBAGENTS)
        .join(WORKFLOWS)
        .join(run)
}

/// The subagents whose records are in a directory.
#[derive(Default)]
pub(super) struct AgentsIn {
    pub(super) agents: Vec<AgentId>,
    /// The records that are named for an id that cannot be used.
    pub(super) unused: u64,
}

/// The subagents whose records are in the directory of a workflow; none when there is no such one.
pub(super) fn agents_in(dir: &Path) -> io::Result<AgentsIn> {
    let mut found = AgentsIn::default();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let name = entry?.file_name();
        // A name that is no text is known for a record by the rest of it, and its id is none.
        let is_text = name.to_str().is_some();
        let name = name.to_string_lossy();
        let Some(id) = id_in(&name) else { continue };
        match AgentId::new(id) {
            Ok(agent) if is_text => found.agents.push(agent),
            Ok(_) | Err(_) => count(&mut found.unused),
        }
    }
    Ok(found)
}

fn read_meta(path: &Path) -> Result<Meta, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err("its meta file is missing".to_owned());
        }
        Err(_) => return Err("its meta file cannot be read".to_owned()),
    };
    if !opens_an_object(&bytes) {
        return Err("its meta file is not a JSON object".to_owned());
    }
    let meta: MetaFile =
        serde_json::from_slice(&bytes).map_err(|_| "its meta file is not valid JSON".to_owned())?;
    // It names no parent for a subagent the session itself started.
    let started_by = if is_blank(&meta.parent_agent_id) || is_blank(&meta.tool_use_id) {
        // What started it is not told then, and its calls are read all the same.
        None
    } else {
        let parent = optional_word(&meta.parent_agent_id, "parentAgentId", AgentId::new)?
            .map_or(Parent::Main, Parent::Agent);
        let tool_call = optional_word(&meta.tool_use_id, "toolUseId", ToolCallId::new)?;
        tool_call.map(|tool_call| (tool_call, parent))
    };
    let name = match &meta.agent_type {
        Member::Missing => Some(None),
        Member::Wrong => None,
        Member::Is(text) => agent_name(text).ok(),
    };
    Ok(Meta {
        agent_name_is_unused: name.is_none(),
        agent_name: name.flatten(),
        started_by,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subagents_record_is_known_by_its_name_and_its_directory() {
        let of = |path: &str| {
            let subagent = subagent_of(Path::new(path))?;
            Some((subagent.agent.map(|id| id.to_string()), subagent.meta_path))
        };
        for dir in ["p/s/subagents", "p/s/subagents/workflows/wf_1"] {
            let meta = |id: &str| PathBuf::from(format!("{dir}/agent-{id}.meta.json"));
            assert_eq!(
                of(&format!("{dir}/agent-a1.jsonl")),
                Some((Some("a1".into()), meta("a1")))
            );
            // A name with an id that cannot be used is still a subagent's file.
            assert_eq!(of(&format!("{dir}/agent-.jsonl")), Some((None, meta(""))));
            assert_eq!(of(&format!("{dir}/other.jsonl")), None);
        }
        for path in ["p/s/agent-a1.jsonl", "p/workflows/wf_1/agent-a1.jsonl"] {
            assert_eq!(of(path), None, "{path}");
        }
    }

    #[test]
    fn the_notes_of_a_workflow_are_known_by_where_they_stand() {
        assert!(is_journal(Path::new(
            "p/s/subagents/workflows/wf_1/journal.jsonl"
        )));
        for path in [
            "p/journal.jsonl",
            "p/s/subagents/journal.jsonl",
            "p/s/subagents/workflows/wf_1/agent-a1.jsonl",
        ] {
            assert!(!is_journal(Path::new(path)), "{path}");
        }
    }
}
