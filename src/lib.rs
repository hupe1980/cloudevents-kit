//! Strict, sans-I/O CloudEvents for Rust.
//!
//! This first release holds the specification version and the attribute-name rule of
//! CloudEvents 1.0 (`spec.md`, "Attribute Naming Convention"). The envelope with typed
//! documented extensions, receiver profiles, the JSON format, the HTTP and Kafka
//! bindings as pure functions and the Subscriptions API filters follow.
#![no_std]
#![forbid(unsafe_code)]

/// The CloudEvents specification version this crate implements: the value of
/// `specversion`.
pub const SPEC_VERSION: &str = "1.0";

/// Whether `name` is a valid CloudEvents attribute name: one or more lower-case ASCII
/// letters (`a` to `z`) or digits (`0` to `9`).
///
/// This is the specification's MUST. Its SHOULD (at most 20 characters) is not
/// enforced, since a receiver must still accept a longer name.
pub fn is_valid_attribute_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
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

    #[test]
    fn spec_version() {
        assert_eq!(SPEC_VERSION, "1.0");
    }
}
