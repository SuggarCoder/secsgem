//! JIS X 0201 codec required for the JIS-8 SECS string type.
//!
//! The mapping is the identity for all 256 byte values, except:
//!
//! * `0x5C` maps to `U+00A5` (Yen sign)
//! * `0x7E` maps to `U+203E` (Overline)
//! * `0xA1..=0xDF` map to the halfwidth katakana block `U+FF61..=U+FF9F`

use crate::{Error, Result};

/// Decode a single JIS-8 byte to a character.
pub fn decode_byte(byte: u8) -> char {
    match byte {
        0x5C => '\u{00A5}',
        0x7E => '\u{203E}',
        0xA1..=0xDF => char::from_u32(u32::from(byte) + 0xFEC0).expect("valid katakana"),
        other => char::from(other),
    }
}

/// Encode a single character to a JIS-8 byte.
pub fn encode_char(ch: char) -> Option<u8> {
    let code = u32::from(ch);
    match code {
        0x00A5 => Some(0x5C),
        0x203E => Some(0x7E),
        0xFF61..=0xFF9F => u8::try_from(code - 0xFEC0).ok(),
        0x5C | 0x7E | 0xA1..=0xDF => None,
        0..=0xFF => u8::try_from(code).ok(),
        _ => None,
    }
}

/// Decode JIS-8 bytes to a string.
pub fn decode(data: &[u8]) -> String {
    data.iter().map(|b| decode_byte(*b)).collect()
}

/// Encode a string to JIS-8 bytes.
///
/// # Errors
/// Returns a value error if a character can't be represented in JIS-8.
pub fn encode(text: &str) -> Result<Vec<u8>> {
    text.chars()
        .enumerate()
        .map(|(pos, ch)| {
            encode_char(ch).ok_or_else(|| {
                Error::Value(format!(
                    "'jis_8' codec can't encode character {ch:?} in position {pos}"
                ))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_bytes() {
        let data: Vec<u8> = (0..=255).collect();
        assert_eq!(encode(&decode(&data)).unwrap(), data);
    }

    #[test]
    fn special_chars() {
        assert_eq!(decode(b"\\~"), "\u{00A5}\u{203E}");
        assert!(encode("\\").is_err());
        assert_eq!(encode("\u{FF61}").unwrap(), vec![0xA1]);
    }
}
