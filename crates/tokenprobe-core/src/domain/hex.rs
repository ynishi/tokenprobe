//! Bytes as lowercase hexadecimal text: the one place a digest or an id is
//! written that way.
//!
//! ```text
//! [0x0a, 0xff] --lower_hex--> "0aff"
//! ```
//!
//! Invariant: the text has two characters for each byte, from `0-9` and `a-f`,
//! and is made without a failure path: the two halves of a byte are digits below
//! 16.

/// The bytes as lowercase hexadecimal, two characters each.
pub fn lower_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .filter_map(|half| char::from_digit(u32::from(half), 16))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_byte_is_two_lowercase_digits() {
        assert_eq!(lower_hex(&[0x00, 0x0a, 0xff, 0x7e]), "000aff7e");
        assert_eq!(lower_hex(&[]), "");
    }
}
