//! HTTP header values [HTTP §3.1.3.2]: RFC 8187 percent-encoding of UTF-8.

use alloc::{string::String, vec::Vec};
use core::fmt::Write;

/// Encodes with the CloudEvents 1.0.2 set: every byte outside U+0021–U+007E, and space,
/// `"` and `%`, as `%XX` with upper-case hex. The result is visible ASCII only, valid
/// under both the 1.0.2 and the 1.0.3 text, and can never split a header.
pub(crate) fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &b in value.as_bytes() {
        if (0x21..=0x7e).contains(&b) && b != b'"' && b != b'%' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decodes a header value: unencoded outer whitespace trimmed, one double-quoted
/// string unquoted, `%XX` in either case decoded, and the result required to be UTF-8
/// (so overlong forms such as `%C0%A0` are refused).
pub(crate) fn decode(raw: &[u8]) -> Result<String, &'static str> {
    let trimmed = trim(raw);
    let unquoted;
    let bytes = match trimmed {
        [b'"', inner @ .., b'"'] => {
            unquoted = unquote(inner)?;
            unquoted.as_slice()
        }
        other => other,
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut iter = bytes.iter();
    while let Some(&b) = iter.next() {
        if b == b'%' {
            let hi = iter.next().and_then(|&h| hex(h));
            let lo = iter.next().and_then(|&l| hex(l));
            match (hi, lo) {
                (Some(h), Some(l)) => out.push((h << 4) | l),
                _ => return Err("has a `%` not followed by two hex digits [HTTP §3.1.3.2]"),
            }
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).map_err(|_| "is not valid UTF-8 after percent-decoding [HTTP §3.1.3.2]")
}

/// [`decode`] taking ownership: a value with nothing to decode (no `%`, no quotes, no
/// outer whitespace) becomes the `String` without a copy.
pub(crate) fn decode_owned(raw: Vec<u8>) -> Result<String, &'static str> {
    let plain = !raw.iter().any(|&b| b == b'%' || b == b'"')
        && !matches!(raw.first(), Some(b' ' | b'\t'))
        && !matches!(raw.last(), Some(b' ' | b'\t'));
    if plain {
        String::from_utf8(raw).map_err(|_| "is not valid UTF-8 after percent-decoding [HTTP §3.1.3.2]")
    } else {
        decode(&raw)
    }
}

fn trim(mut b: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] = b {
        b = rest;
    }
    while let [rest @ .., b' ' | b'\t'] = b {
        b = rest;
    }
    b
}

/// The content of an HTTP quoted-string (RFC 9110 §5.6.4) without its quotes.
fn unquote(inner: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity(inner.len());
    let mut iter = inner.iter();
    while let Some(&b) = iter.next() {
        match b {
            b'\\' => match iter.next() {
                Some(&next) => out.push(next),
                None => return Err("ends a quoted string with a lone backslash [RFC 9110 §5.6.4]"),
            },
            b'"' => return Err("has a quote inside a quoted string [RFC 9110 §5.6.4]"),
            other => out.push(other),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_example() {
        // [HTTP §3.1.3.2]: "Euro € 😀" → "Euro%20%E2%82%AC%20%F0%9F%98%80".
        assert_eq!(encode("Euro € 😀"), "Euro%20%E2%82%AC%20%F0%9F%98%80");
        assert_eq!(decode(b"Euro%20%E2%82%AC%20%F0%9F%98%80").as_deref(), Ok("Euro € 😀"));
    }

    #[test]
    fn encode_never_emits_controls_or_quotes() {
        let s = encode("a\r\nb\"c%d\0 ");
        assert_eq!(s, "a%0D%0Ab%22c%25d%00%20");
    }

    #[test]
    fn decode_rules() {
        assert_eq!(decode(b"%e2%82%ac").as_deref(), Ok("€"));
        assert_eq!(decode(b"%41bc").as_deref(), Ok("Abc"));
        assert_eq!(decode(b"  x y \t").as_deref(), Ok("x y"));
        assert_eq!(decode(b"\"a \\\"b\\\" c\"").as_deref(), Ok("a \"b\" c"));
        assert!(decode(b"%C0%A0").is_err());
        assert!(decode(b"%ZZ").is_err());
        assert!(decode(b"%4").is_err());
        assert!(decode(b"\"a\"b\"").is_err());
        assert!(decode(&[0xff]).is_err());
        for raw in [&b"plain"[..], b" x ", b"%41", b"\"q\"", b"a\tb", &[0xff]] {
            assert_eq!(decode_owned(raw.to_vec()), decode(raw), "{raw:?}");
        }
    }
}
