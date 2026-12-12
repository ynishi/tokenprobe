//! Bytes as lowercase hexadecimal text: the one place a digest or an id is
//! written that way, and the one place it is read back.
//!
//! ```text
//! [0x0a, 0xff] --lower_hex--> "0aff"
//! "0aff" --from_lower_hex::<2>--> Some([0x0a, 0xff])
//!                              \-> None    not exactly 4 characters of 0-9 and a-f
//! ```
//!
//! Invariants:
//!
//! - The text [`lower_hex`] makes has two characters for each byte, from `0-9`
//!   and `a-f`, and is made without a failure path: the two halves of a byte are
//!   digits below 16.
//! - [`from_lower_hex`] takes only what [`lower_hex`] makes of that many bytes:
//!   exactly twice as many characters, each from `0-9` and `a-f`. A capital
//!   letter is not lowered, so one value has one text.

/// The bytes as lowercase hexadecimal, two characters each.
pub fn lower_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .filter_map(|half| char::from_digit(u32::from(half), 16))
        .collect()
}

/// The `N` bytes that `text` writes in lowercase hexadecimal, or `None` when it
/// is not exactly `2 * N` characters from `0-9` and `a-f`.
pub fn from_lower_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if Some(text.len()) != N.checked_mul(2) {
        return None;
    }
    let mut bytes = [0_u8; N];
    let mut digits = text.bytes().map(digit_value);
    for slot in &mut bytes {
        let high = digits.next().flatten()?;
        let low = digits.next().flatten()?;
        *slot = (high << 4) | low;
    }
    Some(bytes)
}

/// The value of one lowercase hexadecimal digit.
fn digit_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_byte_is_two_lowercase_digits() {
        assert_eq!(lower_hex(&[0x00, 0x0a, 0xff, 0x7e]), "000aff7e");
        assert_eq!(lower_hex(&[]), "");
    }

    #[test]
    fn the_text_of_bytes_is_read_back_as_the_same_bytes() {
        assert_eq!(
            from_lower_hex::<4>("000aff7e"),
            Some([0x00, 0x0a, 0xff, 0x7e])
        );
        assert_eq!(from_lower_hex::<0>(""), Some([]));
        let every_byte: [u8; 256] =
            std::array::from_fn(|index| u8::try_from(index).expect("an index below 256"));
        assert_eq!(
            from_lower_hex::<256>(&lower_hex(&every_byte)),
            Some(every_byte)
        );
    }

    #[test]
    fn only_the_exact_length_of_lowercase_digits_is_read() {
        let cases = [
            ("a capital letter", "000AFF7E"),
            ("one character too few", "000aff7"),
            ("one character too many", "000aff7e0"),
            ("a character that is not a digit", "000aff7g"),
            ("a sign", "+00aff7e"),
            ("a space", "000a ff7"),
            ("multi-byte characters of the right byte length", "é0aff7e"),
            ("nothing", ""),
        ];
        for (name, text) in cases {
            assert_eq!(from_lower_hex::<4>(text), None, "{name}");
        }
    }
}
