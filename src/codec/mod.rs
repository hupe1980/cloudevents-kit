//! Hand-written codecs for the CloudEvents type system. Each is small, specified, fuzzed
//! through the public parsers and compared with a maintained crate in `oracles/`.

pub(crate) mod base64;
pub(crate) mod media;
pub(crate) mod percent;
pub(crate) mod rfc3339;
pub(crate) mod uri;

use alloc::string::String;
use core::fmt::Write;

/// Appends `s` as a JSON string literal (RFC 8259 §7): quotes, backslash and control
/// characters escaped, everything else as UTF-8.
pub(crate) fn push_json_string(out: &mut String, s: &str) {
    out.reserve(s.len() + 2);
    out.push('"');
    // Escapes are ASCII, so every split falls on a character boundary; text between
    // them is copied as one run.
    let mut start = 0;
    for (i, b) in s.bytes().enumerate() {
        let escape = match b {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            0..0x20 => "",
            _ => continue,
        };
        out.push_str(s.get(start..i).unwrap_or_default());
        if escape.is_empty() {
            let _ = write!(out, "\\u{b:04x}");
        } else {
            out.push_str(escape);
        }
        start = i + 1;
    }
    out.push_str(s.get(start..).unwrap_or_default());
    out.push('"');
}

/// The decimal text of `n` in `buf`, without allocating.
pub(crate) fn int_text(n: i32, buf: &mut [u8; 11]) -> &str {
    let mut v = n.unsigned_abs();
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            // `v % 10` is below 10, so the cast cannot truncate.
            #[allow(clippy::cast_possible_truncation)]
            let digit = (v % 10) as u8;
            *slot = b'0' + digit;
        }
        v /= 10;
        if v == 0 {
            break;
        }
    }
    if n < 0 {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'-';
        }
    }
    buf.get(i..).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ints() {
        let mut b = [0; 11];
        for n in [0, 7, -7, 42, i32::MAX, i32::MIN] {
            assert_eq!(int_text(n, &mut b), alloc::format!("{n}"));
        }
    }

    #[test]
    fn json_strings() {
        let mut s = String::new();
        push_json_string(&mut s, "a\"b\\c\n\u{1}é");
        assert_eq!(s, "\"a\\\"b\\\\c\\n\\u0001é\"");
        // Every control character, escapes at both ends and between multi-byte runs:
        // serde_json reads back the original text.
        let mut text: String = (0u8..0x20).map(char::from).collect();
        text.push_str("\"€😀\\x\u{7f}\u{fdd0}\"");
        for t in [text.as_str(), "", "plain", "\"", "é\n"] {
            let mut out = String::new();
            push_json_string(&mut out, t);
            assert_eq!(serde_json::from_str::<String>(&out).ok().as_deref(), Some(t), "{out}");
        }
    }
}
