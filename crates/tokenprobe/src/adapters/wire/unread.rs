//! An input that cannot be read, as it is kept: the digest and the size of its bytes, and why. It is
//! kept the same way whichever adapter met it.

use sha2::{Digest as _, Sha256};
use tokenprobe_core::domain::call::{Path, Unread};
use tokenprobe_core::domain::words::{Digest, MOST_BYTES, Moment, NotAWord, Reason};

/// The input of these bytes, met at `at`. The reason is the one given, cut to what a word may hold,
/// and never quotes the input.
pub(crate) fn input(bytes: &[u8], why: &str, path: Path, at: Moment) -> Option<Unread> {
    // A digest is a word, and so is every reason the readers give.
    let (Ok(digest), Ok(why)) = (digest_of(bytes), Reason::new(shortened(why))) else {
        return None;
    };
    Some(Unread {
        digest,
        size: size_of(bytes),
        path,
        why,
        at,
    })
}

/// The name an input that cannot be read is kept by.
pub(crate) fn digest_of(bytes: &[u8]) -> Result<Digest, NotAWord> {
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Digest::new(&digest)
}

pub(crate) fn size_of(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

/// The start of a text that is no longer than a word may be.
fn shortened(text: &str) -> &str {
    let mut end = text.len().min(MOST_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
