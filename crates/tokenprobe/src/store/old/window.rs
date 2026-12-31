//! A look at a part of the ledger. One import wrote all it brought on one line, which can be most of
//! the ledger, so a line is read an entry at a time and not whole.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

use memchr::{memchr, memmem};

/// How much is read at once.
const ROOM: usize = 1 << 18;
/// The name of the member that holds the entries. It stands within the first bytes of a line.
const ENTRIES: &[u8] = b"\"entries\"";
/// How many bytes these are.
const HEAD: u64 = 512;

/// What comes next on a line.
pub(super) enum Next {
    /// An entry: where it is in what is held.
    Entry(Range<usize>),
    /// The end of the entries.
    End,
    /// Nothing that can be told apart.
    Broken,
}

/// Bytes of the ledger that follow each other.
pub(super) struct Window {
    file: File,
    /// Where in the ledger the first byte that is held is.
    start: u64,
    held: Vec<u8>,
    /// The first byte that was not come by yet.
    next: usize,
}

impl Window {
    pub fn at(file: File, start: u64) -> Window {
        Window {
            file,
            start,
            held: Vec::new(),
            next: 0,
        }
    }

    /// Where in the ledger the first byte that was not come by yet is.
    pub fn place(&self) -> u64 {
        self.start + self.next as u64
    }

    pub fn bytes(&self, of: Range<usize>) -> &[u8] {
        &self.held[of]
    }

    pub fn into_file(self) -> File {
        self.file
    }

    /// Goes to a place, and holds on to what is held of it.
    pub fn go(&mut self, place: u64) {
        let ahead = place.checked_sub(self.start);
        match ahead.and_then(|ahead| usize::try_from(ahead).ok()) {
            Some(next) if next <= self.held.len() => self.next = next,
            Some(_) | None => {
                self.start = place;
                self.held.clear();
                self.next = 0;
            }
        }
    }

    /// Holds more of the ledger, no further than `end`. False when there is no more.
    fn more(&mut self, end: u64) -> io::Result<bool> {
        if self.next >= ROOM {
            self.held.drain(..self.next);
            self.start += self.next as u64;
            self.next = 0;
        }
        let from = self.start + self.held.len() as u64;
        self.file.seek(SeekFrom::Start(from))?;
        let room = (ROOM as u64).min(end.saturating_sub(from));
        let read = (&mut self.file).take(room).read_to_end(&mut self.held)?;
        Ok(read > 0)
    }

    /// The place after the line that starts here; none when it has no line break yet.
    pub fn end_of_line(&mut self) -> io::Result<Option<u64>> {
        if self.next == self.held.len() {
            self.more(u64::MAX)?;
        }
        if let Some(at) = memchr(b'\n', &self.held[self.next..]) {
            return Ok(Some(self.place() + at as u64 + 1));
        }
        // The rest of a long line is looked through and not held.
        let mut from = self.start + self.held.len() as u64;
        self.file.seek(SeekFrom::Start(from))?;
        let mut part = vec![0; ROOM];
        loop {
            let read = self.file.read(&mut part)?;
            if read == 0 {
                return Ok(None);
            }
            if let Some(at) = memchr(b'\n', &part[..read]) {
                return Ok(Some(from + at as u64 + 1));
            }
            from += read as u64;
        }
    }

    /// What is held from here of the line that ends at `end`: more of the ledger can be held.
    fn line(&self, from: usize, end: u64) -> &[u8] {
        let end = usize::try_from(end - self.start).unwrap_or(usize::MAX);
        &self.held[from..end.min(self.held.len())]
    }

    /// Goes from the start of a line to its first entry. False when the line has none.
    pub fn open(&mut self, end: u64) -> io::Result<bool> {
        // What is held can end within the first bytes of the line.
        let head = end.min(self.place() + HEAD);
        while self.start + (self.held.len() as u64) < head {
            if !self.more(end)? {
                break;
            }
        }
        let line = self.line(self.next, end);
        let Some(at) = memmem::find(line, ENTRIES) else {
            return Ok(false);
        };
        let after = &line[at + ENTRIES.len()..];
        let Some(opens) = after.iter().position(|byte| *byte == b'[') else {
            return Ok(false);
        };
        let between = &after[..opens];
        if !between.iter().all(|byte| *byte == b':' || is_space(*byte)) {
            return Ok(false);
        }
        self.next += at + ENTRIES.len() + opens + 1;
        Ok(true)
    }

    /// The next entry of the line that ends at `end`, and goes past it. Whether it is JSON is for
    /// whoever reads it: an entry goes on until its first brace is closed.
    pub fn entry(&mut self, end: u64) -> io::Result<Next> {
        loop {
            let line = self.line(self.next, end);
            let between = line
                .iter()
                .take_while(|byte| **byte == b',' || is_space(**byte));
            let between = between.count();
            let first = line.get(between).copied();
            self.next += between;
            match first {
                Some(b'{') => break,
                Some(b']') => return Ok(Next::End),
                Some(_) => return Ok(Next::Broken),
                None if self.more(end)? => {}
                None => return Ok(Next::Broken),
            }
        }
        let (mut length, mut depth) = (0, 0_usize);
        let (mut in_text, mut escaped) = (false, false);
        loop {
            // The bytes before `next` can be let go of by `more`, so places are counted from it.
            for byte in self.line(self.next + length, end) {
                length += 1;
                match byte {
                    _ if escaped => escaped = false,
                    b'\\' if in_text => escaped = true,
                    b'"' => in_text = !in_text,
                    b'{' if !in_text => depth += 1,
                    b'}' if !in_text => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    let entry = self.next..self.next + length;
                    self.next = entry.end;
                    return Ok(Next::Entry(entry));
                }
            }
            if !self.more(end)? {
                return Ok(Next::Broken);
            }
        }
    }
}

fn is_space(byte: u8) -> bool {
    byte.is_ascii_whitespace()
}
