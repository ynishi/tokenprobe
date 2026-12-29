//! The forms where a call was made and what a tool call worked on are kept in.

use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::site::{MadeIn, Site, WorkPlace, WorkedOn};
use tokenprobe_core::domain::words::{BranchName, CallId, RepoName, ToolCallId, WorktreeName};

use super::dto::{NotAnEntry, word};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteDto {
    call: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worktree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repo: Option<String>,
}

impl From<MadeIn> for SiteDto {
    fn from(made: MadeIn) -> SiteDto {
        SiteDto {
            call: made.call.to_string(),
            branch: made.site.branch.map(|name| name.to_string()),
            worktree: made.site.worktree.map(|name| name.to_string()),
            repo: made.site.repo.map(|name| name.to_string()),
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
                repo: word(dto.repo.as_ref(), RepoName::new)?,
            },
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkedDto {
    call: String,
    tool_call: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worktree: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repo: Option<String>,
}

impl From<WorkedOn> for WorkedDto {
    fn from(worked: WorkedOn) -> WorkedDto {
        WorkedDto {
            call: worked.call.to_string(),
            tool_call: worked.tool_call.to_string(),
            worktree: worked.place.worktree().map(|name| name.to_string()),
            repo: worked.place.repo().map(|name| name.to_string()),
        }
    }
}

impl TryFrom<WorkedDto> for WorkedOn {
    type Error = NotAnEntry;

    fn try_from(dto: WorkedDto) -> Result<WorkedOn, NotAnEntry> {
        let repo = word(dto.repo.as_ref(), RepoName::new)?;
        let worktree = word(dto.worktree.as_ref(), WorktreeName::new)?;
        Ok(WorkedOn {
            call: CallId::new(&dto.call)?,
            tool_call: ToolCallId::new(&dto.tool_call)?,
            place: WorkPlace::of(repo, worktree).ok_or(NotAnEntry::NoPlace)?,
        })
    }
}
