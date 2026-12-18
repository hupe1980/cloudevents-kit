//! The Kafka protocol binding \[KAFKA\] as pure functions: a record's headers and value
//! in, an event out; an event in, a key, headers and a value out.
//!
//! A record is structured when its `content-type` header starts with
//! `application/cloudevents`, binary otherwise. In binary mode attributes are `ce_`
//! headers with UTF-8 values, `content-type` is `datacontenttype`, the value is the data,
//! and an event without data is a record without a value (a tombstone on a compacted
//! topic).
//!
//! The key is always the caller's choice ([`Key`]): the specification makes the user's
//! key the default and mapping `partitionkey` to it opt-in [KAFKA §3.1].

use alloc::{string::String, vec::Vec};

use crate::{Event, Headers, Limits, Refusal, codec::media::Mode, http::Collected};

/// The Kafka record key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    /// No key: the producer's partitioner decides.
    None,
    /// These bytes.
    Given(&'a [u8]),
    /// The event's `partitionkey` [EXT partitioning]; an event without one is refused.
    /// The attribute stays in the event.
    PartitionKey,
}

/// A Kafka record to produce.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Record {
    /// The key.
    pub key: Option<Vec<u8>>,
    /// Header names and UTF-8 values.
    pub headers: Vec<(String, Vec<u8>)>,
    /// The value; `None` is a tombstone on a compacted topic.
    pub value: Option<Vec<u8>>,
}

fn key(event: &Event, key: Key<'_>) -> Result<Option<Vec<u8>>, Refusal> {
    match key {
        Key::None => Ok(None),
        Key::Given(k) => Ok(Some(k.to_vec())),
        Key::PartitionKey => event
            .partitionkey()
            .map(|k| Some(k.as_bytes().to_vec()))
            .ok_or_else(|| Refusal::missing("partitionkey")),
    }
}

/// Writes `event` in binary mode.
///
/// ```
/// # fn main() -> Result<(), cloudevents_kit::Refusal> {
/// use cloudevents_kit::{Event, kafka::{self, Key}};
///
/// let event = Event::builder("1", "/meters/7", "com.example.reading").partitionkey("meter-7").build()?;
/// let record = kafka::binary(&event, Key::PartitionKey)?;
/// assert_eq!(record.key.as_deref(), Some(&b"meter-7"[..]));
/// assert_eq!(record.value, None); // no data: a tombstone
/// assert_eq!(kafka::read(&record.headers, record.value.as_deref())?, event);
/// # Ok(()) }
/// ```
///
/// # Errors
///
/// [`Refusal::Missing`] (`partitionkey`) for [`Key::PartitionKey`] without one.
pub fn binary(event: &Event, key_choice: Key<'_>) -> Result<Record, Refusal> {
    let key = key(event, key_choice)?;
    let mut headers = Vec::with_capacity(8 + event.extensions.len());
    if let Some(ct) = event.effective_datacontenttype() {
        headers.push(("content-type".into(), ct.as_bytes().to_vec()));
    }
    for (name, value) in crate::http::attributes(event) {
        let mut n = String::with_capacity(3 + name.len());
        n.push_str("ce_");
        n.push_str(name);
        headers.push((n, value.into_owned().into_bytes()));
    }
    Ok(Record { key, headers, value: event.data().map(|d| d.as_bytes().to_vec()) })
}

/// Writes `event` in structured mode: `content-type: application/cloudevents+json`, the
/// JSON format as the value.
///
/// # Errors
///
/// [`Refusal::Missing`] (`partitionkey`) for [`Key::PartitionKey`] without one.
#[cfg(feature = "json")]
pub fn structured(event: &Event, key_choice: Key<'_>) -> Result<Record, Refusal> {
    Ok(Record {
        key: key(event, key_choice)?,
        headers: alloc::vec![(
            "content-type".into(),
            b"application/cloudevents+json; charset=utf-8".to_vec()
        )],
        value: Some(crate::json::to_vec(event)),
    })
}

/// Reads an event from a record's headers and value, with [`Limits::DEFAULT`].
///
/// # Errors
///
/// [`Refusal::NotACloudEvent`] without `ce_specversion` or a CloudEvents content type,
/// [`Refusal::Batch`] for a batch content type (Kafka has no batch mode), and every
/// refusal of the event's attributes.
pub fn read(headers: impl Headers, value: Option<&[u8]>) -> Result<Event, Refusal> {
    read_with(&Limits::DEFAULT, headers, value)
}

/// [`read`] with `limits`.
///
/// # Errors
///
/// As [`read`].
pub fn read_with(limits: &Limits, headers: impl Headers, value: Option<&[u8]>) -> Result<Event, Refusal> {
    let len = value.map_or(0, <[u8]>::len);
    let c = Collected::new(limits, headers, len, limits.event_bytes, "ce_", false)?;
    match c.mode() {
        Mode::Batch { .. } => Err(Refusal::Batch),
        Mode::Structured { json } => c.structured(limits, value.unwrap_or_default(), json),
        Mode::Binary => c.binary(limits, value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Data;

    #[test]
    fn keys() {
        let e = Event::builder("1", "/s", "t").build().unwrap();
        assert_eq!(binary(&e, Key::PartitionKey).unwrap_err(), Refusal::missing("partitionkey"));
        assert_eq!(binary(&e, Key::None).unwrap().key, None);
        assert_eq!(binary(&e, Key::Given(b"k")).unwrap().key.as_deref(), Some(&b"k"[..]));
    }

    #[test]
    fn binary_round_trip_keeps_bytes_and_empty_values() {
        let e = Event::builder("1", "/s", "t")
            .datacontenttype("application/octet-stream")
            .data(Data::binary(&[0u8, 1, 2][..]))
            .subject("ä b")
            .build()
            .unwrap();
        let r = binary(&e, Key::None).unwrap();
        assert!(r.headers.iter().any(|(n, v)| n == "ce_subject" && v == "ä b".as_bytes()));
        assert_eq!(read(&r.headers, r.value.as_deref()).unwrap(), e);
        let empty = Event::builder("1", "/s", "t").data(Data::binary(Vec::new())).build().unwrap();
        let r = binary(&empty, Key::None).unwrap();
        assert_eq!(r.value.as_deref(), Some(&[][..]));
        assert_eq!(read(&r.headers, r.value.as_deref()).unwrap().data().map(Data::len), Some(0));
    }

    #[test]
    fn prefix_is_exact() {
        let h = [("CE_specversion", "1.0"), ("ce_id", "1"), ("ce_source", "/s"), ("ce_type", "t")];
        assert_eq!(read(&h, None).unwrap_err(), Refusal::NotACloudEvent);
    }

    #[cfg(feature = "json")]
    #[test]
    fn structured_round_trip() {
        let e = Event::builder("1", "/s", "t").partitionkey("p").build().unwrap();
        let r = structured(&e, Key::PartitionKey).unwrap();
        assert_eq!(r.key.as_deref(), Some(&b"p"[..]));
        assert_eq!(read(&r.headers, r.value.as_deref()).unwrap(), e);
    }
}
