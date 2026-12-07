//! Why an input, a build or a filter was refused.

use alloc::boxed::Box;
use core::fmt;

use crate::filter::FilterProblem;

/// Why an event, a batch, a build, a profile check or a filter was refused.
///
/// Every variant names what was wrong and, through [`code`](Refusal::code), maps onto a
/// stable kebab-case string for a problem+json `type` or a metric label. `Display`
/// writes one line that cites the rule; values taken from the input are escaped
/// (control and non-ASCII characters as `\u{..}`) and cut at 120 characters, so a
/// refusal can be logged as it is. Event data is never quoted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// Neither a `ce-specversion` header nor a CloudEvents content type
    /// [HTTP §3], [KAFKA §3].
    NotACloudEvent,
    /// Not well-formed: invalid JSON, invalid UTF-8, a bad percent-encoding, an
    /// unsupported event format. `detail` never contains input text.
    Malformed {
        /// What was wrong and where (line and column for JSON).
        detail: Box<str>,
    },
    /// A required attribute is absent [CE §Required Attributes], or one a
    /// [`Profile`](crate::Profile) or a Kafka [`Key`](crate::kafka::Key) needs.
    Missing {
        /// The attribute's name.
        attribute: Box<str>,
    },
    /// An attribute's value breaks the type system or its extension's rule.
    Invalid {
        /// The attribute's name.
        attribute: Box<str>,
        /// The rule, with the section it comes from.
        reason: &'static str,
    },
    /// An attribute name that is not `a-z0-9`, or is reserved [CE §Naming Conventions].
    InvalidName {
        /// The name as received.
        name: Box<str>,
    },
    /// An attribute that appears more than once [CE §Context Attributes].
    Duplicate {
        /// The attribute's name.
        attribute: Box<str>,
    },
    /// A `specversion` other than `1.0`.
    Unsupported {
        /// The version as received.
        specversion: Box<str>,
    },
    /// A value a [`Profile`](crate::Profile) does not list.
    Unknown {
        /// The attribute's name.
        attribute: Box<str>,
        /// The value (one entry of a list).
        value: Box<str>,
    },
    /// A batch where one event was expected; batches must be solicited [HTTP §3.3].
    Batch,
    /// One event of a batch was refused.
    InBatch {
        /// The event's position in the batch, from 0.
        index: usize,
        /// Why it was refused.
        refusal: Box<Refusal>,
    },
    /// An input above a [`Limits`](crate::Limits) bound. Refused, never clamped.
    TooLarge {
        /// The limit's name, as the field of `Limits`.
        limit: &'static str,
        /// The limit.
        max: usize,
        /// What the input had.
        actual: usize,
    },
    /// A filter that is not well-formed [SUB §3.2.4].
    InvalidFilter {
        /// What was wrong: a stable code and an English sentence.
        problem: FilterProblem,
    },
    /// A refusal from inside a parsed filter document, and where it is.
    InFilter {
        /// A JSON Pointer (RFC 6901) into the document: `/1/any/0`, `/0/exact/Type`,
        /// `/2/sql`. Relative to the object for [`Filter::parse`](crate::filter::Filter::parse).
        path: Box<str>,
        /// Why it was refused.
        refusal: Box<Refusal>,
    },
    /// A CloudEvents SQL expression that does not parse [CESQL §2]: a syntax error, an
    /// integer literal outside 32 bits, a `LIKE` pattern that is not a string literal.
    InvalidExpression {
        /// The byte offset in the expression where the error was found; the length of
        /// the expression when it ended too early.
        position: usize,
        /// What was wrong, with the section it comes from.
        reason: &'static str,
    },
    /// A filter dialect this crate does not support (an extension URI or any other
    /// name) [SUB §3.2.1].
    UnsupportedDialect {
        /// The dialect's name as received.
        dialect: Box<str>,
    },
}

impl Refusal {
    /// A stable kebab-case code: `not-a-cloudevent`, `malformed`, `missing-attribute`,
    /// `invalid-attribute`, `invalid-name`, `duplicate-attribute`, `unsupported-version`,
    /// `unknown-value`, `unsolicited-batch`, `too-large`, `invalid-filter`,
    /// `invalid-expression`, `unsupported-dialect`. A refusal inside a batch or a filter
    /// document has the code of its [`cause`](Refusal::cause).
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::NotACloudEvent => "not-a-cloudevent",
            Refusal::Malformed { .. } => "malformed",
            Refusal::Missing { .. } => "missing-attribute",
            Refusal::Invalid { .. } => "invalid-attribute",
            Refusal::InvalidName { .. } => "invalid-name",
            Refusal::Duplicate { .. } => "duplicate-attribute",
            Refusal::Unsupported { .. } => "unsupported-version",
            Refusal::Unknown { .. } => "unknown-value",
            Refusal::Batch => "unsolicited-batch",
            Refusal::InBatch { refusal, .. } | Refusal::InFilter { refusal, .. } => refusal.code(),
            Refusal::TooLarge { .. } => "too-large",
            Refusal::InvalidFilter { .. } => "invalid-filter",
            Refusal::InvalidExpression { .. } => "invalid-expression",
            Refusal::UnsupportedDialect { .. } => "unsupported-dialect",
        }
    }

    /// The attribute the refusal is about, if there is one.
    pub fn attribute(&self) -> Option<&str> {
        match self {
            Refusal::Missing { attribute }
            | Refusal::Invalid { attribute, .. }
            | Refusal::Duplicate { attribute }
            | Refusal::Unknown { attribute, .. } => Some(attribute),
            Refusal::InvalidName { name } => Some(name),
            Refusal::Unsupported { .. } => Some("specversion"),
            Refusal::InBatch { refusal, .. } | Refusal::InFilter { refusal, .. } => refusal.attribute(),
            _ => None,
        }
    }

    /// The refusal itself, or for [`InBatch`](Refusal::InBatch) and
    /// [`InFilter`](Refusal::InFilter) the refusal they wrap.
    pub fn cause(&self) -> &Refusal {
        match self {
            Refusal::InBatch { refusal, .. } | Refusal::InFilter { refusal, .. } => refusal.cause(),
            other => other,
        }
    }

    pub(crate) fn malformed(detail: impl Into<Box<str>>) -> Self {
        Refusal::Malformed { detail: detail.into() }
    }

    pub(crate) fn invalid(attribute: &str, reason: &'static str) -> Self {
        Refusal::Invalid { attribute: attribute.into(), reason }
    }

    pub(crate) fn missing(attribute: &str) -> Self {
        Refusal::Missing { attribute: attribute.into() }
    }

    pub(crate) fn too_large(limit: &'static str, max: usize, actual: usize) -> Self {
        Refusal::TooLarge { limit, max, actual }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotACloudEvent => f.write_str(
                "not a CloudEvent: no ce-specversion header and no CloudEvents content type [HTTP §3]",
            ),
            Refusal::Malformed { detail } => write!(f, "malformed: {}", Escaped(detail)),
            Refusal::Missing { attribute } => match &**attribute {
                "id" | "source" | "specversion" | "type" => {
                    write!(
                        f,
                        "the event has no `{attribute}`, which every event MUST have [CE §Context Attributes]"
                    )
                }
                other => write!(f, "the event has no `{}`", Escaped(other)),
            },
            Refusal::Invalid { attribute, reason } => write!(f, "`{}` {reason}", Escaped(attribute)),
            Refusal::InvalidName { name } => write!(
                f,
                "`{}` is not a valid attribute name: a-z and 0-9 only, not `data` or a core \
                 attribute [CE §Naming Conventions]",
                Escaped(name)
            ),
            Refusal::Duplicate { attribute } => write!(
                f,
                "`{}` appears more than once; each attribute MUST appear at most once [CE §Context Attributes]",
                Escaped(attribute)
            ),
            Refusal::Unsupported { specversion } => write!(
                f,
                "specversion `{}` is not supported; this crate reads CloudEvents 1.0",
                Escaped(specversion)
            ),
            Refusal::Unknown { attribute, value } => write!(
                f,
                "{} `{}` is not a value this receiver understands",
                Escaped(attribute),
                Escaped(value)
            ),
            Refusal::Batch => f.write_str(
                "a batch where one event was expected; batches MUST NOT be sent unsolicited [HTTP §3.3]",
            ),
            Refusal::InBatch { index, refusal } => write!(f, "event {index} of the batch: {refusal}"),
            Refusal::TooLarge { limit, max, actual } => {
                write!(f, "{limit} is {actual}, above the limit of {max}")
            }
            Refusal::InvalidFilter { problem } => write!(f, "invalid filter: {problem} [SUB §3.2.4]"),
            Refusal::InFilter { path, refusal } => write!(f, "filter at `{}`: {refusal}", Escaped(path)),
            Refusal::InvalidExpression { position, reason } => {
                write!(f, "invalid CloudEvents SQL expression at byte {position}: {reason}")
            }
            Refusal::UnsupportedDialect { dialect } => write!(
                f,
                "filter dialect `{}` is not supported; supported: exact, prefix, suffix, all, any, not, sql \
                 [SUB §3.2.1]",
                Escaped(dialect)
            ),
        }
    }
}

impl core::error::Error for Refusal {}

/// Writes a value for a log line: printable ASCII as is, everything else as `\u{..}`,
/// at most [`Escaped::MAX`] characters.
pub(crate) struct Escaped<'a>(pub &'a str);

impl Escaped<'_> {
    /// Characters written before the value is cut.
    pub(crate) const MAX: usize = 120;
}

impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (n, c) in self.0.chars().enumerate() {
            if n == Self::MAX {
                return f.write_str("...");
            }
            if c == ' ' || c.is_ascii_graphic() {
                fmt::Write::write_char(f, c)?;
            } else {
                write!(f, "\\u{{{:x}}}", u32::from(c))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn display_escapes_and_truncates() {
        let r = Refusal::Unknown { attribute: "subject".into(), value: "\u{1b}[2J\nä".into() };
        let s = r.to_string();
        assert!(!s.chars().any(char::is_control), "{s}");
        assert!(s.contains("\\u{1b}[2J\\u{a}\\u{e4}"), "{s}");
        let long = "a".repeat(500);
        let s = Refusal::Unsupported { specversion: long.as_str().into() }.to_string();
        assert!(s.len() < 250 && s.contains("..."), "{s}");
    }

    #[test]
    fn codes_are_stable() {
        let inner = Refusal::missing("id");
        assert_eq!(inner.code(), "missing-attribute");
        let batch = Refusal::InBatch { index: 3, refusal: Box::new(inner) };
        assert_eq!(batch.code(), "missing-attribute");
        assert_eq!(batch.attribute(), Some("id"));
        assert_eq!(
            batch.to_string(),
            "event 3 of the batch: the event has no `id`, which every event MUST have [CE §Context Attributes]"
        );
    }
}
