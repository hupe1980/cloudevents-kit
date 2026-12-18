//! Building and changing events.

use alloc::{boxed::Box, string::String, vec::Vec};

use crate::{
    Data, DataKind, Event, Refusal, Timestamp, Value,
    codec::{media, uri},
    event::CORE,
    is_valid_attribute_name,
    value::{NOT_URI, NOT_URI_REF, check_string},
};

pub(crate) mod sealed {
    pub trait Sealed {}
}

/// What [`EventBuilder::time`] accepts: a [`Timestamp`], RFC 3339 text, and with the
/// `jiff` or `time` feature their timestamp types.
pub trait IntoTimestamp: sealed::Sealed {
    /// The timestamp, or why it is not one.
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] if the value is not a valid RFC 3339 timestamp.
    fn into_timestamp(self) -> Result<Timestamp, Refusal>;
}

impl sealed::Sealed for Timestamp {}
impl IntoTimestamp for Timestamp {
    fn into_timestamp(self) -> Result<Timestamp, Refusal> {
        Ok(self)
    }
}

impl sealed::Sealed for &Timestamp {}
impl IntoTimestamp for &Timestamp {
    fn into_timestamp(self) -> Result<Timestamp, Refusal> {
        Ok(self.clone())
    }
}

impl sealed::Sealed for &str {}
impl IntoTimestamp for &str {
    fn into_timestamp(self) -> Result<Timestamp, Refusal> {
        Timestamp::parse(self)
    }
}

impl sealed::Sealed for String {}
impl IntoTimestamp for String {
    fn into_timestamp(self) -> Result<Timestamp, Refusal> {
        Timestamp::parse(&self)
    }
}

/// Builds an [`Event`]. Setters never fail; [`build`](EventBuilder::build) checks every
/// value and returns the first refusal, so there is no partially valid event.
///
/// Setters for the documented extensions use the attribute's wire name
/// (`partitionkey`, `traceparent`, …) and promise that the typed accessor reads the value
/// back: `build` refuses what [`Event::traceparent`], [`classification`](Event::classification),
/// [`auth`](Event::auth), [`dataref`](Event::dataref) or [`deprecation`](Event::deprecation)
/// would refuse. [`extension`](EventBuilder::extension) sets any attribute and checks
/// only its type, as a reader does. Setting an attribute twice keeps the last value.
#[derive(Debug, Clone)]
#[must_use = "an EventBuilder does nothing until `build` is called"]
pub struct EventBuilder {
    id: String,
    source: String,
    ty: String,
    datacontenttype: Option<String>,
    dataschema: Option<String>,
    subject: Option<String>,
    time: Option<Timestamp>,
    extensions: Vec<(String, Value)>,
    data: Option<Data>,
    error: Option<Refusal>,
    /// The extension groups a typed setter touched; `build` runs their accessors' rules.
    checks: u8,
}

/// Extension groups whose typed accessor has a rule.
const TRACE: u8 = 1;
const CLASSIFY: u8 = 1 << 1;
const AUTH: u8 = 1 << 2;
const DATAREF: u8 = 1 << 3;
const DEPRECATION: u8 = 1 << 4;

impl EventBuilder {
    pub(crate) fn new(id: String, source: String, ty: String) -> Self {
        EventBuilder {
            id,
            source,
            ty,
            datacontenttype: None,
            dataschema: None,
            subject: None,
            time: None,
            extensions: Vec::new(),
            data: None,
            error: None,
            checks: 0,
        }
    }

    pub(crate) fn from_event(e: Event) -> Self {
        EventBuilder {
            id: e.id.into(),
            source: e.source.into(),
            ty: e.ty.into(),
            datacontenttype: e.datacontenttype.map(Into::into),
            dataschema: e.dataschema.map(Into::into),
            subject: e.subject.map(Into::into),
            time: e.time,
            extensions: e.extensions.into_iter().map(|(n, v)| (n.into(), v)).collect(),
            data: e.data,
            error: None,
            checks: 0,
        }
    }

    /// A typed setter: sets the extension and marks its group for `build`.
    fn typed(mut self, group: u8, name: &str, value: Value) -> Self {
        self.checks |= group;
        self.extension(name, value)
    }

    fn fail(&mut self, r: Refusal) {
        if self.error.is_none() {
            self.error = Some(r);
        }
    }

    /// Replaces `id`.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }

    /// Replaces `source`.
    pub fn source(mut self, source: impl Into<String>) -> Self {
        self.source = source.into();
        self
    }

    /// Replaces `type`.
    #[doc(alias = "type")]
    pub fn ty(mut self, ty: impl Into<String>) -> Self {
        self.ty = ty.into();
        self
    }

    /// `datacontenttype`: an RFC 2046 media type such as `application/json`.
    pub fn datacontenttype(mut self, v: impl Into<String>) -> Self {
        self.datacontenttype = Some(v.into());
        self
    }

    /// `dataschema`: an absolute URI.
    pub fn dataschema(mut self, v: impl Into<String>) -> Self {
        self.dataschema = Some(v.into());
        self
    }

    /// `subject`.
    pub fn subject(mut self, v: impl Into<String>) -> Self {
        self.subject = Some(v.into());
        self
    }

    /// `time`: a [`Timestamp`], RFC 3339 text, or (with features) a `jiff::Timestamp` or
    /// `time::OffsetDateTime`.
    pub fn time(mut self, t: impl IntoTimestamp) -> Self {
        match t.into_timestamp() {
            Ok(t) => self.time = Some(t),
            Err(r) => self.fail(r),
        }
        self
    }

    /// Any extension attribute. A core attribute's name or `data` is refused at build.
    pub fn extension(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        let name = name.into();
        let value = value.into();
        match self.extensions.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = value,
            None => self.extensions.push((name, value)),
        }
        self
    }

    /// Removes an optional attribute (core or extension). Removing `id`, `source` or
    /// `type` is refused at build.
    pub fn remove(mut self, name: &str) -> Self {
        match name {
            "datacontenttype" => self.datacontenttype = None,
            "dataschema" => self.dataschema = None,
            "subject" => self.subject = None,
            "time" => self.time = None,
            "id" | "source" | "type" | "specversion" => {
                self.fail(Refusal::invalid(
                    name,
                    "is required and cannot be removed [CE §Required Attributes]",
                ));
            }
            other => self.extensions.retain(|(n, _)| n != other),
        }
        self
    }

    /// The data. See [`Data`] for the forms; `build` refuses text whose content type is
    /// JSON or absent (it would read back as a JSON string).
    pub fn data(mut self, data: Data) -> Self {
        self.data = Some(data);
        self
    }

    /// Removes the data.
    pub fn no_data(mut self) -> Self {
        self.data = None;
        self
    }

    /// `partitionkey` [EXT partitioning].
    pub fn partitionkey(self, v: impl Into<String>) -> Self {
        self.extension("partitionkey", Value::from(v.into()))
    }

    /// `dataclassification` [EXT data-classification]: `public`, `internal`,
    /// `confidential`, `restricted`, or a value of your own.
    pub fn dataclassification(self, level: impl Into<String>) -> Self {
        self.typed(CLASSIFY, "dataclassification", Value::from(level.into()))
    }

    /// `dataregulation` [EXT data-classification]: the regulations, written as the
    /// comma-delimited list the extension defines (`GDPR,HIPAA`).
    pub fn dataregulation(self, regulations: &[&str]) -> Self {
        self.typed(CLASSIFY, "dataregulation", Value::from(regulations.join(",")))
    }

    /// `datacategory` [EXT data-classification], such as `standard` or `sensitive`.
    pub fn datacategory(self, category: impl Into<String>) -> Self {
        self.typed(CLASSIFY, "datacategory", Value::from(category.into()))
    }

    /// `correlationid` [EXT correlation].
    pub fn correlationid(self, v: impl Into<String>) -> Self {
        self.extension("correlationid", Value::from(v.into()))
    }

    /// `causationid` [EXT correlation].
    pub fn causationid(self, v: impl Into<String>) -> Self {
        self.extension("causationid", Value::from(v.into()))
    }

    /// Marks this event as caused by `cause` [EXT correlation]: `causationid` becomes the
    /// cause's `id`, and `correlationid` continues the cause's chain, or starts it at
    /// the cause's `id`.
    pub fn caused_by(self, cause: &Event) -> Self {
        let chain = cause.correlation().and_then(|c| c.correlationid).unwrap_or(&cause.id);
        let chain = String::from(chain);
        self.correlationid(chain).causationid(&*cause.id)
    }

    /// `authtype` [EXT authcontext]: `app_user`, `user`, `service_account`, `api_key`,
    /// `system`, `unauthenticated`, `unknown`, or another.
    pub fn authtype(self, v: impl Into<String>) -> Self {
        self.typed(AUTH, "authtype", Value::from(v.into()))
    }

    /// `authid` [EXT authcontext].
    pub fn authid(self, v: impl Into<String>) -> Self {
        self.typed(AUTH, "authid", Value::from(v.into()))
    }

    /// `authclaims` [EXT authcontext]. It MUST NOT carry credentials.
    pub fn authclaims(self, v: impl Into<String>) -> Self {
        self.typed(AUTH, "authclaims", Value::from(v.into()))
    }

    /// `traceparent` [EXT distributed-tracing]: the W3C Trace Context of the trace that
    /// started the chain. `build` refuses a value that is not one
    /// ([`is_traceparent`](crate::ext::is_traceparent)).
    pub fn traceparent(self, v: impl Into<String>) -> Self {
        self.typed(TRACE, "traceparent", Value::from(v.into()))
    }

    /// `tracestate` [EXT distributed-tracing].
    pub fn tracestate(self, v: impl Into<String>) -> Self {
        self.extension("tracestate", Value::from(v.into()))
    }

    /// `sequence` [EXT sequence]: orders events of one `source` lexicographically.
    pub fn sequence(self, v: impl Into<String>) -> Self {
        self.extension("sequence", Value::from(v.into()))
    }

    /// `dataref` [EXT dataref]: where the data can be fetched (claim check).
    pub fn dataref(self, v: &str) -> Self {
        self.typed(DATAREF, "dataref", Value::UriRef(v.into()))
    }

    /// `deprecated: true` [EXT deprecation]. Set `deprecationfrom`,
    /// `deprecationsunset` and `deprecationmigration` with
    /// [`extension`](EventBuilder::extension).
    pub fn deprecated(self) -> Self {
        self.typed(DEPRECATION, "deprecated", Value::Boolean(true))
    }

    /// Checks every value and returns the event, or the first refusal.
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] for a value that breaks its type or a format rule,
    /// [`Refusal::InvalidName`] for a bad or reserved extension name, and, for an
    /// extension set by its typed setter, the typed accessor's refusal
    /// ([`Refusal::Invalid`] or [`Refusal::Missing`]).
    pub fn build(self) -> Result<Event, Refusal> {
        if let Some(r) = self.error {
            return Err(r);
        }
        non_empty_string("id", &self.id)?;
        if self.source.is_empty() {
            return Err(Refusal::invalid("source", "MUST be a non-empty URI-reference [CE §source]"));
        }
        if !uri::is_uri_reference(&self.source) {
            return Err(Refusal::invalid("source", NOT_URI_REF));
        }
        non_empty_string("type", &self.ty)?;
        if self.datacontenttype.as_deref().is_some_and(|ct| !media::is_valid(ct)) {
            return Err(Refusal::invalid(
                "datacontenttype",
                "is not a media type [RFC 2046, CE §datacontenttype]",
            ));
        }
        if self.dataschema.as_deref().is_some_and(|s| s.is_empty() || !uri::is_absolute_uri(s)) {
            return Err(Refusal::invalid("dataschema", NOT_URI));
        }
        if let Some(s) = &self.subject {
            non_empty_string("subject", s)?;
        }
        let mut extensions: Vec<(Box<str>, Value)> = Vec::with_capacity(self.extensions.len());
        for (name, value) in self.extensions {
            if !is_valid_attribute_name(&name) || name == "data" || CORE.contains(&name.as_str()) {
                return Err(Refusal::InvalidName { name: name.into() });
            }
            value.check(&name)?;
            extensions.push((name.into(), value));
        }
        extensions.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some(data) = &self.data {
            let json_type = self.datacontenttype.as_deref().is_none_or(media::is_json);
            match data.kind() {
                DataKind::Text if json_type => {
                    return Err(Refusal::invalid(
                        "data",
                        "is text, which needs a non-JSON datacontenttype; use Data::json for JSON [JSON §3.1]",
                    ));
                }
                DataKind::Json if !json_type => {
                    return Err(Refusal::invalid(
                        "data",
                        "is JSON, but datacontenttype does not declare JSON; use Data::text or Data::binary [JSON §3.1]",
                    ));
                }
                _ => {}
            }
        }
        let event = Event {
            id: self.id.into(),
            source: self.source.into(),
            ty: self.ty.into(),
            datacontenttype: self.datacontenttype.map(Into::into),
            dataschema: self.dataschema.map(Into::into),
            subject: self.subject.map(Into::into),
            time: self.time,
            extensions,
            data: self.data,
        };
        if self.checks != 0 {
            typed_rules(&event, self.checks)?;
        }
        Ok(event)
    }
}

/// The rules of the extension groups a typed setter touched: what the typed accessor
/// would refuse is refused here, so an emitter cannot write what a receiver drops.
fn typed_rules(event: &Event, checks: u8) -> Result<(), Refusal> {
    if checks & TRACE != 0
        && event.extension("traceparent").is_some_and(|v| !v.as_str().is_some_and(crate::ext::is_traceparent))
    {
        return Err(Refusal::invalid(
            "traceparent",
            "is not a W3C traceparent [W3C Trace Context §3.2, EXT distributed-tracing]",
        ));
    }
    if checks & CLASSIFY != 0 {
        event.classification()?;
    }
    if checks & AUTH != 0 {
        event.auth()?;
    }
    if checks & DATAREF != 0 {
        event.dataref()?;
    }
    if checks & DEPRECATION != 0 {
        event.deprecation()?;
    }
    Ok(())
}

fn non_empty_string(attribute: &str, s: &str) -> Result<(), Refusal> {
    if s.is_empty() {
        return Err(Refusal::invalid(attribute, "MUST be a non-empty String [CE §Context Attributes]"));
    }
    check_string(attribute, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_and_type_rules() {
        let ok = || Event::builder("1", "/s", "t");
        assert!(ok().build().is_ok());
        assert_eq!(Event::builder("", "/s", "t").build().unwrap_err().attribute(), Some("id"));
        assert_eq!(Event::builder("1", "a b", "t").build().unwrap_err().attribute(), Some("source"));
        assert_eq!(Event::builder("1", "/s", "t\u{0}").build().unwrap_err().attribute(), Some("type"));
        assert_eq!(ok().subject("").build().unwrap_err().attribute(), Some("subject"));
        assert_eq!(ok().dataschema("/rel").build().unwrap_err().attribute(), Some("dataschema"));
        assert_eq!(ok().datacontenttype("json").build().unwrap_err().attribute(), Some("datacontenttype"));
        assert_eq!(ok().time("yesterday").build().unwrap_err().attribute(), Some("time"));
        for bad in ["Id", "partition_key", "data", "subject", "specversion", ""] {
            assert!(matches!(ok().extension(bad, "x").build(), Err(Refusal::InvalidName { .. })), "{bad}");
        }
        assert!(ok().extension("x", Value::Uri("/rel".into())).build().is_err());
        assert!(ok().remove("id").build().is_err());
    }

    #[test]
    fn data_needs_a_fitting_content_type() {
        let ok = || Event::builder("1", "/s", "t");
        assert!(ok().data(Data::text("hi")).build().is_err());
        assert!(ok().datacontenttype("application/json").data(Data::text("hi")).build().is_err());
        assert!(ok().datacontenttype("text/plain").data(Data::text("hi")).build().is_ok());
        assert!(ok().data(Data::binary(&[1u8][..])).build().is_ok());
    }

    #[test]
    fn setters_replace_and_sort() {
        let e = Event::builder("1", "/s", "t")
            .extension("b", 1)
            .extension("a", true)
            .extension("b", 2)
            .build()
            .unwrap();
        let names: Vec<&str> = e.extensions().map(|(n, _)| n).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(e.extension("b"), Some(&Value::Integer(2)));
    }

    #[test]
    fn caused_by_continues_the_chain() {
        let first = Event::builder("c1", "/s", "t").build().unwrap();
        let second = Event::builder("e2", "/s", "t").caused_by(&first).build().unwrap();
        let c = second.correlation().unwrap();
        assert_eq!((c.correlationid, c.causationid), (Some("c1"), Some("c1")));
        let third = Event::builder("e3", "/s", "t").caused_by(&second).build().unwrap();
        let c = third.correlation().unwrap();
        assert_eq!((c.correlationid, c.causationid), (Some("c1"), Some("e2")));
    }

    #[test]
    fn into_builder_round_trips() {
        let e = Event::builder("1", "/s", "t").subject("x").extension("a", 1).build().unwrap();
        let again = e.clone().into_builder().tracestate("x=1").build().unwrap();
        assert_eq!(again.subject(), Some("x"));
        assert_eq!(again.into_builder().remove("tracestate").build().unwrap(), e);
    }

    const TP: &str = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

    #[test]
    fn typed_setters_refuse_what_their_accessor_refuses() {
        let ok = || Event::builder("1", "/s", "t");
        let attribute = |b: EventBuilder| b.build().unwrap_err().attribute().map(String::from);
        assert_eq!(attribute(ok().traceparent("00-abc")).as_deref(), Some("traceparent"));
        assert_eq!(attribute(ok().traceparent(TP.replace("00-", "ff-"))).as_deref(), Some("traceparent"));
        assert!(ok().traceparent(TP).build().is_ok());
        assert!(ok().traceparent(alloc::format!("01{}-later", &TP[2..])).build().is_ok());
        assert_eq!(attribute(ok().authid("u1")).as_deref(), Some("authtype"));
        assert!(ok().authid("u1").authtype("user").build().is_ok());
        assert_eq!(
            attribute(ok().dataclassification("internal").dataregulation(&["GD PR"])).as_deref(),
            Some("dataregulation")
        );
        assert_eq!(attribute(ok().datacategory("x")).as_deref(), Some("dataclassification"));
        assert!(ok().dataclassification("internal").dataregulation(&["GDPR"]).build().is_ok());
        assert_eq!(attribute(ok().dataref("a b")).as_deref(), Some("dataref"));
        let sunset_first = ok()
            .deprecated()
            .extension("deprecationfrom", "2026-02-01T00:00:00Z")
            .extension("deprecationsunset", "2026-01-01T00:00:00Z");
        assert_eq!(attribute(sunset_first).as_deref(), Some("deprecationsunset"));
    }

    #[test]
    fn extension_and_readers_stay_lenient() {
        let ok = || Event::builder("1", "/s", "t");
        for (name, value) in [("traceparent", "00-abc"), ("authid", "u1"), ("dataregulation", "GD PR")] {
            assert!(ok().extension(name, value).build().is_ok(), "{name}");
        }
        // A typed setter overwritten by `extension` is still checked: a typed setter ran.
        assert!(ok().traceparent(TP).extension("traceparent", "x").build().is_err());
        // `into_builder` starts unmarked; an old invalid sibling surfaces only when a
        // typed setter of its group runs.
        let read = ok().extension("authid", "u1").build().unwrap();
        assert!(read.clone().into_builder().subject("s").build().is_ok());
        assert!(read.into_builder().authclaims("c").build().is_err());
        // Removing the whole group leaves nothing to check.
        assert!(ok().traceparent("bad").remove("traceparent").build().is_ok());
    }
}
