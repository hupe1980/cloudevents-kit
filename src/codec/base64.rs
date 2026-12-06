//! Base64, RFC 4648 §4, with padding (§3.2), the CloudEvents Binary encoding.

use alloc::string::String;
#[cfg(feature = "json")]
use alloc::vec::Vec;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The length of the encoding of `n` bytes.
pub(crate) fn encoded_len(n: usize) -> usize {
    n.div_ceil(3) * 4
}

/// Character `i` of the encoding of `bytes`, computed without encoding the rest; `None`
/// past the end.
pub(crate) fn char_at(bytes: &[u8], i: usize) -> Option<u8> {
    let group = i / 4;
    let start = group * 3;
    let chunk = bytes.get(start..)?;
    if chunk.is_empty() {
        return None;
    }
    let b0 = chunk.first().copied().unwrap_or(0);
    let b1 = chunk.get(1).copied();
    let b2 = chunk.get(2).copied();
    let n = (u32::from(b0) << 16) | (u32::from(b1.unwrap_or(0)) << 8) | u32::from(b2.unwrap_or(0));
    let sextet = |k: u32| ALPHABET.get(((n >> k) & 63) as usize).copied();
    match i % 4 {
        0 => sextet(18),
        1 => sextet(12),
        2 => {
            if b1.is_some() {
                sextet(6)
            } else {
                Some(b'=')
            }
        }
        _ => {
            if b2.is_some() {
                sextet(0)
            } else {
                Some(b'=')
            }
        }
    }
}

/// Encodes with padding.
pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(encoded_len(bytes.len()));
    for i in 0..encoded_len(bytes.len()) {
        if let Some(c) = char_at(bytes, i) {
            out.push(char::from(c));
        }
    }
    out
}

#[cfg(feature = "json")]
fn value(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some(u32::from(c - b'A')),
        b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(feature = "json")]
/// Decodes padded Base64. Refuses a length that is not a multiple of four, characters
/// outside the alphabet, padding anywhere but the end, and whitespace.
pub(crate) fn decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let groups = bytes.len() / 4;
    for (g, chunk) in bytes.chunks_exact(4).enumerate() {
        let last = g + 1 == groups;
        let [q0, q1, q2, q3] = <[u8; 4]>::try_from(chunk).ok()?;
        let high = (value(q0)? << 18) | (value(q1)? << 12);
        let (n, len) = match (q2, q3) {
            // Pad bits MUST be zero, so each byte string has one encoding [RFC 4648 §3.5].
            (b'=', b'=') if last && high.trailing_zeros() >= 16 => (high, 1),
            (q2, b'=') if last && value(q2)?.trailing_zeros() >= 2 => (high | (value(q2)? << 6), 2),
            (q2, q3) => (high | (value(q2)? << 6) | value(q3)?, 3),
        };
        let [_, x, y, z] = n.to_be_bytes();
        out.extend_from_slice([x, y, z].get(..len)?);
    }
    Some(out)
}

#[cfg(all(test, feature = "json"))]
mod tests {
    use super::*;

    #[test]
    fn rfc4648_vectors() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(raw.as_bytes()), enc);
            assert_eq!(decode(enc).as_deref(), Some(raw.as_bytes()));
        }
    }

    #[test]
    fn strict() {
        for bad in ["Zg", "Zg=", "Z===", "Zm9v YmFy", "Zg==Zg==", "Zm9!", "=Zm9", "Zh==", "Zm9=", "Zm9vYh=="]
        {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
