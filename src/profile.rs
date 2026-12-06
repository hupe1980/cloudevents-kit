//! What a receiver requires and understands.

use crate::{Event, Refusal};

/// The data classification values a receiver understands.
///
/// Turning it on in a [`Profile`] is the receiver's claim that it supports the data
/// classification extension, so the extension's rule applies: an event without
/// `dataclassification`, or with a level, regulation or category the receiver does not
/// list, is refused [EXT data-classification]. An empty list understands nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classifications {
    /// Known `dataclassification` levels, usually
    /// [`ext::CLASSIFICATION_LEVELS`](crate::ext::CLASSIFICATION_LEVELS).
    pub levels: &'static [&'static str],
    /// Known `dataregulation` entries, such as `GDPR`.
    pub regulations: &'static [&'static str],
    /// Known `datacategory` values, such as `standard` or `sensitive`.
    pub categories: &'static [&'static str],
}

/// What a receiver requires of an event beyond the specification, as one constant.
///
/// ```
/// use cloudevents_kit::{Classifications, Event, Profile, ext::CLASSIFICATION_LEVELS};
///
/// const RECEIVER: Profile = Profile::new()
///     .require(&["time", "subject", "partitionkey"])
///     .allow(&[("type", &["com.example.order.placed", "com.example.order.paid"])])
///     .classification(Classifications {
///         levels: CLASSIFICATION_LEVELS,
///         regulations: &["GDPR"],
///         categories: &["standard", "sensitive"],
///     });
///
/// let event = Event::builder("1", "/shop", "com.example.order.placed")
///     .time("2026-12-06T10:00:00Z")
///     .subject("order/42")
///     .partitionkey("customer/7")
///     .dataclassification("confidential")
///     .dataregulation(&["GDPR", "ISO-27001"])
///     .build()?;
///
/// let refusal = RECEIVER.check(&event).unwrap_err();
/// assert_eq!(refusal.code(), "unknown-value");
/// assert_eq!(refusal.to_string(), "dataregulation `ISO-27001` is not a value this receiver understands");
/// # Ok::<(), cloudevents_kit::Refusal>(())
/// ```
///
/// `Profile::new()` checks nothing beyond the specification, which every [`Event`]
/// already satisfies. Each setter replaces its list. Checks run in this order and stop
/// at the first violation: required attributes, classification, allowed values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    require: &'static [&'static str],
    allow: &'static [(&'static str, &'static [&'static str])],
    classification: Option<Classifications>,
}

impl Profile {
    /// A profile that checks nothing.
    #[must_use]
    pub const fn new() -> Self {
        Profile { require: &[], allow: &[], classification: None }
    }

    /// Attributes, core or extension, that must be present.
    #[must_use]
    pub const fn require(mut self, names: &'static [&'static str]) -> Self {
        self.require = names;
        self
    }

    /// For each attribute, the values it may have when present (compared as canonical
    /// strings): a `type` allowlist, known `authtype` values.
    #[must_use]
    pub const fn allow(mut self, rules: &'static [(&'static str, &'static [&'static str])]) -> Self {
        self.allow = rules;
        self
    }

    /// Supports the data classification extension with these known values.
    #[must_use]
    pub const fn classification(mut self, known: Classifications) -> Self {
        self.classification = Some(known);
        self
    }

    /// Checks `event`.
    ///
    /// # Errors
    ///
    /// [`Refusal::Missing`] for a required attribute (or `dataclassification` when
    /// classification is on), [`Refusal::Unknown`] for a value not listed,
    /// [`Refusal::Invalid`] for a classification that breaks the extension's rule.
    pub fn check(&self, event: &Event) -> Result<(), Refusal> {
        for &name in self.require {
            if event.view(name).is_none() {
                return Err(Refusal::missing(name));
            }
        }
        if let Some(known) = &self.classification {
            let c = event.classification()?.ok_or_else(|| Refusal::missing("dataclassification"))?;
            let unknown = |attribute: &str, value: &str| Refusal::Unknown {
                attribute: attribute.into(),
                value: value.into(),
            };
            if !known.levels.contains(&c.level) {
                return Err(unknown("dataclassification", c.level));
            }
            if let Some(r) = c.regulations().find(|r| !known.regulations.contains(r)) {
                return Err(unknown("dataregulation", r));
            }
            if let Some(cat) = c.category.filter(|cat| !known.categories.contains(cat)) {
                return Err(unknown("datacategory", cat));
            }
        }
        for &(name, values) in self.allow {
            if let Some(v) = event.view(name).filter(|v| !values.iter().any(|allowed| v.eq_str(allowed))) {
                return Err(Refusal::Unknown { attribute: name.into(), value: v.to_text().into() });
            }
        }
        Ok(())
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ext::CLASSIFICATION_LEVELS;

    const P: Profile = Profile::new().require(&["subject"]).classification(Classifications {
        levels: CLASSIFICATION_LEVELS,
        regulations: &["GDPR"],
        categories: &["standard"],
    });

    fn ev() -> crate::EventBuilder {
        Event::builder("1", "/s", "t").subject("x").dataclassification("internal")
    }

    #[test]
    fn checks() {
        assert_eq!(P.check(&ev().build().unwrap()), Ok(()));
        assert_eq!(
            P.check(&ev().dataregulation(&["GDPR"]).datacategory("standard").build().unwrap()),
            Ok(())
        );
        let e = ev().remove("subject").build().unwrap();
        assert_eq!(P.check(&e).unwrap_err(), Refusal::missing("subject"));
        let e = ev().remove("dataclassification").build().unwrap();
        assert_eq!(P.check(&e).unwrap_err(), Refusal::missing("dataclassification"));
        let e = ev().dataclassification("secret").build().unwrap();
        assert_eq!(P.check(&e).unwrap_err().code(), "unknown-value");
        let e = ev().datacategory("special-category").build().unwrap();
        assert_eq!(P.check(&e).unwrap_err().attribute(), Some("datacategory"));
        // Without classification support any well-formed classification passes.
        assert_eq!(Profile::new().check(&ev().dataclassification("secret").build().unwrap()), Ok(()));
    }

    #[test]
    fn allow_lists() {
        const A: Profile = Profile::new().allow(&[("type", &["a", "b"]), ("n", &["1"])]);
        assert!(A.check(&Event::builder("1", "/s", "a").build().unwrap()).is_ok());
        let r = A.check(&Event::builder("1", "/s", "c").build().unwrap()).unwrap_err();
        assert_eq!(r, Refusal::Unknown { attribute: "type".into(), value: "c".into() });
        assert!(A.check(&Event::builder("1", "/s", "a").extension("n", 1).build().unwrap()).is_ok());
        assert!(A.check(&Event::builder("1", "/s", "a").extension("n", 2).build().unwrap()).is_err());
    }
}
