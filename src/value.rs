//! The CloudEvents type system [CE §Type System].

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{cmp::Ordering, fmt, hash};

use crate::{
    Refusal,
    codec::{base64, int_text, rfc3339, uri},
};

/// One attribute value, typed by the CloudEvents type system [CE §Type System].
///
/// Values read from the wire keep the type their format can carry: in JSON a number is
/// an `Integer` and a boolean a `Boolean`, everything else a `String`, since the type of
/// a string cannot be inferred [JSON §2.2]; in binary-mode headers every value is a
/// `String`. Typed accessors (`Event::deprecation`, `Event::dataref`) parse strings
/// where their extension defines another type. Two events compare attributes by their
/// canonical string, so a value survives a trip through any format.
///
/// A `Value` built by hand is checked when the event is built: a `Uri` must be an
/// absolute URI, a `String` must avoid the forbidden code points.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Value {
    /// `true` or `false`.
    Boolean(bool),
    /// A 32-bit signed integer.
    Integer(i32),
    /// Unicode text without control characters, noncharacters or surrogates.
    String(Box<str>),
    /// Bytes; Base64 in text formats.
    Binary(Box<[u8]>),
    /// An absolute URI, RFC 3986 §4.3.
    Uri(Box<str>),
    /// A URI-reference, RFC 3986 §4.1.
    UriRef(Box<str>),
    /// An RFC 3339 timestamp.
    Timestamp(Timestamp),
}

impl Value {
    /// A `Uri` value, checked: an absolute URI without fragment (RFC 3986 §4.3).
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] if `s` is not one.
    pub fn uri(s: &str) -> Result<Value, Refusal> {
        if uri::is_absolute_uri(s) && !s.is_empty() {
            Ok(Value::Uri(s.into()))
        } else {
            Err(Refusal::invalid("value", NOT_URI))
        }
    }

    /// A `UriRef` value, checked (RFC 3986 §4.1).
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] if `s` is not one.
    pub fn uri_ref(s: &str) -> Result<Value, Refusal> {
        if uri::is_uri_reference(s) {
            Ok(Value::UriRef(s.into()))
        } else {
            Err(Refusal::invalid("value", NOT_URI_REF))
        }
    }

    /// The text of a `String`, `Uri` or `UriRef`, or a `Timestamp`'s text.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) | Value::Uri(s) | Value::UriRef(s) => Some(s),
            Value::Timestamp(t) => Some(t.as_str()),
            _ => None,
        }
    }

    /// Checks the value against its type's rule; `attribute` names it in the refusal.
    pub(crate) fn check(&self, attribute: &str) -> Result<(), Refusal> {
        match self {
            Value::String(s) => check_string(attribute, s),
            Value::Uri(s) if !uri::is_absolute_uri(s) || s.is_empty() => {
                Err(Refusal::invalid(attribute, NOT_URI))
            }
            Value::UriRef(s) if !uri::is_uri_reference(s) => Err(Refusal::invalid(attribute, NOT_URI_REF)),
            _ => Ok(()),
        }
    }

    /// A borrowed view for comparisons by canonical string.
    pub(crate) fn view(&self) -> View<'_> {
        match self {
            Value::Boolean(b) => View::Bool(*b),
            Value::Integer(n) => View::Int(*n),
            Value::Binary(b) => View::Bin(b),
            Value::String(s) | Value::Uri(s) | Value::UriRef(s) => View::Str(s),
            Value::Timestamp(t) => View::Str(t.as_str()),
        }
    }
}

/// The canonical string: `true`/`false`, decimal, the text, padded Base64.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Boolean(b) => write!(f, "{b}"),
            Value::Integer(n) => write!(f, "{n}"),
            Value::Binary(b) => f.write_str(&base64::encode(b)),
            Value::String(s) | Value::Uri(s) | Value::UriRef(s) => f.write_str(s),
            Value::Timestamp(t) => f.write_str(t.as_str()),
        }
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Boolean(b)
    }
}

impl From<i32> for Value {
    fn from(n: i32) -> Self {
        Value::Integer(n)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::String(s.into())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::String(s.into())
    }
}

impl From<&[u8]> for Value {
    fn from(b: &[u8]) -> Self {
        Value::Binary(b.into())
    }
}

impl From<Vec<u8>> for Value {
    fn from(b: Vec<u8>) -> Self {
        Value::Binary(b.into())
    }
}

impl From<Timestamp> for Value {
    fn from(t: Timestamp) -> Self {
        Value::Timestamp(t)
    }
}

pub(crate) const NOT_URI: &str = "is not an absolute URI without fragment [RFC 3986 §4.3, CE §Type System]";
pub(crate) const NOT_URI_REF: &str = "is not a URI-reference [RFC 3986 §4.1, CE §Type System]";

/// Whether `c` may appear in a CloudEvents String: not U+0000–U+001F, U+007F–U+009F, a
/// noncharacter (U+FDD0–U+FDEF, U+xFFFE, U+xFFFF). Surrogates cannot occur in `str`.
pub(crate) fn is_allowed_char(c: char) -> bool {
    let n = u32::from(c);
    !(n <= 0x1f || (0x7f..=0x9f).contains(&n) || (0xfdd0..=0xfdef).contains(&n) || n & 0xfffe == 0xfffe)
}

/// The String type rule [CE §Type System].
pub(crate) fn check_string(attribute: &str, s: &str) -> Result<(), Refusal> {
    // Visible ASCII and space, the usual case, need no decoding.
    if s.bytes().all(|b| (0x20..0x7f).contains(&b)) || s.chars().all(is_allowed_char) {
        Ok(())
    } else {
        Err(Refusal::invalid(
            attribute,
            "contains a control character or noncharacter, which a CloudEvents String MUST NOT [CE §Type System]",
        ))
    }
}

/// A borrowed attribute value as its canonical string, compared without allocating.
#[derive(Clone, Copy)]
pub(crate) enum View<'a> {
    Str(&'a str),
    Bool(bool),
    Int(i32),
    Bin(&'a [u8]),
}

impl View<'_> {
    /// Runs `f` on the canonical text where it is cheap to produce; Binary has none.
    fn with_text<R>(self, f: impl FnOnce(&str) -> R) -> Option<R> {
        match self {
            View::Str(s) => Some(f(s)),
            View::Bool(b) => Some(f(if b { "true" } else { "false" })),
            View::Int(n) => Some(f(int_text(n, &mut [0; 11]))),
            View::Bin(_) => None,
        }
    }

    fn bin_matches(bytes: &[u8], needle: &str, offset: usize) -> bool {
        needle.bytes().enumerate().all(|(i, c)| base64::char_at(bytes, offset + i) == Some(c))
    }

    /// The canonical string, allocated.
    pub(crate) fn to_text(self) -> String {
        match self {
            View::Bin(b) => base64::encode(b),
            other => other.with_text(|t| String::from(t)).unwrap_or_default(),
        }
    }

    pub(crate) fn len(self) -> usize {
        match self {
            View::Bin(b) => base64::encoded_len(b.len()),
            other => other.with_text(str::len).unwrap_or(0),
        }
    }

    pub(crate) fn eq_str(self, needle: &str) -> bool {
        match self {
            View::Bin(b) => self.len() == needle.len() && Self::bin_matches(b, needle, 0),
            other => other.with_text(|t| t == needle).unwrap_or(false),
        }
    }

    pub(crate) fn starts_with(self, needle: &str) -> bool {
        match self {
            View::Bin(b) => self.len() >= needle.len() && Self::bin_matches(b, needle, 0),
            other => other.with_text(|t| t.starts_with(needle)).unwrap_or(false),
        }
    }

    pub(crate) fn ends_with(self, needle: &str) -> bool {
        match self {
            View::Bin(b) => {
                let len = self.len();
                len >= needle.len() && Self::bin_matches(b, needle, len - needle.len())
            }
            other => other.with_text(|t| t.ends_with(needle)).unwrap_or(false),
        }
    }

    pub(crate) fn same(self, other: View<'_>) -> bool {
        match other {
            View::Bin(b) => match self {
                View::Bin(a) => a == b,
                _ => self.with_text(|t| other.eq_str(t)).unwrap_or(false),
            },
            _ => other.with_text(|t| self.eq_str(t)).unwrap_or(false),
        }
    }
}

/// An RFC 3339 timestamp that keeps the text it was read from.
///
/// Equality, ordering and hashing are by instant: `2026-01-01T00:00:00Z` equals
/// `2026-01-01T01:00:00+01:00`. Writing reproduces the text, so an event passes through
/// a router byte for byte and a filter on `time` sees what the sender wrote.
/// Timestamps made here ([`from_unix`](Timestamp::from_unix), the `time` and `jiff`
/// conversions) are written in UTC with upper-case `T` and `Z` and only the fraction
/// digits needed.
#[derive(Clone)]
pub struct Timestamp {
    text: Box<str>,
    secs: i64,
    nanos: u32,
}

impl Timestamp {
    /// Parses RFC 3339 `date-time`. Lower-case `t`/`z` and leap seconds (`:60`, as the
    /// next second) are accepted, as RFC 3339 allows.
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] (attribute `time`) if `text` is not a timestamp.
    pub fn parse(text: &str) -> Result<Timestamp, Refusal> {
        Self::parse_for("time", text)
    }

    pub(crate) fn parse_for(attribute: &str, text: &str) -> Result<Timestamp, Refusal> {
        let (secs, nanos) = rfc3339::parse(text).map_err(|reason| Refusal::invalid(attribute, reason))?;
        Ok(Timestamp { text: text.into(), secs, nanos })
    }

    /// The timestamp `secs` seconds and `nanos` nanoseconds after 1970-01-01T00:00:00Z:
    /// the constructor for a `no_std` producer with its own clock.
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] outside the years 0000–9999 that RFC 3339 can write, or for
    /// `nanos` of a second or more.
    pub fn from_unix(secs: i64, nanos: u32) -> Result<Timestamp, Refusal> {
        let text = rfc3339::format(secs, nanos).ok_or_else(|| {
            Refusal::invalid("time", "is outside the years 0000 to 9999 that RFC 3339 can write")
        })?;
        Ok(Timestamp { text: text.into(), secs, nanos })
    }

    /// The text, as received or as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Seconds since 1970-01-01T00:00:00Z.
    pub fn unix_seconds(&self) -> i64 {
        self.secs
    }

    /// Nanoseconds within the second (fraction digits beyond nine are dropped).
    pub fn subsec_nanos(&self) -> u32 {
        self.nanos
    }
}

impl PartialEq for Timestamp {
    fn eq(&self, other: &Self) -> bool {
        (self.secs, self.nanos) == (other.secs, other.nanos)
    }
}

impl Eq for Timestamp {}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.secs, self.nanos).cmp(&(other.secs, other.nanos))
    }
}

impl hash::Hash for Timestamp {
    fn hash<H: hash::Hasher>(&self, state: &mut H) {
        (self.secs, self.nanos).hash(state);
    }
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.text, f)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl core::str::FromStr for Timestamp {
    type Err = Refusal;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Timestamp::parse(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_rule() {
        for bad in ["a\u{0}", "\u{1f}", "\u{7f}", "\u{85}", "\u{fdd0}", "\u{fffe}", "\u{1ffff}", "\u{10ffff}"]
        {
            assert!(check_string("x", bad).is_err(), "{bad:?}");
        }
        for ok in ["", "a b", "Euro € 😀", "\u{a0}", "\u{fdcf}", "\u{fffd}"] {
            assert!(check_string("x", ok).is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn timestamps_keep_text_and_compare_by_instant() {
        let a = Timestamp::parse("2026-01-01T00:00:00.000Z").unwrap();
        let b = Timestamp::parse("2026-01-01T01:00:00+01:00").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.as_str(), "2026-01-01T00:00:00.000Z");
        assert_eq!(
            Timestamp::from_unix(1_767_225_600, 500_000_000).unwrap().as_str(),
            "2026-01-01T00:00:00.5Z"
        );
        assert!(Timestamp::from_unix(i64::MAX, 0).is_err());
    }

    #[test]
    fn views() {
        let bin = [0u8, 1, 2, 3];
        let v = View::Bin(&bin);
        assert!(v.eq_str("AAECAw=="));
        assert!(v.starts_with("AAE") && v.ends_with("w==") && !v.ends_with("x=="));
        assert!(View::Int(-42).eq_str("-42") && View::Int(42).starts_with("4"));
        assert!(View::Bool(true).eq_str("true"));
        assert!(View::Str("1").same(View::Int(1)));
        assert!(View::Bin(&bin).same(View::Str("AAECAw==")));
    }
}
