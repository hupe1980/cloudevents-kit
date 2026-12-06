//! The checked event.

use alloc::{boxed::Box, vec::Vec};
use core::fmt;

use crate::{Data, DataKind, EventBuilder, Timestamp, Value, refusal::Escaped, value::View};
#[cfg(feature = "json")]
use crate::{Refusal, codec::media};

/// A CloudEvent that satisfies every MUST of the specification.
///
/// An `Event` exists only through [`Event::builder`] or a reader ([`http::read`],
/// [`kafka::read`], [`json::from_slice`]), and both check every value, so code that
/// holds an `Event` never checks again. `specversion` is always `1.0`.
///
/// Equality is CloudEvents equality: attributes by canonical string (`time` by instant,
/// `datacontenttype` case-insensitively, a JSON event without one as
/// `application/json`), data by bytes, with no data equal to empty data (HTTP binary
/// mode cannot tell them apart). So an event equals itself after any trip through a
/// format or binding.
///
/// `Display` is one escaped line for logs (`type id from source`); `Debug` shows every
/// attribute and the data's kind and length, never its content.
///
/// [`http::read`]: crate::http::read
/// [`kafka::read`]: crate::kafka::read
/// [`json::from_slice`]: crate::json::from_slice
#[derive(Clone)]
pub struct Event {
    pub(crate) id: Box<str>,
    pub(crate) source: Box<str>,
    pub(crate) ty: Box<str>,
    pub(crate) datacontenttype: Option<Box<str>>,
    pub(crate) dataschema: Option<Box<str>>,
    pub(crate) subject: Option<Box<str>>,
    pub(crate) time: Option<Timestamp>,
    /// Sorted by name, names unique, never a core name or `data`.
    pub(crate) extensions: Vec<(Box<str>, Value)>,
    pub(crate) data: Option<Data>,
}

/// The core attribute names, `specversion` included [CE §Context Attributes].
pub(crate) const CORE: [&str; 8] =
    ["id", "source", "specversion", "type", "datacontenttype", "dataschema", "subject", "time"];

impl Event {
    /// Starts an event from its three required attributes. They are positional so they
    /// cannot be forgotten; [`EventBuilder::build`] checks them with everything else.
    ///
    /// ```
    /// # fn main() -> Result<(), cloudevents_kit::Refusal> {
    /// use cloudevents_kit::{Data, Event};
    ///
    /// let event = Event::builder("A234-1234-1234", "/mycontext", "com.example.someevent")
    ///     .subject("larry")
    ///     .data(Data::text("hello"))
    ///     .datacontenttype("text/plain")
    ///     .build()?;
    /// assert_eq!(event.subject(), Some("larry"));
    /// # Ok(()) }
    /// ```
    pub fn builder(
        id: impl Into<alloc::string::String>,
        source: impl Into<alloc::string::String>,
        ty: impl Into<alloc::string::String>,
    ) -> EventBuilder {
        EventBuilder::new(id.into(), source.into(), ty.into())
    }

    /// A builder holding this event, to add, change or remove attributes. The data is
    /// moved, not copied.
    pub fn into_builder(self) -> EventBuilder {
        EventBuilder::from_event(self)
    }

    /// `id`: with `source`, identifies the event.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// `source`, a URI-reference. A claim by the sender, not an authenticated identity.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// `type`.
    #[doc(alias = "type")]
    pub fn ty(&self) -> &str {
        &self.ty
    }

    /// `specversion`: always `1.0`.
    pub fn specversion(&self) -> &'static str {
        crate::SPEC_VERSION
    }

    /// `datacontenttype`, as sent.
    pub fn datacontenttype(&self) -> Option<&str> {
        self.datacontenttype.as_deref()
    }

    /// `dataschema`, an absolute URI. Never dereferenced by this crate.
    pub fn dataschema(&self) -> Option<&str> {
        self.dataschema.as_deref()
    }

    /// `subject`.
    pub fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }

    /// `time`, with the text as sent.
    pub fn time(&self) -> Option<&Timestamp> {
        self.time.as_ref()
    }

    /// An extension attribute by name. Core attributes have their own accessors.
    pub fn extension(&self, name: &str) -> Option<&Value> {
        self.extensions
            .binary_search_by(|(n, _)| (**n).cmp(name))
            .ok()
            .and_then(|i| self.extensions.get(i))
            .map(|(_, v)| v)
    }

    /// Every extension attribute, sorted by name.
    pub fn extensions(&self) -> impl ExactSizeIterator<Item = (&str, &Value)> {
        self.extensions.iter().map(|(n, v)| (&**n, v))
    }

    /// The data, if any.
    pub fn data(&self) -> Option<&Data> {
        self.data.as_ref()
    }

    /// The data, consuming the event.
    pub fn into_data(self) -> Option<Data> {
        self.data
    }

    /// Decodes the data as JSON into `T` with serde.
    ///
    /// The data is JSON when `datacontenttype` says so (`*/json`, `*/*+json`), or when
    /// it is absent and the data came as JSON (a JSON `data` member or [`Data::json`]);
    /// bytes without a content type are not assumed to be JSON [JSON §3.1.2].
    ///
    /// # Errors
    ///
    /// [`Refusal::Missing`] without data, [`Refusal::Invalid`] (`datacontenttype`) when
    /// the data is not JSON, [`Refusal::Malformed`] when it does not decode into `T`
    /// (the message names line and column, never the data).
    #[cfg(feature = "json")]
    pub fn data_as<T: serde::de::DeserializeOwned>(&self) -> Result<T, Refusal> {
        let data = self.data.as_ref().ok_or_else(|| Refusal::missing("data"))?;
        let is_json = match self.datacontenttype.as_deref() {
            Some(ct) => media::is_json(ct),
            None => data.kind() == DataKind::Json,
        };
        if !is_json {
            return Err(Refusal::invalid(
                "datacontenttype",
                "does not declare JSON, so the data is not decoded as JSON [JSON §3.1.2]",
            ));
        }
        serde_json::from_slice(data.as_bytes()).map_err(|e| {
            Refusal::malformed(alloc::format!(
                "the data does not decode into the requested type ({}) at line {} column {}",
                crate::json::category(&e),
                e.line(),
                e.column()
            ))
        })
    }

    /// The content type that applies: `datacontenttype`, or `application/json` for JSON
    /// data without one [JSON §3.1.2].
    pub(crate) fn effective_datacontenttype(&self) -> Option<&str> {
        match (&self.datacontenttype, &self.data) {
            (Some(ct), _) => Some(ct),
            (None, Some(d)) if d.kind() == DataKind::Json => Some("application/json"),
            _ => None,
        }
    }

    /// Any attribute, core or extension, as its canonical string.
    pub(crate) fn view(&self, name: &str) -> Option<View<'_>> {
        fn s(o: Option<&str>) -> Option<View<'_>> {
            o.map(View::Str)
        }
        match name {
            "id" => Some(View::Str(&self.id)),
            "source" => Some(View::Str(&self.source)),
            "specversion" => Some(View::Str(crate::SPEC_VERSION)),
            "type" => Some(View::Str(&self.ty)),
            "datacontenttype" => s(self.datacontenttype.as_deref()),
            "dataschema" => s(self.dataschema.as_deref()),
            "subject" => s(self.subject.as_deref()),
            "time" => self.time.as_ref().map(|t| View::Str(t.as_str())),
            other => self.extension(other).map(Value::view),
        }
    }
}

impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        let ct_eq = match (self.effective_datacontenttype(), other.effective_datacontenttype()) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (a, b) => a == b,
        };
        self.id == other.id
            && self.source == other.source
            && self.ty == other.ty
            && ct_eq
            && self.dataschema == other.dataschema
            && self.subject == other.subject
            && self.time == other.time
            && self.extensions.len() == other.extensions.len()
            && self
                .extensions
                .iter()
                .zip(&other.extensions)
                .all(|((na, va), (nb, vb))| na == nb && va.view().same(vb.view()))
            && self.data.as_ref().map_or(&[][..], Data::as_bytes)
                == other.data.as_ref().map_or(&[][..], Data::as_bytes)
    }
}

impl Eq for Event {}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("Event");
        d.field("id", &self.id).field("source", &self.source).field("type", &self.ty);
        if let Some(v) = &self.datacontenttype {
            d.field("datacontenttype", v);
        }
        if let Some(v) = &self.dataschema {
            d.field("dataschema", v);
        }
        if let Some(v) = &self.subject {
            d.field("subject", v);
        }
        if let Some(v) = &self.time {
            d.field("time", v);
        }
        for (n, v) in &self.extensions {
            d.field(n, v);
        }
        if let Some(v) = &self.data {
            d.field("data", v);
        }
        d.finish()
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} from {}", Escaped(&self.ty), Escaped(&self.id), Escaped(&self.source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{format, string::ToString};

    #[test]
    fn display_is_one_escaped_line() {
        let e = Event::builder("1", "/s", "t").build().unwrap();
        assert_eq!(e.to_string(), "t 1 from /s");
        let e = Event::builder("1\u{2028}x", "/s", "a.b").build().unwrap();
        assert_eq!(e.to_string(), "a.b 1\\u{2028}x from /s");
    }

    #[test]
    fn debug_hides_data() {
        let e = Event::builder("1", "/s", "t")
            .datacontenttype("text/plain")
            .data(Data::text("secret"))
            .build()
            .unwrap();
        let s = format!("{e:?}");
        assert!(!s.contains("secret") && s.contains("len: 6"), "{s}");
    }
}
