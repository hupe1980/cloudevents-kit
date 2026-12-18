//! Typed accessors for the documented extensions \[EXT\].
//!
//! The documented extensions "have no official standing and might be changed, or
//! removed, at any time" [EXT README]. So they are not fields: every extension lives in
//! the event's attribute map, reading an event never fails on an extension's own rule,
//! and an accessor checks the rule when it is called. A [`Profile`](crate::Profile) that
//! requires an attribute makes it mandatory.
//!
//! Simple attributes read like fields and return `Option<&str>` (`None` also when a
//! JSON sender used a number or a boolean); grouped ones return a small view and an
//! error when the attribute is present but breaks its rule.

use crate::{Event, Refusal, Timestamp, Value, codec::uri, value::NOT_URI};

/// The data classification extension's RECOMMENDED levels, least to most restricted.
pub const CLASSIFICATION_LEVELS: &[&str] = &["public", "internal", "confidential", "restricted"];

/// The data classification extension's attributes [EXT data-classification].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification<'a> {
    /// `dataclassification`.
    pub level: &'a str,
    /// `dataregulation`, the raw comma-delimited list; see
    /// [`regulations`](Classification::regulations).
    pub regulation: Option<&'a str>,
    /// `datacategory`.
    pub category: Option<&'a str>,
}

impl<'a> Classification<'a> {
    /// The entries of `dataregulation`, trimmed.
    pub fn regulations(&self) -> impl Iterator<Item = &'a str> {
        self.regulation.into_iter().flat_map(|r| r.split(',')).map(str::trim)
    }
}

/// The correlation extension's attributes [EXT correlation].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Correlation<'a> {
    /// `correlationid`: the chain this event belongs to.
    pub correlationid: Option<&'a str>,
    /// `causationid`: the `id` of the event that caused this one.
    pub causationid: Option<&'a str>,
}

/// `authtype` [EXT authcontext]: the seven RECOMMENDED values, or another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AuthType<'a> {
    /// `app_user`.
    AppUser,
    /// `user`.
    User,
    /// `service_account`.
    ServiceAccount,
    /// `api_key`.
    ApiKey,
    /// `system`.
    System,
    /// `unauthenticated`.
    Unauthenticated,
    /// `unknown`.
    Unknown,
    /// Any other value.
    Other(&'a str),
}

impl<'a> AuthType<'a> {
    fn parse(s: &'a str) -> Self {
        match s {
            "app_user" => AuthType::AppUser,
            "user" => AuthType::User,
            "service_account" => AuthType::ServiceAccount,
            "api_key" => AuthType::ApiKey,
            "system" => AuthType::System,
            "unauthenticated" => AuthType::Unauthenticated,
            "unknown" => AuthType::Unknown,
            other => AuthType::Other(other),
        }
    }

    /// The wire value.
    pub fn as_str(&self) -> &'a str {
        match self {
            AuthType::AppUser => "app_user",
            AuthType::User => "user",
            AuthType::ServiceAccount => "service_account",
            AuthType::ApiKey => "api_key",
            AuthType::System => "system",
            AuthType::Unauthenticated => "unauthenticated",
            AuthType::Unknown => "unknown",
            AuthType::Other(s) => s,
        }
    }
}

/// The auth context extension's attributes [EXT authcontext]. It describes who caused
/// the event; it is not a credential and does not secure anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthContext<'a> {
    /// `authtype`.
    pub authtype: AuthType<'a>,
    /// `authid`.
    pub authid: Option<&'a str>,
    /// `authclaims`.
    pub authclaims: Option<&'a str>,
}

/// The deprecation extension's attributes [EXT deprecation].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deprecation<'a> {
    /// `deprecationfrom`.
    pub from: Option<Timestamp>,
    /// `deprecationsunset`; never before `from`.
    pub sunset: Option<Timestamp>,
    /// `deprecationmigration`, an absolute URI.
    pub migration: Option<&'a str>,
}

impl Event {
    fn text(&self, name: &str) -> Option<&str> {
        self.extension(name).and_then(Value::as_str)
    }

    fn checked_text(&self, name: &str) -> Result<Option<&str>, Refusal> {
        match self.extension(name) {
            None => Ok(None),
            Some(v) => match v.as_str() {
                Some("") => Err(Refusal::invalid(name, "MUST be a non-empty String [EXT]")),
                Some(s) => Ok(Some(s)),
                None => Err(Refusal::invalid(name, "MUST be a String [EXT]")),
            },
        }
    }

    fn timestamp(&self, name: &str) -> Result<Option<Timestamp>, Refusal> {
        match self.extension(name) {
            None => Ok(None),
            Some(Value::Timestamp(t)) => Ok(Some(t.clone())),
            Some(Value::String(s)) => Timestamp::parse_for(name, s).map(Some),
            Some(_) => Err(Refusal::invalid(name, "MUST be a Timestamp [EXT deprecation]")),
        }
    }

    /// `partitionkey` [EXT partitioning].
    pub fn partitionkey(&self) -> Option<&str> {
        self.text("partitionkey")
    }

    /// `traceparent` [EXT distributed-tracing], as sent, when it is a W3C Trace Context
    /// `traceparent`: hand it to your OpenTelemetry propagator. `None` for one that is not:
    /// Trace Context says to ignore it and start a new trace; `extension("traceparent")`
    /// still has the text. A well-formed value is what the sender wrote, not proof of anything.
    pub fn traceparent(&self) -> Option<&str> {
        self.text("traceparent").filter(|s| is_traceparent(s))
    }

    /// `tracestate` [EXT distributed-tracing], as sent.
    pub fn tracestate(&self) -> Option<&str> {
        self.text("tracestate")
    }

    /// `sequence` [EXT sequence].
    pub fn sequence(&self) -> Option<&str> {
        self.text("sequence")
    }

    /// `correlationid` and `causationid` [EXT correlation]; `None` when neither is set.
    pub fn correlation(&self) -> Option<Correlation<'_>> {
        let c =
            Correlation { correlationid: self.text("correlationid"), causationid: self.text("causationid") };
        (c.correlationid.is_some() || c.causationid.is_some()).then_some(c)
    }

    /// The data classification extension [EXT data-classification].
    ///
    /// # Errors
    ///
    /// [`Refusal::Missing`] (`dataclassification`) when `dataregulation` or
    /// `datacategory` is set without it; [`Refusal::Invalid`] for an empty value or a
    /// `dataregulation` entry that is empty or has an internal space.
    pub fn classification(&self) -> Result<Option<Classification<'_>>, Refusal> {
        let level = self.checked_text("dataclassification")?;
        let regulation = self.checked_text("dataregulation")?;
        let category = self.checked_text("datacategory")?;
        let Some(level) = level else {
            return if regulation.is_some() || category.is_some() {
                Err(Refusal::missing("dataclassification"))
            } else {
                Ok(None)
            };
        };
        let c = Classification { level, regulation, category };
        for entry in c.regulations() {
            if entry.is_empty() || entry.contains([' ', '\t']) {
                return Err(Refusal::invalid(
                    "dataregulation",
                    "has an empty entry or one with an internal space [EXT data-classification]",
                ));
            }
        }
        Ok(Some(c))
    }

    /// The auth context extension [EXT authcontext].
    ///
    /// # Errors
    ///
    /// [`Refusal::Missing`] (`authtype`) when `authid` or `authclaims` is set without it;
    /// [`Refusal::Invalid`] for an empty or non-string value.
    pub fn auth(&self) -> Result<Option<AuthContext<'_>>, Refusal> {
        let authtype = self.checked_text("authtype")?;
        let authid = self.checked_text("authid")?;
        let authclaims = self.checked_text("authclaims")?;
        match authtype {
            Some(t) => Ok(Some(AuthContext { authtype: AuthType::parse(t), authid, authclaims })),
            None if authid.is_some() || authclaims.is_some() => Err(Refusal::missing("authtype")),
            None => Ok(None),
        }
    }

    /// The deprecation extension [EXT deprecation]; `None` when `deprecated` is absent.
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] when `deprecated` is not `true`, a time is not a timestamp,
    /// the sunset is before `from`, or the migration is not an absolute URI;
    /// [`Refusal::Missing`] (`deprecated`) when another deprecation attribute is set
    /// without it.
    pub fn deprecation(&self) -> Result<Option<Deprecation<'_>>, Refusal> {
        let flag = match self.extension("deprecated") {
            None => None,
            Some(Value::Boolean(true)) => Some(()),
            Some(Value::String(s)) if &**s == "true" => Some(()),
            Some(_) => return Err(Refusal::invalid("deprecated", "MUST be `true` [EXT deprecation]")),
        };
        let from = self.timestamp("deprecationfrom")?;
        let sunset = self.timestamp("deprecationsunset")?;
        let migration = self.checked_text("deprecationmigration")?;
        if flag.is_none() {
            return if from.is_some() || sunset.is_some() || migration.is_some() {
                Err(Refusal::missing("deprecated"))
            } else {
                Ok(None)
            };
        }
        if matches!((&from, &sunset), (Some(f), Some(s)) if s < f) {
            return Err(Refusal::invalid(
                "deprecationsunset",
                "MUST NOT be before deprecationfrom [EXT deprecation]",
            ));
        }
        if migration.is_some_and(|m| !uri::is_absolute_uri(m)) {
            return Err(Refusal::invalid("deprecationmigration", NOT_URI));
        }
        Ok(Some(Deprecation { from, sunset, migration }))
    }

    /// `dataref` [EXT dataref]: where the data can be fetched. Never fetched here.
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] if it is not a URI-reference.
    pub fn dataref(&self) -> Result<Option<&str>, Refusal> {
        match self.checked_text("dataref")? {
            Some(r) if !uri::is_uri_reference(r) => {
                Err(Refusal::invalid("dataref", crate::value::NOT_URI_REF))
            }
            other => Ok(other),
        }
    }
}

/// Whether `s` is a W3C Trace Context `traceparent` [W3C Trace Context §3.2]: the rule
/// [`Event::traceparent`] reads by and [`EventBuilder::traceparent`](crate::EventBuilder::traceparent)
/// writes by. Ask it before an event exists, with a span's context in hand.
///
/// `version-traceid-parentid-flags` in lower-case hex, ids not all zero, version `ff`
/// invalid; version `00` exactly 55 bytes, a later version at least 55 and continued
/// with `-`.
///
/// ```
/// use cloudevents_kit::ext::is_traceparent;
///
/// assert!(is_traceparent("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"));
/// assert!(!is_traceparent("00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01"));
/// ```
pub fn is_traceparent(s: &str) -> bool {
    let b = s.as_bytes();
    let hex = |r: Option<&[u8]>| r.is_some_and(|r| r.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
    let zero = |r: Option<&[u8]>| r.is_none_or(|r| r.iter().all(|&c| c == b'0'));
    let dashes = [2, 35, 52].iter().all(|&i| b.get(i) == Some(&b'-'));
    let (version, trace, parent, flags) = (b.get(0..2), b.get(3..35), b.get(36..52), b.get(53..55));
    let length = match version {
        Some(b"00") => b.len() == 55,
        Some(b"ff") => false,
        _ => b.len() == 55 || b.get(55) == Some(&b'-'),
    };
    dashes
        && length
        && hex(version)
        && hex(trace)
        && hex(parent)
        && hex(flags)
        && !zero(trace)
        && !zero(parent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Event;
    use alloc::vec::Vec;

    fn ev() -> crate::EventBuilder {
        Event::builder("1", "/s", "t")
    }

    #[test]
    fn classification_list() {
        let e =
            ev().dataclassification("confidential").dataregulation(&["GDPR", "ISO-27001"]).build().unwrap();
        let c = e.classification().unwrap().unwrap();
        assert_eq!(c.regulations().collect::<Vec<_>>(), ["GDPR", "ISO-27001"]);
        let e = ev().dataclassification("x").extension("dataregulation", " GDPR , HIPAA ").build().unwrap();
        assert_eq!(e.classification().unwrap().unwrap().regulations().collect::<Vec<_>>(), ["GDPR", "HIPAA"]);
        for bad in ["GDPR,", "GD PR", ",GDPR"] {
            let e =
                ev().extension("dataclassification", "x").extension("dataregulation", bad).build().unwrap();
            assert!(e.classification().is_err(), "{bad}");
        }
        let e = ev().extension("dataregulation", "GDPR").build().unwrap();
        assert!(matches!(e.classification(), Err(Refusal::Missing { .. })));
    }

    #[test]
    fn auth_is_open() {
        let e = ev().authtype("robot").authid("r1").build().unwrap();
        assert_eq!(e.auth().unwrap().unwrap().authtype, AuthType::Other("robot"));
        let e = ev().authtype("service_account").build().unwrap();
        assert_eq!(e.auth().unwrap().unwrap().authtype.as_str(), "service_account");
        assert!(ev().extension("authid", "x").build().unwrap().auth().is_err());
    }

    #[test]
    fn deprecation_rules() {
        let e = ev()
            .deprecated()
            .extension("deprecationfrom", "2026-01-01T00:00:00Z")
            .extension("deprecationsunset", "2026-06-01T00:00:00Z")
            .extension("deprecationmigration", "https://example.com/v2")
            .build()
            .unwrap();
        assert!(e.deprecation().unwrap().unwrap().sunset.is_some());
        assert!(ev().extension("deprecated", false).build().unwrap().deprecation().is_err());
        assert!(ev().extension("deprecated", "true").build().unwrap().deprecation().unwrap().is_some());
        let backwards = ev()
            .extension("deprecated", true)
            .extension("deprecationfrom", "2026-06-01T00:00:00Z")
            .extension("deprecationsunset", "2026-01-01T00:00:00Z")
            .build()
            .unwrap();
        assert!(backwards.deprecation().is_err());
        assert!(
            ev().extension("deprecationsunset", "2026-01-01T00:00:00Z")
                .build()
                .unwrap()
                .deprecation()
                .is_err()
        );
    }

    #[test]
    fn traceparent_is_w3c_or_none() {
        // Read as a sender wrote it (`extension`), then asked; the predicate and the typed
        // setter answer the same.
        let t = |v: &str| {
            let read = ev().extension("traceparent", v).build().unwrap().traceparent().is_some();
            assert_eq!(read, is_traceparent(v), "{v}");
            assert_eq!(read, ev().traceparent(v).build().is_ok(), "{v}");
            read
        };
        let ok = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        assert!(t(ok));
        assert!(t("01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-later"));
        assert!(t("01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"));
        for bad in [
            "00-a-b-01",
            "",
            "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01",
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
            "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-x",
            "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01x",
            "00_4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            "0g-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
        ] {
            assert!(!t(bad), "{bad}");
        }
        let e = ev().extension("traceparent", "00-xyz").build().unwrap();
        assert_eq!(e.extension("traceparent"), Some(&Value::String("00-xyz".into())));
    }

    #[test]
    fn simple_accessors() {
        let e = ev()
            .partitionkey("p")
            .sequence("0001")
            .traceparent("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
            .dataref("/blob/1")
            .build()
            .unwrap();
        assert_eq!(e.partitionkey(), Some("p"));
        assert_eq!(e.sequence(), Some("0001"));
        assert_eq!(e.traceparent(), Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"));
        assert_eq!(e.dataref(), Ok(Some("/blob/1")));
        assert!(ev().extension("dataref", "a b").build().unwrap().dataref().is_err());
        assert_eq!(ev().extension("partitionkey", 5).build().unwrap().partitionkey(), None);
    }
}
