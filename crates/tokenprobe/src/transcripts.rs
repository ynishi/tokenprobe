//! The session records of Claude Code as calls of the core.

use std::path::Path as FilePath;

use crate::reader::claude_code::TranscriptFiles;
use crate::reader::ports::{Place, SourceError, TranscriptSource, Unopened, Unused};
use tokenprobe_core::domain::received::Path;
use tokenprobe_core::domain::route::Link;
use tokenprobe_core::domain::words::Moment;

use crate::facts::{Found, found};
use crate::links::links_of;
use crate::tool_calls::links_of_tool_calls;

/// What was read below a path.
pub struct Read {
    /// The calls, and what could not be read.
    pub found: Found,
    /// The lines that could not be read, each with why. The ledger does not keep where they are.
    pub unread_at: Vec<(Place, String)>,
    /// What ties the calls of subagents to the rest.
    pub links: Vec<Link>,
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
    /// Values that could not be used, on calls that are kept.
    pub unused: Unused,
    /// Files and directories that could not be read.
    pub unopened: Vec<Unopened>,
}

/// Reads the records below a path.
pub fn read(path: &FilePath, at: Moment) -> Result<Read, SourceError> {
    let batch = TranscriptFiles::new(path).read()?;
    let found = found(batch.facts(), batch.unreadable(), Path::Record, at);
    let mut unused = batch.unused();
    unused.add(found.unused);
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
        unfinished: batch.skipped().incomplete_lines(),
        without_id: batch.ignored().without_call_key(),
        error_responses: batch.ignored().error_responses(),
        gone: batch.skipped().files_gone(),
        blocks_passed_over: batch.tool_calls().blocks_passed_over,
        unused,
        unopened: batch.unopened().to_vec(),
    })
}
