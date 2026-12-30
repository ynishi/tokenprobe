//! The session records a [`TranscriptSource`] gives, as values of the core.

use crate::reader::ports::{Place, SourceError, TranscriptSource, Unopened, Unused};
use tokenprobe_core::domain::made::Made;
use tokenprobe_core::domain::received::Path;
use tokenprobe_core::domain::route::Link;
use tokenprobe_core::domain::site::{MadeIn, WorkedOn};
use tokenprobe_core::domain::skill::MadeInSkill;
use tokenprobe_core::domain::words::Moment;

use crate::facts::{Found, found};
use crate::links::links_of;
use crate::made::made_of;
use crate::sites::{sites_of, worked_of};
use crate::skills::skills_of;
use crate::tool_calls::links_of_tool_calls;

/// What was read of a source.
pub struct Read {
    /// The calls, and what could not be read.
    pub found: Found,
    /// The lines that could not be read, each with why. The ledger does not keep where they are.
    pub unread_at: Vec<(Place, String)>,
    /// What ties the calls of subagents to the rest.
    pub links: Vec<Link>,
    /// The commits tool calls made.
    pub made: Vec<Made>,
    /// Where the calls were made.
    pub sites: Vec<MadeIn>,
    /// The skills the calls were made in.
    pub skills: Vec<MadeInSkill>,
    /// What tool calls worked on.
    pub worked: Vec<WorkedOn>,
    /// The last lines of files that are still being written: the next import reads them.
    pub unfinished: u64,
    /// Response lines with no request id or no usage, which are no call.
    pub without_id: u64,
    /// Lines that answer a request that failed, which are no call.
    pub error_responses: u64,
    /// Files that were listed and gone when they were read.
    pub gone: u64,
    /// Blocks of responses passed over, their form not known.
    pub blocks_passed_over: u64,
    /// Values that could not be used. What held one is kept without it.
    pub unused: Unused,
    /// Files and directories that could not be read.
    pub unopened: Vec<Unopened>,
}

/// Reads everything a source of session records holds.
pub fn read(source: &impl TranscriptSource, at: Moment) -> Result<Read, SourceError> {
    let batch = source.read()?;
    let found = found(batch.facts(), batch.unreadable(), Path::Record, at);
    let mut unused = batch.unused();
    unused.add(found.unused);
    let (made, refused) = made_of(&batch.tool_calls().made);
    unused.commits = unused.commits.saturating_add(refused);
    let (sites, refused) = sites_of(&batch.tool_calls().sites);
    unused.sites = unused.sites.saturating_add(refused);
    let (skills, refused) = skills_of(&batch.tool_calls().skills);
    unused.skills = unused.skills.saturating_add(refused);
    let (worked, refused) = worked_of(&batch.tool_calls().worked);
    unused.sites = unused.sites.saturating_add(refused);
    let mut links = links_of_tool_calls(batch.tool_calls());
    // A link of an id that is no word ties nothing: the call it is of was not kept either.
    links.extend(links_of(batch.records()).into_iter().flatten());
    let unread_at = batch
        .unreadable()
        .iter()
        .filter_map(|input| Some((input.place()?.clone(), input.reason().to_owned())))
        .collect();
    Ok(Read {
        found,
        unread_at,
        links,
        made,
        sites,
        skills,
        worked,
        unfinished: batch.skipped().incomplete_lines(),
        without_id: batch.ignored().without_call_key(),
        error_responses: batch.ignored().error_responses(),
        gone: batch.skipped().files_gone(),
        blocks_passed_over: batch.tool_calls().blocks_passed_over,
        unused,
        unopened: batch.unopened().to_vec(),
    })
}
