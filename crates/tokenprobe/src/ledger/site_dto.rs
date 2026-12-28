//! The form where a call was made is kept in.

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::site::{MadeIn, Site};
use tokenprobe_core::domain::words::{BranchName, CallId, WorktreeName};

use super::dto::{NotAnEntry, word};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteDto {
    call: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worktree: Option<String>,
}

impl From<MadeIn> for SiteDto {
    fn from(made: MadeIn) -> SiteDto {
        SiteDto {
            call: made.call.to_string(),
            branch: made.site.branch.map(|name| name.to_string()),
            worktree: made.site.worktree.map(|name| name.to_string()),
        }
    }
}

impl TryFrom<SiteDto> for MadeIn {
    type Error = NotAnEntry;

    fn try_from(dto: SiteDto) -> Result<MadeIn, NotAnEntry> {
        Ok(MadeIn {
            call: CallId::new(&dto.call)?,
            site: Site {
                branch: word(dto.branch.as_ref(), BranchName::new)?,
                worktree: word(dto.worktree.as_ref(), WorktreeName::new)?,
            },
        })
    }
}
