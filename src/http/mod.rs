//! The HTTP protocol binding \[HTTP\] as pure functions: headers and a body in, an event
//! out; an event in, headers and a body out.
//!
//! [`read`] detects the mode from `Content-Type` [HTTP §3]: `application/cloudevents-batch…`
//! is a batch (refused here, read with [`read_batch`]), `application/cloudevents…` is
//! structured, anything else is binary and needs a `ce-specversion` header. Binary-mode
//! header values are percent-decoded per [HTTP §3.1.3.2]; repeated attributes, a
//! `ce-datacontenttype` header and reserved names such as `ce-data` are refused. In
//! structured mode the body is the event, and a `ce-` header that disagrees with it is
//! refused, so a router that reads headers and a consumer that reads the body cannot see
//! two different events.
//!
//! Writing: [`structured`] (the whole event in the body, so a body signature covers every
//! attribute), [`binary`] (attributes as percent-encoded `ce-` headers, the data as the
//! body) and [`batch`].

use alloc::{borrow::Cow, string::String, vec, vec::Vec};

use crate::{
    Data, Event, EventBuilder, Headers, Limits, Refusal, Value,
    codec::{
        media::{self, Mode},
        percent,
    },
    is_valid_attribute_name,
};

pub mod webhook;

/// Headers and a body to send. Header names are lower case; values are visible ASCII.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Message {
    /// `(name, value)` pairs, `content-type` first when there is one.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Message {
    /// The first header named `name`, compared case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The headers as an `http::HeaderMap`, for axum, hyper and reqwest (feature `http`).
    #[cfg(feature = "http")]
    pub fn header_map(&self) -> ::http::HeaderMap {
        let mut map = ::http::HeaderMap::with_capacity(self.headers.len());
        for (n, v) in &self.headers {
            if let (Ok(n), Ok(v)) =
                (::http::HeaderName::from_bytes(n.as_bytes()), ::http::HeaderValue::from_bytes(v.as_bytes()))
            {
                map.append(n, v);
            }
        }
        map
    }
}

/// Reads one event from an HTTP request or response, with [`Limits::DEFAULT`].
///
/// ```
/// # fn main() -> Result<(), cloudevents_kit::Refusal> {
/// use cloudevents_kit::http;
///
/// let headers = [
///     ("ce-specversion", "1.0"),
///     ("ce-id", "1"),
///     ("ce-source", "/sensors/tn-1"),
///     ("ce-type", "com.example.reading"),
///     ("ce-subject", "Euro%20%E2%82%AC"),
///     ("content-type", "application/json"),
/// ];
/// let event = http::read(&headers, br#"{"celsius":21.5}"#)?;
/// assert_eq!(event.subject(), Some("Euro €"));
/// # Ok(()) }
/// ```
///
/// # Errors
///
/// [`Refusal::NotACloudEvent`], [`Refusal::Batch`], and every refusal of the event's
/// attributes and the format.
pub fn read(headers: impl Headers, body: &[u8]) -> Result<Event, Refusal> {
    read_with(&Limits::DEFAULT, headers, body)
}

/// [`read`] with `limits`.
///
/// # Errors
///
/// As [`read`].
pub fn read_with(limits: &Limits, headers: impl Headers, body: &[u8]) -> Result<Event, Refusal> {
    let c = Collected::from_http(limits, headers, body.len(), limits.event_bytes)?;
    match c.mode() {
        Mode::Batch { .. } => Err(Refusal::Batch),
        Mode::Structured { json } => c.structured(limits, body, json),
        Mode::Binary => {
            let data = c.http_data(body);
            c.binary(limits, data)
        }
    }
}

/// Reads a batch, or a single event as a batch of one, with [`Limits::DEFAULT`]. For a
/// receiver that asked for batches (Event Grid with batching on).
///
/// # Errors
///
/// [`Refusal::InBatch`] naming the first invalid event, and the refusals of [`read`].
pub fn read_batch(headers: impl Headers, body: &[u8]) -> Result<Vec<Event>, Refusal> {
    read_batch_with(&Limits::DEFAULT, headers, body)
}

/// [`read_batch`] with `limits`.
///
/// # Errors
///
/// As [`read_batch`].
pub fn read_batch_with(limits: &Limits, headers: impl Headers, body: &[u8]) -> Result<Vec<Event>, Refusal> {
    let c = Collected::from_http(limits, headers, body.len(), limits.event_bytes.max(limits.batch_bytes))?;
    match c.mode() {
        #[cfg(feature = "json")]
        Mode::Batch { json: true } => crate::json::batch_from_slice_with(limits, body),
        #[cfg(not(feature = "json"))]
        Mode::Batch { json: true } => Err(Refusal::malformed("batched mode needs the `json` feature")),
        Mode::Batch { .. } => {
            Err(Refusal::malformed("a batch in a format other than JSON, which this crate does not read"))
        }
        Mode::Structured { json } => {
            check_size(limits, c.bytes + body.len())?;
            c.structured(limits, body, json).map(|e| vec![e])
        }
        Mode::Binary => {
            check_size(limits, c.bytes + body.len())?;
            let data = c.http_data(body);
            c.binary(limits, data).map(|e| vec![e])
        }
    }
}

fn check_size(limits: &Limits, n: usize) -> Result<(), Refusal> {
    if n > limits.event_bytes {
        Err(Refusal::too_large("event_bytes", limits.event_bytes, n))
    } else {
        Ok(())
    }
}

/// Writes `event` in structured mode: `Content-Type: application/cloudevents+json`, the
/// JSON format as the body.
#[cfg(feature = "json")]
pub fn structured(event: &Event) -> Message {
    Message {
        headers: vec![("content-type".into(), "application/cloudevents+json; charset=utf-8".into())],
        body: crate::json::to_vec(event),
    }
}

/// Writes events in batched mode: `Content-Type: application/cloudevents-batch+json`.
/// Send a batch only to a receiver that asked for one [HTTP §3.3].
#[cfg(feature = "json")]
pub fn batch(events: &[Event]) -> Message {
    Message {
        headers: vec![("content-type".into(), "application/cloudevents-batch+json; charset=utf-8".into())],
        body: crate::json::batch_to_vec(events),
    }
}

/// Writes `event` in binary mode: every attribute a `ce-` header, percent-encoded with
/// the 1.0.2 set (never a control character, space or quote), `Content-Type` the data's
/// content type (`application/json` for JSON data without one [JSON §3.1.2]), the data
/// as the body.
///
/// The headers are not part of the body, so a signature over the body does not cover
/// them; sign structured mode if attributes must be protected.
pub fn binary(event: &Event) -> Message {
    let mut headers = Vec::with_capacity(8 + event.extensions.len());
    if let Some(ct) = event.effective_datacontenttype() {
        headers.push(("content-type".into(), ct.into()));
    }
    for (name, value) in attributes(event) {
        let mut n = String::with_capacity(3 + name.len());
        n.push_str("ce-");
        n.push_str(name);
        headers.push((n, percent::encode(&value)));
    }
    Message { headers, body: event.data().map(|d| d.as_bytes().to_vec()).unwrap_or_default() }
}

/// Every attribute but `datacontenttype` as `(name, canonical string)`, in writing
/// order, borrowed where the value is text; shared with the Kafka binding.
pub(crate) fn attributes(e: &Event) -> impl Iterator<Item = (&str, Cow<'_, str>)> {
    let core = [
        ("specversion", Some(crate::SPEC_VERSION)),
        ("id", Some(&*e.id)),
        ("source", Some(&*e.source)),
        ("type", Some(&*e.ty)),
        ("dataschema", e.dataschema.as_deref()),
        ("subject", e.subject.as_deref()),
        ("time", e.time.as_ref().map(crate::Timestamp::as_str)),
    ];
    core.into_iter().filter_map(|(n, v)| v.map(|v| (n, Cow::Borrowed(v)))).chain(e.extensions().map(
        |(n, v)| {
            let text = match v.as_str() {
                Some(s) => Cow::Borrowed(s),
                None => Cow::Owned(alloc::string::ToString::to_string(v)),
            };
            (n, text)
        },
    ))
}

/// The headers of a request, sorted out once.
pub(crate) struct Collected {
    pub(crate) content_type: Option<String>,
    /// `(attribute name, raw value)`.
    pub(crate) attributes: Vec<(String, Vec<u8>)>,
    /// Bytes of the headers that were kept.
    pub(crate) bytes: usize,
    /// Whether values are percent-encoded (HTTP) or plain UTF-8 (Kafka).
    pub(crate) percent: bool,
}

impl Collected {
    /// The data of an HTTP binary-mode body: an empty body is empty data when a content
    /// type says what it is, and no data otherwise.
    fn http_data<'b>(&self, body: &'b [u8]) -> Option<&'b [u8]> {
        (!body.is_empty() || self.content_type.is_some()).then_some(body)
    }

    pub(crate) fn new(
        limits: &Limits,
        headers: impl Headers,
        body_len: usize,
        max_bytes: usize,
        prefix: &str,
        percent: bool,
    ) -> Result<Collected, Refusal> {
        let mut c = Collected { content_type: None, attributes: Vec::new(), bytes: 0, percent };
        headers.for_each_header(&mut |name, value| {
            let attribute = if name.eq_ignore_ascii_case("content-type") {
                if c.content_type.is_some() {
                    return Err(Refusal::Duplicate { attribute: "datacontenttype".into() });
                }
                let ct = core::str::from_utf8(value)
                    .map_err(|_| Refusal::invalid("datacontenttype", "is not UTF-8"))?
                    .trim_matches([' ', '\t']);
                c.content_type = Some(ct.into());
                None
            } else if name.len() > prefix.len()
                && name
                    .get(..prefix.len())
                    .is_some_and(|p| if percent { p.eq_ignore_ascii_case(prefix) } else { p == prefix })
            {
                // HTTP header names are case-insensitive; Kafka's prefix is exact.
                let rest = name.get(prefix.len()..).unwrap_or("");
                let lowered = if percent { rest.to_ascii_lowercase() } else { String::from(rest) };
                if !is_valid_attribute_name(&lowered) || lowered == "data" {
                    return Err(Refusal::InvalidName { name: lowered.into() });
                }
                if c.attributes.iter().any(|(n, _)| *n == lowered) {
                    return Err(Refusal::Duplicate { attribute: lowered.into() });
                }
                if c.attributes.len() == limits.attributes {
                    return Err(Refusal::too_large("attributes", limits.attributes, c.attributes.len() + 1));
                }
                if value.len() > limits.attribute_bytes {
                    return Err(Refusal::too_large("attribute_bytes", limits.attribute_bytes, value.len()));
                }
                Some(lowered)
            } else {
                None
            };
            c.bytes += name.len() + value.len();
            if c.bytes + body_len > max_bytes {
                return Err(Refusal::too_large("event_bytes", max_bytes, c.bytes + body_len));
            }
            if let Some(a) = attribute {
                c.attributes.push((a, value.to_vec()));
            }
            Ok(())
        })?;
        Ok(c)
    }

    fn from_http(
        limits: &Limits,
        headers: impl Headers,
        body_len: usize,
        max: usize,
    ) -> Result<Collected, Refusal> {
        Collected::new(limits, headers, body_len, max, "ce-", true)
    }

    pub(crate) fn mode(&self) -> Mode {
        self.content_type.as_deref().map_or(Mode::Binary, media::mode)
    }

    #[cfg(feature = "json")]
    fn decode(&self, name: &str, raw: &[u8]) -> Result<String, Refusal> {
        if self.percent {
            percent::decode(raw).map_err(|reason| Refusal::invalid(name, reason))
        } else {
            String::from_utf8(raw.to_vec()).map_err(|_| Refusal::invalid(name, "is not UTF-8 [KAFKA §3.2.3]"))
        }
    }

    /// Structured mode: the body is the event; headers must agree with it.
    #[cfg_attr(not(feature = "json"), allow(unused_variables, clippy::unused_self))]
    pub(crate) fn structured(&self, limits: &Limits, body: &[u8], json: bool) -> Result<Event, Refusal> {
        if !json {
            return Err(Refusal::malformed(
                "structured mode in an event format other than JSON, which this crate does not read",
            ));
        }
        #[cfg(feature = "json")]
        {
            let event = crate::json::from_slice_with(limits, body)?;
            for (name, raw) in &self.attributes {
                let value = self.decode(name, raw)?;
                if !event.view(name).is_some_and(|v| v.eq_str(&value)) {
                    return Err(Refusal::invalid(
                        name,
                        "has a header that disagrees with the structured body [HTTP §3.2.3]",
                    ));
                }
            }
            Ok(event)
        }
        #[cfg(not(feature = "json"))]
        Err(Refusal::malformed("structured mode needs the `json` feature"))
    }

    fn decode_owned(percent: bool, name: &str, raw: Vec<u8>) -> Result<String, Refusal> {
        if percent {
            percent::decode_owned(raw).map_err(|reason| Refusal::invalid(name, reason))
        } else {
            String::from_utf8(raw).map_err(|_| Refusal::invalid(name, "is not UTF-8 [KAFKA §3.2.3]"))
        }
    }

    /// Binary mode: the attributes are headers, the data is the body. Values are moved
    /// into the event, not copied.
    pub(crate) fn binary(self, limits: &Limits, body: Option<&[u8]>) -> Result<Event, Refusal> {
        if !self.attributes.iter().any(|(n, _)| n == "specversion") {
            return Err(Refusal::NotACloudEvent);
        }
        let mut values: Vec<(String, Option<String>)> = Vec::with_capacity(self.attributes.len());
        for (name, raw) in self.attributes {
            let value = Collected::decode_owned(self.percent, &name, raw)?;
            values.push((name, Some(value)));
        }
        let mut take = |n: &str| values.iter_mut().find(|(name, _)| name == n).and_then(|(_, v)| v.take());
        match take("specversion").as_deref() {
            Some(crate::SPEC_VERSION) => {}
            Some(other) => return Err(Refusal::Unsupported { specversion: other.into() }),
            None => return Err(Refusal::NotACloudEvent),
        }
        if take("datacontenttype").is_some() {
            return Err(Refusal::invalid(
                "datacontenttype",
                "MUST NOT be a ce- header in binary mode; it is the content-type header [HTTP §3.1.1, KAFKA §3.2.1]",
            ));
        }
        let id = take("id").ok_or_else(|| Refusal::missing("id"))?;
        if id.len() > limits.id_bytes {
            return Err(Refusal::too_large("id_bytes", limits.id_bytes, id.len()));
        }
        let source = take("source").ok_or_else(|| Refusal::missing("source"))?;
        let ty = take("type").ok_or_else(|| Refusal::missing("type"))?;
        let mut b = EventBuilder::new(id, source, ty);
        if let Some(ct) = self.content_type {
            b = b.datacontenttype(ct);
        }
        for (name, value) in values {
            let Some(value) = value else { continue };
            b = match name.as_str() {
                "dataschema" => b.dataschema(value),
                "subject" => b.subject(value),
                "time" => b.time(value),
                _ => b.extension(name, Value::String(value.into())),
            };
        }
        if let Some(body) = body {
            b = b.data(Data::binary(body));
        }
        b.build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIN: [(&str, &str); 4] =
        [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/s"), ("CE-Type", "t")];

    #[test]
    fn binary_reads_and_detects() {
        let e = read(&BIN, b"").unwrap();
        assert_eq!(e.ty(), "t");
        assert!(e.data().is_none());
        assert_eq!(
            read(&[("content-type", "application/json")], b"{}").unwrap_err(),
            Refusal::NotACloudEvent
        );
        let mut h = BIN.to_vec();
        h.push(("ce-id", "2"));
        assert_eq!(read(&h, b"").unwrap_err().code(), "duplicate-attribute");
        let mut h = BIN.to_vec();
        h.push(("ce-data", "x"));
        assert_eq!(read(&h, b"").unwrap_err().code(), "invalid-name");
        let mut h = BIN.to_vec();
        h.push(("ce-datacontenttype", "text/plain"));
        assert_eq!(read(&h, b"").unwrap_err().attribute(), Some("datacontenttype"));
        let mut h = BIN.to_vec();
        h.push(("ce-subject", "%C0%A0"));
        assert_eq!(read(&h, b"").unwrap_err().attribute(), Some("subject"));
    }

    #[test]
    fn batch_needs_read_batch() {
        let h = [("content-type", "application/cloudevents-batch+json")];
        assert_eq!(read(&h, b"[]").unwrap_err(), Refusal::Batch);
        #[cfg(feature = "json")]
        assert_eq!(read_batch(&h, b"[]").unwrap().len(), 0);
        assert_eq!(read_batch(&BIN, b"").unwrap().len(), 1);
    }

    #[test]
    fn limits_apply_to_headers_and_body() {
        let small = Limits { event_bytes: 64, ..Limits::DEFAULT };
        assert_eq!(read_with(&small, &BIN, &[0; 64]).unwrap_err().code(), "too-large");
        let few = Limits { attributes: 3, ..Limits::DEFAULT };
        assert_eq!(read_with(&few, &BIN, b"").unwrap_err().code(), "too-large");
    }

    #[test]
    fn binary_writes_percent_encoded_headers() {
        let e = Event::builder("1", "/s", "t").subject("a b \"c\" 100% ä").extension("n", 5).build().unwrap();
        let m = binary(&e);
        assert_eq!(m.header("ce-subject"), Some("a%20b%20%22c%22%20100%25%20%C3%A4"));
        assert_eq!(m.header("ce-n"), Some("5"));
        assert!(m.headers.iter().all(|(_, v)| v.bytes().all(|b| (0x21..=0x7e).contains(&b))));
        assert_eq!(read(&m.headers, &m.body).unwrap(), e);
    }

    #[cfg(feature = "json")]
    #[test]
    fn structured_headers_must_agree() {
        let e = Event::builder("1", "/s", "t").build().unwrap();
        let mut m = structured(&e);
        assert_eq!(read(&m.headers, &m.body).unwrap(), e);
        m.headers.push(("ce-type".into(), "t".into()));
        assert!(read(&m.headers, &m.body).is_ok());
        m.headers.push(("ce-id".into(), "2".into()));
        assert_eq!(read(&m.headers, &m.body).unwrap_err().attribute(), Some("id"));
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_data_gets_its_implied_content_type_in_binary_mode() {
        let e = Event::builder("1", "/s", "t").data(Data::json(&[1, 2]).unwrap()).build().unwrap();
        let m = binary(&e);
        assert_eq!(m.header("content-type"), Some("application/json"));
        assert_eq!(read(&m.headers, &m.body).unwrap(), e);
    }
}
