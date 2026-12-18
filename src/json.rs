//! The JSON event format \[JSON\], single events and batches (feature `json`).
//!
//! Reading is strict and one pass: a duplicate member, `data` with `data_base64`, a
//! number that is not a 32-bit integer, an object or array as an attribute value, or a
//! `specversion` other than `1.0` is refused; `null` is unset [JSON §2.2]. `data` is
//! kept as the exact JSON text it was sent as. Writing is deterministic: core
//! attributes in specification order, extensions sorted, then the data.

use alloc::{borrow::Cow, format, string::String, vec::Vec};
use core::fmt;

use serde::de::{self, DeserializeSeed, Deserializer as _, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;

use crate::{
    Data, DataKind, Event, EventBuilder, Limits, Refusal, Value,
    codec::{base64, media, push_json_string},
};

/// Reads one event in the JSON format, with [`Limits::DEFAULT`].
///
/// # Errors
///
/// Any [`Refusal`]: see the module documentation.
pub fn from_slice(bytes: &[u8]) -> Result<Event, Refusal> {
    from_slice_with(&Limits::DEFAULT, bytes)
}

/// Reads one event in the JSON format, with `limits`.
///
/// # Errors
///
/// Any [`Refusal`]: see the module documentation.
pub fn from_slice_with(limits: &Limits, bytes: &[u8]) -> Result<Event, Refusal> {
    if bytes.len() > limits.event_bytes {
        return Err(Refusal::too_large("event_bytes", limits.event_bytes, bytes.len()));
    }
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let event = EventSeed { limits }
        .deserialize(&mut de)
        .map_err(|e| json_refusal(&e, "a CloudEvents JSON object"))?;
    de.end().map_err(|e| json_refusal(&e, "a CloudEvents JSON object"))?;
    event
}

/// Reads a batch [JSON §4]: a JSON array of events, with [`Limits::DEFAULT`]. One
/// refused event refuses the batch, naming its index; `[]` is no events.
///
/// # Errors
///
/// [`Refusal::InBatch`] for an invalid event, [`Refusal::TooLarge`] above
/// `batch_bytes` or `batch_events`, [`Refusal::Malformed`] for invalid JSON.
pub fn batch_from_slice(bytes: &[u8]) -> Result<Vec<Event>, Refusal> {
    batch_from_slice_with(&Limits::DEFAULT, bytes)
}

/// Reads a batch with `limits`.
///
/// # Errors
///
/// As [`batch_from_slice`].
pub fn batch_from_slice_with(limits: &Limits, bytes: &[u8]) -> Result<Vec<Event>, Refusal> {
    if bytes.len() > limits.batch_bytes {
        return Err(Refusal::too_large("batch_bytes", limits.batch_bytes, bytes.len()));
    }
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let events = de
        .deserialize_seq(BatchVisitor { limits })
        .map_err(|e| json_refusal(&e, "a CloudEvents batch array"))?;
    de.end().map_err(|e| json_refusal(&e, "a CloudEvents batch array"))?;
    events
}

/// Writes one event in the JSON format.
pub fn to_vec(event: &Event) -> Vec<u8> {
    let mut out = String::with_capacity(256 + event.data().map_or(0, Data::len) * 4 / 3);
    write_event(&mut out, event);
    out.into_bytes()
}

/// Writes a batch: a JSON array of events.
pub fn batch_to_vec(events: &[Event]) -> Vec<u8> {
    let mut out = String::from("[");
    for (i, e) in events.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_event(&mut out, e);
    }
    out.push(']');
    out.into_bytes()
}

/// Writes the event as [`to_vec`] does, so an `Event` can be a field of any
/// `serde_json` document.
impl serde::Serialize for Event {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut out = String::new();
        write_event(&mut out, self);
        let raw = RawValue::from_string(out).map_err(serde::ser::Error::custom)?;
        raw.serialize(s)
    }
}

/// Reads the event as [`from_slice`] does, with [`Limits::DEFAULT`], so an `Event` can
/// be a field of any `serde_json` document; a refusal becomes the deserializer's error.
/// Other serde formats are not supported: CloudEvents defines only the JSON one.
impl<'de> serde::Deserialize<'de> for Event {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = alloc::boxed::Box::<RawValue>::deserialize(d)?;
        from_slice(raw.get().as_bytes()).map_err(de::Error::custom)
    }
}

fn write_event(out: &mut String, e: &Event) {
    let member = |out: &mut String, name: &str, value: &str| {
        out.push(',');
        push_json_string(out, name);
        out.push(':');
        push_json_string(out, value);
    };
    out.push_str("{\"specversion\":\"1.0\"");
    member(out, "id", &e.id);
    member(out, "source", &e.source);
    member(out, "type", &e.ty);
    for (name, v) in
        [("datacontenttype", &e.datacontenttype), ("dataschema", &e.dataschema), ("subject", &e.subject)]
    {
        if let Some(v) = v {
            member(out, name, v);
        }
    }
    if let Some(t) = &e.time {
        member(out, "time", t.as_str());
    }
    for (name, value) in &e.extensions {
        match value {
            Value::Boolean(b) => {
                out.push(',');
                push_json_string(out, name);
                out.push_str(if *b { ":true" } else { ":false" });
            }
            Value::Integer(n) => {
                out.push(',');
                push_json_string(out, name);
                out.push(':');
                out.push_str(crate::codec::int_text(*n, &mut [0; 11]));
            }
            other => match other.as_str() {
                Some(text) => member(out, name, text),
                None => member(out, name, &alloc::string::ToString::to_string(other)),
            },
        }
    }
    if let Some(data) = &e.data {
        let json_type = e.datacontenttype.as_deref().is_none_or(media::is_json);
        match (data.kind(), data.as_str()) {
            (DataKind::Json, Some(text)) if json_type => {
                out.push_str(",\"data\":");
                out.push_str(text);
            }
            (DataKind::Json | DataKind::Text, Some(text)) => member(out, "data", text),
            _ => match embeddable(data.as_bytes())
                .filter(|_| e.datacontenttype.as_deref().is_some_and(media::is_json))
            {
                Some(text) => {
                    out.push_str(",\"data\":");
                    out.push_str(text);
                }
                None => member(out, "data_base64", &base64::encode(data.as_bytes())),
            },
        }
    }
    out.push('}');
}

/// Bytes that are exactly one JSON value, so they can be embedded and read back
/// byte for byte.
fn embeddable(bytes: &[u8]) -> Option<&str> {
    let text = core::str::from_utf8(bytes).ok()?;
    let raw: &RawValue = serde_json::from_str(text).ok()?;
    (raw.get().len() == text.len()).then_some(text)
}

/// The kind of a `serde_json` error, without its message (which can quote input).
pub(crate) fn category(e: &serde_json::Error) -> &'static str {
    match e.classify() {
        serde_json::error::Category::Syntax => "invalid JSON",
        serde_json::error::Category::Eof => "the JSON ends early",
        serde_json::error::Category::Data => "unexpected JSON structure",
        serde_json::error::Category::Io => "I/O error",
    }
}

fn json_refusal(e: &serde_json::Error, expected: &str) -> Refusal {
    let what = match e.classify() {
        serde_json::error::Category::Data => format!("the JSON is not {expected}"),
        _ => String::from(category(e)),
    };
    Refusal::malformed(format!("{what} at line {} column {}", e.line(), e.column()))
}

/// An attribute value as JSON delivered it.
enum Raw<'de> {
    Null,
    Bool(bool),
    /// `None`: an integer outside the 32-bit range.
    Int(Option<i32>),
    Fraction,
    Str(Cow<'de, str>),
    /// An object or array.
    Structure,
}

impl<'de> de::Deserialize<'de> for Raw<'de> {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Raw<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an attribute value")
            }
            fn visit_bool<E>(self, b: bool) -> Result<Raw<'de>, E> {
                Ok(Raw::Bool(b))
            }
            fn visit_i64<E>(self, n: i64) -> Result<Raw<'de>, E> {
                Ok(Raw::Int(i32::try_from(n).ok()))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Raw<'de>, E> {
                Ok(Raw::Int(i32::try_from(n).ok()))
            }
            fn visit_f64<E>(self, _: f64) -> Result<Raw<'de>, E> {
                Ok(Raw::Fraction)
            }
            fn visit_borrowed_str<E>(self, s: &'de str) -> Result<Raw<'de>, E> {
                Ok(Raw::Str(Cow::Borrowed(s)))
            }
            fn visit_str<E>(self, s: &str) -> Result<Raw<'de>, E> {
                Ok(Raw::Str(Cow::Owned(s.into())))
            }
            fn visit_string<E>(self, s: String) -> Result<Raw<'de>, E> {
                Ok(Raw::Str(Cow::Owned(s)))
            }
            fn visit_unit<E>(self) -> Result<Raw<'de>, E> {
                Ok(Raw::Null)
            }
            fn visit_none<E>(self) -> Result<Raw<'de>, E> {
                Ok(Raw::Null)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Raw<'de>, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Raw::Structure)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Raw<'de>, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Raw::Structure)
            }
        }
        d.deserialize_any(V)
    }
}

/// A member name, borrowed when it has no escapes.
struct Key<'de>(Cow<'de, str>);

impl<'de> de::Deserialize<'de> for Key<'de> {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Key<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a member name")
            }
            fn visit_borrowed_str<E>(self, s: &'de str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Borrowed(s)))
            }
            fn visit_str<E>(self, s: &str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Owned(s.into())))
            }
        }
        d.deserialize_str(V)
    }
}

struct EventSeed<'l> {
    limits: &'l Limits,
}

impl<'de> DeserializeSeed<'de> for EventSeed<'_> {
    type Value = Result<Event, Refusal>;

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for EventSeed<'_> {
    type Value = Result<Event, Refusal>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a CloudEvents JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut members: Vec<(Cow<'de, str>, Raw<'de>)> = Vec::new();
        let mut data: Option<&'de RawValue> = None;
        let mut refusal: Option<Refusal> = None;
        while let Some(Key(name)) = map.next_key()? {
            if refusal.is_some() {
                map.next_value::<IgnoredAny>()?;
                continue;
            }
            if members.iter().any(|(n, _)| *n == name) || (name == "data" && data.is_some()) {
                refusal = Some(Refusal::Duplicate { attribute: (*name).into() });
                map.next_value::<IgnoredAny>()?;
                continue;
            }
            if name == "data" {
                data = Some(map.next_value()?);
                continue;
            }
            // `data_base64` is the one member that is not an attribute.
            let attributes = members.iter().filter(|(n, _)| n != "data_base64").count();
            if attributes >= self.limits.attributes && name != "data_base64" {
                refusal = Some(Refusal::too_large("attributes", self.limits.attributes, attributes + 1));
                map.next_value::<IgnoredAny>()?;
                continue;
            }
            members.push((name, map.next_value()?));
        }
        Ok(match refusal {
            Some(r) => Err(r),
            None => into_event(self.limits, &members, data),
        })
    }
}

struct BatchVisitor<'l> {
    limits: &'l Limits,
}

impl<'de> Visitor<'de> for BatchVisitor<'_> {
    type Value = Result<Vec<Event>, Refusal>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a CloudEvents batch array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut events = Vec::new();
        let mut refusal: Option<Refusal> = None;
        loop {
            if refusal.is_some() {
                if seq.next_element::<IgnoredAny>()?.is_none() {
                    break;
                }
                continue;
            }
            if events.len() == self.limits.batch_events {
                if seq.next_element::<IgnoredAny>()?.is_none() {
                    break;
                }
                refusal =
                    Some(Refusal::too_large("batch_events", self.limits.batch_events, events.len() + 1));
                continue;
            }
            match seq.next_element_seed(EventSeed { limits: self.limits })? {
                None => break,
                Some(Ok(e)) => events.push(e),
                Some(Err(r)) => refusal = Some(Refusal::InBatch { index: events.len(), refusal: r.into() }),
            }
        }
        Ok(match refusal {
            Some(r) => Err(r),
            None => Ok(events),
        })
    }
}

const NOT_STRING: &str = "MUST be a String [JSON §2.2]";

fn into_event(
    limits: &Limits,
    members: &[(Cow<'_, str>, Raw<'_>)],
    data: Option<&RawValue>,
) -> Result<Event, Refusal> {
    let find = |name: &str| members.iter().find(|(n, _)| n == name).map(|(_, v)| v);
    match find("specversion") {
        None | Some(Raw::Null) => return Err(Refusal::missing("specversion")),
        Some(Raw::Str(v)) if v == crate::SPEC_VERSION => {}
        Some(Raw::Str(v)) => return Err(Refusal::Unsupported { specversion: (**v).into() }),
        Some(_) => return Err(Refusal::invalid("specversion", NOT_STRING)),
    }
    let required = |name: &str| match find(name) {
        None | Some(Raw::Null) => Err(Refusal::missing(name)),
        Some(Raw::Str(v)) => Ok(String::from(&**v)),
        Some(_) => Err(Refusal::invalid(name, NOT_STRING)),
    };
    let id = required("id")?;
    if id.len() > limits.id_bytes {
        return Err(Refusal::too_large("id_bytes", limits.id_bytes, id.len()));
    }
    let mut b = EventBuilder::new(id, required("source")?, required("type")?);
    let mut data_base64 = None;
    let mut ct: Option<&str> = None;
    for (name, raw) in members {
        let len = if let Raw::Str(s) = raw { s.len() } else { 0 };
        if len > limits.attribute_bytes && name != "data_base64" {
            return Err(Refusal::too_large("attribute_bytes", limits.attribute_bytes, len));
        }
        let text = match raw {
            Raw::Null => continue,
            Raw::Str(s) => Some(&**s),
            _ => None,
        };
        let name = &**name;
        match (name, text) {
            ("specversion" | "id" | "source" | "type", _) => {}
            ("datacontenttype" | "dataschema" | "subject" | "time" | "data_base64", None) => {
                return Err(Refusal::invalid(name, NOT_STRING));
            }
            ("datacontenttype", Some(v)) => {
                ct = Some(v);
                b = b.datacontenttype(v);
            }
            ("dataschema", Some(v)) => b = b.dataschema(v),
            ("subject", Some(v)) => b = b.subject(v),
            ("time", Some(v)) => b = b.time(v),
            ("data_base64", Some(v)) => {
                data_base64 = Some(base64::decode(v).ok_or_else(|| {
                    Refusal::invalid("data_base64", "is not padded Base64 [RFC 4648 §4, JSON §3.1]")
                })?);
            }
            (name, _) => {
                let value = match raw {
                    Raw::Bool(v) => Value::Boolean(*v),
                    Raw::Int(Some(n)) => Value::Integer(*n),
                    Raw::Int(None) => {
                        return Err(Refusal::invalid(
                            name,
                            "is outside the 32-bit Integer range [CE §Type System]",
                        ));
                    }
                    Raw::Fraction => {
                        return Err(Refusal::invalid(
                            name,
                            "is a number with a fraction or exponent; an Integer is the integer component only [JSON §2.2]",
                        ));
                    }
                    Raw::Str(s) => Value::String((**s).into()),
                    Raw::Structure => {
                        return Err(Refusal::invalid(
                            name,
                            "is a JSON object or array, which is no CloudEvents type [JSON §2.2]",
                        ));
                    }
                    Raw::Null => continue,
                };
                b = b.extension(name, value);
            }
        }
    }
    match (data, data_base64) {
        (Some(_), Some(_)) => {
            return Err(Refusal::invalid("data", "and `data_base64` are mutually exclusive [JSON §3.1]"));
        }
        (None, Some(bytes)) => b = b.data(Data::binary(bytes)),
        (Some(raw), None) => {
            if ct.is_none_or(media::is_json) {
                b = b.data(Data::from_json_raw(raw.get()));
            } else {
                let text: String = serde_json::from_str(raw.get()).map_err(|_| {
                    Refusal::invalid(
                        "data",
                        "MUST be a JSON string when datacontenttype is not JSON [JSON §3.1.2]",
                    )
                })?;
                b = b.data(Data::text(text));
            }
        }
        (None, None) => {}
    }
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    fn read(s: &str) -> Result<Event, Refusal> {
        from_slice(s.as_bytes())
    }

    const MIN: &str = r#""specversion":"1.0","id":"1","source":"/s","type":"t""#;

    #[test]
    fn minimal_and_null() {
        let e = read(&format!("{{{MIN},\"subject\":null,\"x\":null}}")).unwrap();
        assert_eq!(e.subject(), None);
        assert_eq!(e.extensions().len(), 0);
    }

    #[test]
    fn refusals() {
        let cases = [
            (format!("{{{MIN},\"id\":\"2\"}}"), "duplicate-attribute"),
            (r#"{"specversion":"0.3","id":"1","source":"/s","type":"t"}"#.into(), "unsupported-version"),
            (r#"{"id":"1","source":"/s","type":"t"}"#.into(), "missing-attribute"),
            (format!("{{{MIN},\"n\":1.0}}"), "invalid-attribute"),
            (format!("{{{MIN},\"n\":1e2}}"), "invalid-attribute"),
            (format!("{{{MIN},\"n\":2147483648}}"), "invalid-attribute"),
            (format!("{{{MIN},\"n\":{{}}}}"), "invalid-attribute"),
            (format!("{{{MIN},\"Bad\":1}}"), "invalid-name"),
            (format!("{{{MIN},\"data\":1,\"data_base64\":\"AQ==\"}}"), "invalid-attribute"),
            (format!("{{{MIN},\"data\":1,\"data\":2}}"), "duplicate-attribute"),
            (format!("{{{MIN},\"data_base64\":\"AQ\"}}"), "invalid-attribute"),
            (format!("{{{MIN},\"subject\":5}}"), "invalid-attribute"),
            (format!("{{{MIN},\"x\":\"\\ud800\"}}"), "malformed"),
            (format!("{{{MIN}}} trailing"), "malformed"),
            ("[1]".into(), "malformed"),
        ];
        for (input, code) in cases {
            assert_eq!(read(&input).map_err(|r| r.code()), Err(code), "{input}");
        }
    }

    #[test]
    fn malformed_never_quotes_input() {
        let r = read(r#"{"specversion":"1.0","id":"secret-value"#).unwrap_err();
        assert!(!r.to_string().contains("secret"), "{r}");
    }

    #[test]
    fn data_forms() {
        let e = read(&format!("{{{MIN},\"data\":{{ \"a\" : [1,2] }}}}")).unwrap();
        assert_eq!(e.data().unwrap().as_bytes(), b"{ \"a\" : [1,2] }");
        let e = read(&format!("{{{MIN},\"datacontenttype\":\"text/plain\",\"data\":\"hi\"}}")).unwrap();
        assert_eq!(e.data().unwrap().kind(), DataKind::Text);
        assert_eq!(e.data().unwrap().as_str(), Some("hi"));
        let e =
            read(&format!("{{{MIN},\"datacontenttype\":\"application/json\",\"data\":\"{{}}\"}}")).unwrap();
        assert_eq!(e.data().unwrap().as_bytes(), b"\"{}\"");
        assert!(read(&format!("{{{MIN},\"datacontenttype\":\"text/plain\",\"data\":5}}")).is_err());
        let e = read(&format!("{{{MIN},\"data_base64\":\"AAECAw==\"}}")).unwrap();
        assert_eq!(e.data().unwrap().as_bytes(), [0, 1, 2, 3]);
        let e = read(&format!("{{{MIN},\"data\":null}}")).unwrap();
        assert_eq!(e.data().unwrap().as_bytes(), b"null");
    }

    #[test]
    fn writes_deterministically_and_round_trips() {
        let e = Event::builder("1", "/s", "t")
            .extension("b", 1)
            .extension("a", true)
            .extension("c", "x\"y")
            .time("2026-01-01T00:00:00.000Z")
            .data(Data::json_text(" {\"k\": 1} ").unwrap())
            .build()
            .unwrap();
        let bytes = to_vec(&e);
        assert_eq!(
            core::str::from_utf8(&bytes).unwrap(),
            r#"{"specversion":"1.0","id":"1","source":"/s","type":"t","time":"2026-01-01T00:00:00.000Z","a":true,"b":1,"c":"x\"y","data":{"k": 1}}"#
        );
        assert_eq!(from_slice(&bytes).unwrap(), e);
        let bin = Event::builder("1", "/s", "t").data(Data::binary(&[0u8, 255][..])).build().unwrap();
        assert!(core::str::from_utf8(&to_vec(&bin)).unwrap().contains("\"data_base64\":\"AP8=\""));
        assert_eq!(from_slice(&to_vec(&bin)).unwrap(), bin);
    }

    #[test]
    fn batches() {
        let one = format!("{{{MIN}}}");
        assert_eq!(batch_from_slice(format!("[{one},{one}]").as_bytes()).unwrap().len(), 2);
        assert_eq!(batch_from_slice(b"[]").unwrap().len(), 0);
        let r = batch_from_slice(format!("[{one},{{\"id\":\"x\"}},{one}]").as_bytes()).unwrap_err();
        assert!(matches!(r, Refusal::InBatch { index: 1, .. }), "{r:?}");
        let small = Limits { batch_events: 1, ..Limits::DEFAULT };
        let r = batch_from_slice_with(&small, format!("[{one},{one}]").as_bytes()).unwrap_err();
        assert_eq!(r.code(), "too-large");
    }
}
