//! A file of lines that grows: what stands next in it, and how far it was read. It knows nothing of
//! what a line says.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read as _, Seek, SeekFrom};

/// How many of the bytes before the place that is read on from are compared with those read there.
const TAIL: usize = 1024;

/// What stands next in a file.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Piece<'b> {
    /// A line, without its line break.
    Line(&'b [u8]),
    /// The last piece, with no line break after it: it is still being written, and no line yet
    /// (ADR-132).
    Unfinished,
    End,
}

/// Reads the next piece into `into`, which holds it with its line break until the next one is read.
pub(super) fn next_piece<'b>(
    from: &mut impl BufRead,
    into: &'b mut Vec<u8>,
) -> io::Result<Piece<'b>> {
    into.clear();
    from.read_until(b'\n', into)?;
    Ok(match into.strip_suffix(b"\n") {
        Some(line) => Piece::Line(line.strip_suffix(b"\r").unwrap_or(line)),
        None if into.is_empty() => Piece::End,
        None => Piece::Unfinished,
    })
}

/// How far a file was read.
#[derive(Default)]
pub(super) struct ReadTo {
    /// Up to which byte: right after the last line.
    until: u64,
    /// The last bytes before that.
    tail: Vec<u8>,
    /// It ended with a line that was still being written.
    unfinished: bool,
}

impl ReadTo {
    /// Whether it ended with a line that was still being written, when all of it was read last.
    pub(super) fn is_unfinished(&self) -> bool {
        self.unfinished
    }

    /// Whether a file of this size goes on from what was read. It does not when it was cut short or
    /// written anew.
    pub(super) fn goes_on_in(&self, file: &mut File, size: u64) -> io::Result<bool> {
        if size < self.until {
            return Ok(false);
        }
        let mut tail = vec![0; self.tail.len()];
        file.seek(SeekFrom::Start(self.until - tail.len() as u64))?;
        match file.read_exact(&mut tail) {
            Ok(()) => Ok(tail == self.tail),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Reads the lines that are left of the file as far as `size`, and gives each to `take`; `go_on`
    /// is asked before each. Whether all of them are read.
    pub(super) fn read(
        &mut self,
        file: &mut File,
        size: u64,
        go_on: &mut dyn FnMut() -> bool,
        take: &mut dyn FnMut(&[u8]),
    ) -> io::Result<bool> {
        file.seek(SeekFrom::Start(self.until))?;
        // What is written meanwhile is found at the next look, by another size.
        let left = size.saturating_sub(self.until);
        let mut from = BufReader::new(file.take(left));
        let mut held = Vec::new();
        self.unfinished = loop {
            if !go_on() {
                return Ok(false);
            }
            match next_piece(&mut from, &mut held)? {
                Piece::Line(line) => take(line),
                Piece::Unfinished => break true,
                Piece::End => break false,
            }
            self.until += held.len() as u64;
            self.remember(&held);
        };
        Ok(true)
    }

    /// Keeps the last bytes that were read.
    fn remember(&mut self, read: &[u8]) {
        let last = &read[read.len().saturating_sub(TAIL)..];
        self.tail.extend_from_slice(last);
        let more = self.tail.len().saturating_sub(TAIL);
        self.tail.drain(..more);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_last_piece_with_no_line_break_is_no_line() {
        for (bytes, lines, unfinished) in [
            (&b""[..], vec![], false),
            (b"a", vec![], true),
            (b"a\n", vec![&b"a"[..]], false),
            (b"a\r\nb", vec![b"a"], true),
            (b"a\n\nb\n", vec![b"a", b"", b"b"], false),
        ] {
            let (mut from, mut held) = (bytes, Vec::new());
            let mut read = Vec::new();
            let is_unfinished = loop {
                match next_piece(&mut from, &mut held).expect("it is read") {
                    Piece::Line(line) => read.push(line.to_vec()),
                    Piece::Unfinished => break true,
                    Piece::End => break false,
                }
            };
            assert_eq!(read, lines, "{bytes:?}");
            assert_eq!(is_unfinished, unfinished, "{bytes:?}");
        }
    }

    /// Lines of no agent: what is read of a file, and from where, rests on its bytes alone.
    #[test]
    fn a_file_of_json_lines_is_read_on_from_the_last_whole_line() {
        let name = format!("tokenprobe_lines_{}.jsonl", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut read_to = ReadTo::default();
        let mut look = |text: &str| -> (bool, Vec<String>, bool) {
            fs::write(&path, text).expect("written");
            let mut file = File::open(&path).expect("opened");
            let size = text.len() as u64;
            let goes_on = read_to.goes_on_in(&mut file, size).expect("compared");
            if !goes_on {
                read_to = ReadTo::default();
            }
            let mut lines = Vec::new();
            let is_read = read_to
                .read(&mut file, size, &mut || true, &mut |line| {
                    lines.push(String::from_utf8_lossy(line).into_owned());
                })
                .expect("read");
            assert!(is_read);
            (goes_on, lines, read_to.is_unfinished())
        };
        let lines = |each: &[&str]| each.iter().map(|one| (*one).to_owned()).collect();
        for (text, goes_on, read, unfinished) in [
            ("{\"n\":1}\n{\"n\":", true, lines(&["{\"n\":1}"]), true),
            ("{\"n\":1}\n{\"n\":2}\n", true, lines(&["{\"n\":2}"]), false),
            // Of the same size and another.
            (
                "{\"n\":1}\n{\"n\":3}\n",
                false,
                lines(&["{\"n\":1}", "{\"n\":3}"]),
                false,
            ),
            // Cut short.
            ("{\"n\":1}\n", false, lines(&["{\"n\":1}"]), false),
        ] {
            let expected: (bool, Vec<String>, bool) = (goes_on, read, unfinished);
            assert_eq!(look(text), expected, "{text:?}");
        }
        fs::remove_file(path).expect("removed");
    }
}
