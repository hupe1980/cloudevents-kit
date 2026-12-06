#![no_std]
#![doc = include_str!("../README.md")]
#![cfg_attr(docsrs, feature(doc_cfg))]
// Reading untrusted bytes must never panic: no indexing, unwrap, expect or panic outside tests.
#![cfg_attr(
    not(test),
    deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

extern crate alloc;
#[cfg(any(feature = "http", test))]
extern crate std;

mod builder;
mod codec;
mod data;
mod event;
pub mod ext;
pub mod filter;
mod headers;
pub mod http;
#[cfg(feature = "json")]
pub mod json;
pub mod kafka;
mod limits;
mod profile;
mod refusal;
pub mod sql;
mod time_conv;
mod value;

pub use builder::{EventBuilder, IntoTimestamp};
pub use data::{Data, DataKind};
pub use event::Event;
pub use headers::{HeaderIter, Headers, headers};
pub use limits::Limits;
pub use profile::{Classifications, Profile};
pub use refusal::Refusal;
pub use value::{Timestamp, Value};

/// The CloudEvents specification version this crate implements: the value of
/// `specversion`.
pub const SPEC_VERSION: &str = "1.0";

/// Whether `name` is a valid CloudEvents attribute name: one or more lower-case ASCII
/// letters (`a` to `z`) or digits (`0` to `9`) [CE §Naming Conventions].
///
/// This is the specification's MUST. Its SHOULD (at most 20 characters) is not
/// enforced, since a receiver must still accept a longer name. `data` passes this
/// check but is reserved; extension setters refuse it.
pub fn is_valid_attribute_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The site's examples, compiled and run as doctests like the README's.
#[cfg(doctest)]
mod site {
    #[doc = include_str!("../site/content/docs/basics.md")]
    struct Basics;
    #[doc = include_str!("../site/content/docs/comparison.md")]
    struct Comparison;
    #[doc = include_str!("../site/content/docs/extensions.md")]
    struct Extensions;
    #[doc = include_str!("../site/content/docs/filters.md")]
    struct Filters;
    #[doc = include_str!("../site/content/docs/getting-started.md")]
    struct GettingStarted;
    #[doc = include_str!("../site/content/docs/kafka.md")]
    struct Kafka;
    #[doc = include_str!("../site/content/docs/limits.md")]
    struct Limits;
    #[doc = include_str!("../site/content/docs/producing.md")]
    struct Producing;
    #[doc = include_str!("../site/content/docs/receiving.md")]
    struct Receiving;
    #[doc = include_str!("../site/content/docs/refusals.md")]
    struct Refusals;
    #[doc = include_str!("../site/content/docs/security.md")]
    struct Security;
    #[doc = include_str!("../site/content/docs/status.md")]
    struct Status;
    #[doc = include_str!("../site/content/docs/webhooks.md")]
    struct Webhooks;
    #[doc = include_str!("../site/includes/snippet-receive.md")]
    struct SnippetReceive;
    #[doc = include_str!("../site/includes/snippet-produce.md")]
    struct SnippetProduce;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_names() {
        for ok in ["id", "specversion", "dataschema", "partitionkey", "traceparent", "x1"] {
            assert!(is_valid_attribute_name(ok), "{ok}");
        }
        for bad in ["", "Id", "data_schema", "data-schema", "spec version", "ä", "ID"] {
            assert!(!is_valid_attribute_name(bad), "{bad:?}");
        }
        assert!(is_valid_attribute_name("averyveryverylongattributename"));
    }
}
