//! A record that is read on as it grows, and whether one is to be read at all. What its lines say is
//! asked of the adapter of its agent.

use std::fs::File;
use std::io;

use tokenprobe_core::domain::call::Unread;
use tokenprobe_core::domain::words::Moment;

use super::lines::ReadTo;
use super::{Found, Stamp};
use crate::adapters::Reading;
use crate::adapters::shared::found::Follow;
use crate::adapters::shared::read::Read;
use crate::adapters::shared::repos::Repos;
use crate::adapters::shared::unread::UnreadBefore;

/// Why a record is looked at.
#[derive(Clone, Copy, Debug)]
pub enum Why {
    /// Something of its session came.
    Came,
    /// This `listen` started. Records are followed for its ledger since then.
    Started { since: Moment },
}

/// Whether there is something of a record to take in, by how it stood when all of it was.
pub fn is_to_read(mark: Option<Stamp>, now: Stamp, why: Why) -> bool {
    match (mark, why) {
        (Some(mark), Why::Came | Why::Started { .. }) => mark != now,
        // Also what the session was before.
        (None, Why::Came) => true,
        (None, Why::Started { since }) => since <= now.modified,
    }
}

/// A record that is read on as it grows.
#[derive(Default)]
pub struct Following {
    part: Option<Part>,
}

/// What came of reading on.
pub enum ReadOn {
    /// All the record says as it stood at the stamp it was found with.
    Told(Box<Read>),
    /// What its lines are read by, beside it, is not there yet. No line was read.
    NotReady,
    /// The record is there no more.
    Gone,
    /// It was to stop.
    Stopped,
}

impl Following {
    /// One of which nothing is read.
    pub fn begun() -> Following {
        Following::default()
    }

    /// Reads the lines added since, and tells all there are. `at` is the time it is read, `unread` what
    /// could not be read before; `go_on` is asked before each line. What was read stays when it fails
    /// or stops, and is not read again.
    pub fn read_on(
        &mut self,
        found: &Found,
        at: Moment,
        repos: &Repos,
        unread: &[Unread],
        go_on: &mut dyn FnMut() -> bool,
    ) -> io::Result<ReadOn> {
        if let Some(part) = &self.part
            && part.stands_at == Some(found.stamp)
        {
            return Ok(part.told());
        }
        let mut file = match File::open(&found.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.part = None;
                return Ok(ReadOn::Gone);
            }
            Err(error) => return Err(error),
        };
        let goes_on = match &self.part {
            Some(part) => part.goes_on_in(&mut file, found)?,
            None => false,
        };
        let part = match self.part.take().filter(|_| goes_on) {
            Some(part) => part,
            None => match Part::begun(found)? {
                Some(part) => part,
                None => return Ok(ReadOn::NotReady),
            },
        };
        let part = self.part.insert(part);
        let before = UnreadBefore::of(unread);
        let is_read = part.read(&mut file, found.stamp, go_on, &mut |reading, line| {
            reading.line(line, at, repos, &before);
        })?;
        Ok(if is_read {
            part.told()
        } else {
            ReadOn::Stopped
        })
    }
}

/// The lines of a record that were read.
struct Part {
    reading: Reading,
    read_to: ReadTo,
    /// What it rested on beside them when it was begun.
    beside: Option<i64>,
    /// How the record stood when the last of its lines then was read; none while some are not.
    stands_at: Option<Stamp>,
}

impl Part {
    /// None of the lines yet. None at all when what they are read by is not there.
    fn begun(found: &Found) -> io::Result<Option<Part>> {
        let reading = found.of.agent.reading_on(&found.path)?;
        Ok(reading.map(|reading| Part {
            reading,
            read_to: ReadTo::default(),
            beside: found.stamp.beside,
            stands_at: None,
        }))
    }

    /// Whether the file goes on from what was read. It does not when it was cut short or written anew,
    /// or when what its lines are read by beside them was.
    fn goes_on_in(&self, file: &mut File, found: &Found) -> io::Result<bool> {
        let is_read_by = matches!(&found.follow, Follow::Run(rests) if rests.is_read_by);
        if is_read_by && self.beside != found.stamp.beside {
            return Ok(false);
        }
        self.read_to.goes_on_in(file, found.stamp.size)
    }

    /// Reads the lines that are left of the file as it stood. Whether all of them are read.
    fn read(
        &mut self,
        file: &mut File,
        stood: Stamp,
        go_on: &mut dyn FnMut() -> bool,
        take: &mut dyn FnMut(&mut Reading, &[u8]),
    ) -> io::Result<bool> {
        self.stands_at = None;
        let reading = &mut self.reading;
        let is_read = self
            .read_to
            .read(file, stood.size, go_on, &mut |line| take(reading, line))?;
        if is_read {
            self.stands_at = Some(stood);
        }
        Ok(is_read)
    }

    fn told(&self) -> ReadOn {
        ReadOn::Told(Box::new(Read {
            unfinished: self.read_to.is_unfinished(),
            ..self.reading.told()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_read_when_it_stands_otherwise_than_it_was_read() {
        let stamp = |size, modified, beside| Stamp {
            size,
            modified: Moment::at(modified),
            beside: Some(beside),
        };
        let now = stamp(5, 50, 1);
        let started = |since| Why::Started {
            since: Moment::at(since),
        };
        for (mark, why, expected) in [
            (Some(now), Why::Came, false),
            (Some(now), started(0), false),
            (Some(stamp(4, 50, 1)), Why::Came, true),
            (Some(stamp(5, 49, 1)), started(90), true),
            (Some(stamp(5, 50, 0)), started(90), true),
            (None, Why::Came, true),
            (None, started(50), true),
            (None, started(51), false),
        ] {
            assert_eq!(is_to_read(mark, now, why), expected, "{mark:?} {why:?}");
        }
    }
}
