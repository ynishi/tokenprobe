//! The form a commit a tool call made is kept in.

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::made::{Commit, How, Made};
use tokenprobe_core::domain::words::{CommitHash, ToolCallId};

use super::dto::NotAnEntry;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MadeDto {
    tool_call: String,
    commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    how: Option<HowDto>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum HowDto {
    New,
    Amended,
    CherryPicked,
}

impl From<Made> for MadeDto {
    fn from(made: Made) -> MadeDto {
        MadeDto {
            tool_call: made.tool_call.to_string(),
            commit: made.commit.hash.to_string(),
            how: made.commit.how.map(|how| match how {
                How::New => HowDto::New,
                How::Amended => HowDto::Amended,
                How::CherryPicked => HowDto::CherryPicked,
            }),
        }
    }
}

impl TryFrom<MadeDto> for Made {
    type Error = NotAnEntry;

    fn try_from(dto: MadeDto) -> Result<Made, NotAnEntry> {
        let how = dto.how.map(|how| match how {
            HowDto::New => How::New,
            HowDto::Amended => How::Amended,
            HowDto::CherryPicked => How::CherryPicked,
        });
        Ok(Made {
            tool_call: ToolCallId::new(&dto.tool_call)?,
            commit: Commit {
                hash: CommitHash::new(&dto.commit)?,
                how,
            },
        })
    }
}
