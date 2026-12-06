//! RFC 3986 URI-reference (§4.1) and absolute URI (§4.3) validation. ASCII only: an IRI
//! is not a URI.

fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

fn is_sub_delim(b: u8) -> bool {
    matches!(b, b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=')
}

/// Whether `s` consists of `allowed` bytes and well-formed `%XX` triplets.
fn chars_ok(s: &[u8], allowed: impl Fn(u8) -> bool) -> bool {
    let mut i = s.iter();
    while let Some(&b) = i.next() {
        if b == b'%' {
            let ok = matches!((i.next(), i.next()), (Some(h), Some(l)) if h.is_ascii_hexdigit() && l.is_ascii_hexdigit());
            if !ok {
                return false;
            }
        } else if !allowed(b) {
            return false;
        }
    }
    true
}

fn is_pchar(b: u8) -> bool {
    is_unreserved(b) || is_sub_delim(b) || b == b':' || b == b'@'
}

fn is_scheme(s: &[u8]) -> bool {
    match s.split_first() {
        Some((first, rest)) => {
            first.is_ascii_alphabetic()
                && rest.iter().all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        }
        None => false,
    }
}

fn is_ipv4(s: &[u8]) -> bool {
    let mut parts = 0;
    for part in s.split(|&b| b == b'.') {
        parts += 1;
        let ok = match part {
            [d] | [b'1'..=b'9', d] => d.is_ascii_digit(),
            [b'1', d, e] => d.is_ascii_digit() && e.is_ascii_digit(),
            [b'2', b'0'..=b'4', e] => e.is_ascii_digit(),
            [b'2', b'5', b'0'..=b'5'] => true,
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    parts == 4
}

fn is_h16(s: &[u8]) -> bool {
    (1..=4).contains(&s.len()) && s.iter().all(u8::is_ascii_hexdigit)
}

/// RFC 3986 §3.2.2 `IPv6address`.
fn is_ipv6(s: &[u8]) -> bool {
    // Split at "::" at most once.
    let pos = s.windows(2).position(|w| w == b"::");
    let (head, tail, compressed) = match pos {
        Some(p) => (s.get(..p).unwrap_or(&[]), s.get(p + 2..).unwrap_or(&[]), true),
        None => (s, &[][..], false),
    };
    if compressed && tail.windows(2).any(|w| w == b"::") {
        return false;
    }
    // Count 16-bit pieces; an IPv4 tail counts two and must come last.
    let count = |part: &[u8], may_end_v4: bool| -> Option<usize> {
        if part.is_empty() {
            return Some(0);
        }
        let groups: alloc::vec::Vec<&[u8]> = part.split(|&b| b == b':').collect();
        let mut n = 0;
        let last = groups.len() - 1;
        for (i, g) in groups.iter().enumerate() {
            if i == last && may_end_v4 && g.contains(&b'.') {
                if !is_ipv4(g) {
                    return None;
                }
                n += 2;
            } else if is_h16(g) {
                n += 1;
            } else {
                return None;
            }
        }
        Some(n)
    };
    if compressed {
        let (Some(h), Some(t)) = (count(head, false), count(tail, true)) else { return false };
        h + t <= 7
    } else {
        count(head, true) == Some(8)
    }
}

/// RFC 3986 §3.2.2 `IP-literal` content (without brackets).
fn is_ip_literal(s: &[u8]) -> bool {
    if let [b'v' | b'V', rest @ ..] = s {
        // IPvFuture = "v" 1*HEXDIG "." 1*( unreserved / sub-delims / ":" )
        let Some(dot) = rest.iter().position(|&b| b == b'.') else { return false };
        let (ver, addr) = (rest.get(..dot).unwrap_or(&[]), rest.get(dot + 1..).unwrap_or(&[]));
        return !ver.is_empty()
            && ver.iter().all(u8::is_ascii_hexdigit)
            && !addr.is_empty()
            && addr.iter().all(|&b| is_unreserved(b) || is_sub_delim(b) || b == b':');
    }
    is_ipv6(s)
}

/// RFC 3986 §3.2 `authority`.
fn is_authority(a: &[u8]) -> bool {
    let (userinfo, hostport) = match a.iter().rposition(|&b| b == b'@') {
        Some(p) => (Some(a.get(..p).unwrap_or(&[])), a.get(p + 1..).unwrap_or(&[])),
        None => (None, a),
    };
    if userinfo.is_some_and(|u| !chars_ok(u, |b| is_unreserved(b) || is_sub_delim(b) || b == b':')) {
        return false;
    }
    let (host, port) = if let [b'[', rest @ ..] = hostport {
        let Some(close) = rest.iter().position(|&b| b == b']') else { return false };
        if !is_ip_literal(rest.get(..close).unwrap_or(&[])) {
            return false;
        }
        match rest.get(close + 1..).unwrap_or(&[]) {
            [] => (&[][..], None),
            [b':', port @ ..] => (&[][..], Some(port)),
            _ => return false,
        }
    } else {
        match hostport.iter().rposition(|&b| b == b':') {
            Some(p) => (hostport.get(..p).unwrap_or(&[]), Some(hostport.get(p + 1..).unwrap_or(&[]))),
            None => (hostport, None),
        }
    };
    // reg-name (which also covers IPv4address).
    chars_ok(host, |b| is_unreserved(b) || is_sub_delim(b))
        && port.is_none_or(|p| p.iter().all(u8::is_ascii_digit))
}

fn is_path(p: &[u8]) -> bool {
    chars_ok(p, |b| is_pchar(b) || b == b'/')
}

/// Splits off `?query` and `#fragment` and checks them; returns the part before.
fn split_query_fragment(s: &[u8]) -> Option<(&[u8], bool)> {
    let (rest, fragment) = match s.iter().position(|&b| b == b'#') {
        Some(p) => (s.get(..p)?, Some(s.get(p + 1..)?)),
        None => (s, None),
    };
    let (rest, query) = match rest.iter().position(|&b| b == b'?') {
        Some(p) => (rest.get(..p)?, Some(rest.get(p + 1..)?)),
        None => (rest, None),
    };
    let tail_ok = |t: &[u8]| chars_ok(t, |b| is_pchar(b) || b == b'/' || b == b'?');
    if !query.is_none_or(tail_ok) || !fragment.is_none_or(tail_ok) {
        return None;
    }
    Some((rest, fragment.is_some()))
}

/// `hier-part` or `relative-part`: `//authority path-abempty` or a path.
fn is_hier_part(s: &[u8]) -> bool {
    if let [b'/', b'/', rest @ ..] = s {
        let end = rest.iter().position(|&b| b == b'/').unwrap_or(rest.len());
        let (authority, path) = (rest.get(..end).unwrap_or(&[]), rest.get(end..).unwrap_or(&[]));
        is_authority(authority) && is_path(path)
    } else {
        is_path(s)
    }
}

/// Parsed shape: whether a scheme is present and whether a fragment is.
fn parse(s: &str) -> Option<(bool, bool)> {
    let (rest, has_fragment) = split_query_fragment(s.as_bytes())?;
    let first_segment_end = rest.iter().position(|&b| b == b'/').unwrap_or(rest.len());
    let first = rest.get(..first_segment_end)?;
    match first.iter().position(|&b| b == b':') {
        Some(colon) => {
            // A colon in the first segment: it must end a valid scheme (§4.2: a
            // relative reference's first segment cannot contain one).
            if !is_scheme(rest.get(..colon)?) {
                return None;
            }
            is_hier_part(rest.get(colon + 1..)?).then_some((true, has_fragment))
        }
        None => is_hier_part(rest).then_some((false, has_fragment)),
    }
}

/// RFC 3986 §4.1 `URI-reference`.
pub(crate) fn is_uri_reference(s: &str) -> bool {
    parse(s).is_some()
}

/// RFC 3986 §4.3 `absolute-URI`: a scheme and no fragment.
pub(crate) fn is_absolute_uri(s: &str) -> bool {
    matches!(parse(s), Some((true, false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references() {
        for ok in [
            "",
            "/sensors/tn-1",
            "https://github.com/cloudevents",
            "mailto:cncf-wg-serverless@lists.cncf.io",
            "urn:uuid:6e8bc430-9c3a-11d9-9669-0800200c9a66",
            "cloudevents/spec/pull/123",
            "/",
            "?q=1",
            "#frag",
            "http://[::1]:8080/x",
            "http://[2001:db8::7]/c=GB?objectClass?one",
            "http://[::ffff:192.0.2.1]/",
            "http://[v7.fe80::abcd]/",
            "http://user:pw@example.com:/p%20q",
            "foo://example.com:8042/over/there?name=ferret#nose",
            "./this:that",
            "//example.com",
        ] {
            assert!(is_uri_reference(ok), "{ok}");
        }
        for bad in [
            "a b",
            "http://[",
            "http://[::1",
            "http://[1:2:3:4:5:6:7:8:9]/",
            "http://[::1::2]/",
            "1a:b",
            "this:that:/x y",
            "%zz",
            "http://exa mple.com",
            "http://host:12a/",
            "ä",
            "a#b#c",
            "http://example.com/\u{7f}",
        ] {
            assert!(!is_uri_reference(bad), "{bad}");
        }
    }

    #[test]
    fn absolute() {
        assert!(is_absolute_uri("https://example.com/schema.json"));
        assert!(is_absolute_uri("urn:example:schema"));
        assert!(!is_absolute_uri("/schema.json"));
        assert!(!is_absolute_uri("https://example.com/schema.json#/defs/a"));
    }
}
