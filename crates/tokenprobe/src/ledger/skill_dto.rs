//! The form the skill a call was made in is kept in.

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::skill::{MadeInSkill, Ran};
use tokenprobe_core::domain::words::{CallId, SkillName, ToolCallId};

use super::dto::{NotAnEntry, word};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillDto {
    call: String,
    skill: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    loaded_by: Option<String>,
}

impl From<MadeInSkill> for SkillDto {
    fn from(made: MadeInSkill) -> SkillDto {
        SkillDto {
            call: made.call.to_string(),
            skill: made.ran.name.to_string(),
            loaded_by: made.ran.by.map(|id| id.to_string()),
        }
    }
}

impl TryFrom<SkillDto> for MadeInSkill {
    type Error = NotAnEntry;

    fn try_from(dto: SkillDto) -> Result<MadeInSkill, NotAnEntry> {
        Ok(MadeInSkill {
            call: CallId::new(&dto.call)?,
            ran: Ran {
                name: SkillName::new(&dto.skill)?,
                by: word(dto.loaded_by.as_ref(), ToolCallId::new)?,
            },
        })
    }
}
