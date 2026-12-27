//! The session records of Claude Code as calls of the core.

use std::path::Path as FilePath;

use crate::reader::claude_code::TranscriptFiles;
use crate::reader::ports::{SourceError, TranscriptSource};
use tokenprobe_core::domain::received::Path;
use tokenprobe_core::domain::route::Link;
use tokenprobe_core::domain::words::Moment;

use crate::facts::{Found, found};
use crate::links::links_of;
use crate::tool_calls::links_below;

/// What was read below a path.
pub struct Read {
    /// The calls, and what could not be read.
    pub found: Found,
    /// What ties the calls of subagents to the rest.
    pub links: Vec<Link>,
    /// The last lines of files that are still being written: the next import reads them.
    pub unfinished: u64,
}

/// Reads the records below a path.
pub fn read(path: &FilePath, at: Moment) -> Result<Read, SourceError> {
    let batch = TranscriptFiles::new(path).read()?;
    let found = found(batch.facts(), batch.unreadable(), Path::Record, at);
    let mut links = links_below(path).map_err(|source| SourceError::Io {
        context: format!("reading {} failed", path.display()),
        source,
    })?;
    // A link of an id that is no word ties nothing: the call it is of was not kept either.
    links.extend(links_of(batch.records()).into_iter().flatten());
    Ok(Read {
        found,
        links,
        unfinished: batch.skipped().incomplete_lines(),
    })
}
