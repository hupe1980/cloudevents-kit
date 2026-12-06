//! Media types (RFC 2045 §5.1, RFC 9110 §8.3.1): validation, JSON detection and the
//! CloudEvents mode a content type selects.

fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn is_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(is_tchar)
}

/// `type "/" subtype *( OWS ";" OWS parameter )`, where a parameter value is a token or
/// a quoted string.
pub(crate) fn is_valid(s: &str) -> bool {
    // A header reader trims the field's outer whitespace; a value must not need it.
    if s.starts_with([' ', '\t']) || s.ends_with([' ', '\t']) {
        return false;
    }
    let mut parts = s.split(';');
    let essence = parts.next().unwrap_or("").trim_end_matches([' ', '\t']);
    let Some((ty, sub)) = essence.split_once('/') else { return false };
    if !is_token(ty) || !is_token(sub) {
        return false;
    }
    let mut rest = s.get(essence.len()..).unwrap_or("");
    while let Some(after) = rest.trim_start_matches([' ', '\t']).strip_prefix(';') {
        let after = after.trim_start_matches([' ', '\t']);
        if after.is_empty() {
            return true; // a trailing ";" is tolerated by RFC 9110's grammar
        }
        let Some((name, value)) = after.split_once('=') else { return false };
        if !is_token(name) {
            return false;
        }
        let consumed = if let Some(q) = value.strip_prefix('"') {
            let mut end = None;
            let mut escaped = false;
            for (i, b) in q.bytes().enumerate() {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    end = Some(i);
                    break;
                } else if b < 0x20 && b != b'\t' || b == 0x7f {
                    return false;
                }
            }
            let Some(end) = end else { return false };
            end + 2
        } else {
            let n = value.bytes().take_while(|&b| is_tchar(b)).count();
            if n == 0 {
                return false;
            }
            n
        };
        rest = value.get(consumed..).unwrap_or("");
    }
    rest.trim_matches([' ', '\t']).is_empty()
}

/// The `type/subtype` part, without parameters and surrounding whitespace.
fn essence(s: &str) -> &str {
    s.split(';').next().unwrap_or("").trim_matches([' ', '\t'])
}

/// Whether a media type declares JSON: subtype `json` or a `+json` suffix [JSON §3.1].
pub(crate) fn is_json(s: &str) -> bool {
    let Some((_, sub)) = essence(s).split_once('/') else { return false };
    sub.eq_ignore_ascii_case("json")
        || sub.len() > 5 && sub.get(sub.len() - 5..).is_some_and(|t| t.eq_ignore_ascii_case("+json"))
}

/// What a content type says about the CloudEvents mode [HTTP §3], [KAFKA §2.3].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `application/cloudevents-batch[+fmt]`.
    Batch { json: bool },
    /// `application/cloudevents[+fmt]`.
    Structured { json: bool },
    /// Anything else: the content type is the data's.
    Binary,
}

pub(crate) fn mode(content_type: &str) -> Mode {
    let e = essence(content_type);
    let lower = |prefix: &str| {
        e.len() >= prefix.len() && e.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix))
    };
    let format_is_json = |rest: &str| rest.is_empty() || rest.eq_ignore_ascii_case("+json");
    // Batch first: "application/cloudevents" is also a prefix of the batch type.
    for (prefix, batch) in [("application/cloudevents-batch", true), ("application/cloudevents", false)] {
        if lower(prefix) {
            let rest = e.get(prefix.len()..).unwrap_or("");
            if rest.is_empty() || rest.starts_with('+') {
                let json = format_is_json(rest);
                return if batch { Mode::Batch { json } } else { Mode::Structured { json } };
            }
        }
    }
    Mode::Binary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid() {
        for ok in [
            "application/json",
            "text/plain; charset=utf-8",
            "application/vnd.x+json;charset=\"utf-8\"",
            "multipart/mixed; boundary=\"a b\"; x=y",
            "Application/JSON",
        ] {
            assert!(is_valid(ok), "{ok}");
        }
        for bad in [
            "",
            "json",
            "/json",
            "text/",
            "text/plain; charset",
            "text plain/x",
            "text/plain; a=\"b",
            "text/plain\r\n",
        ] {
            assert!(!is_valid(bad), "{bad:?}");
        }
    }

    #[test]
    fn json_detection() {
        assert!(is_json("application/json"));
        assert!(is_json("text/json"));
        assert!(is_json("application/vnd.x+json; charset=utf-8"));
        assert!(is_json("APPLICATION/JSON"));
        assert!(!is_json("application/jsonx"));
        assert!(!is_json("application/xml"));
        assert!(!is_json("application/+json"));
    }

    #[test]
    fn modes() {
        assert_eq!(mode("application/cloudevents+json"), Mode::Structured { json: true });
        assert_eq!(mode("APPLICATION/CloudEvents+JSON; charset=utf-8"), Mode::Structured { json: true });
        assert_eq!(mode("application/cloudevents"), Mode::Structured { json: true });
        assert_eq!(mode("application/cloudevents+avro"), Mode::Structured { json: false });
        assert_eq!(mode("application/cloudevents-batch+json"), Mode::Batch { json: true });
        assert_eq!(mode("application/cloudeventsfoo"), Mode::Binary);
        assert_eq!(mode("application/json"), Mode::Binary);
    }
}
