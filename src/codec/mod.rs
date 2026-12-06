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
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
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
    }
}
