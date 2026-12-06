//! The event payload.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::fmt;

#[cfg(feature = "json")]
use crate::Refusal;

/// How data arrived, and how the JSON format writes it [JSON §3.1].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DataKind {
    /// JSON text: from a JSON `data` member with a JSON content type (or none), or from
    /// [`Data::json`].
    Json,
    /// Text in a non-JSON content type: from a string `data` member, or [`Data::text`].
    Text,
    /// Bytes: from `data_base64`, a binary-mode body, or [`Data::binary`].
    Binary,
}

/// An event's data, kept exactly as it arrived.
///
/// Two `Data` are equal when their bytes are: the same event read in binary mode
/// (bytes) and in structured mode (JSON text) has equal data. [`kind`](Data::kind)
/// records the form. `Debug` shows the kind and length, never the content, because data
/// may be personal data and `Debug` output reaches logs.
#[derive(Clone)]
pub struct Data {
    kind: DataKind,
    bytes: Box<[u8]>,
}

impl Data {
    /// `value` serialised as JSON with `serde_json`.
    ///
    /// # Errors
    ///
    /// [`Refusal::Malformed`] if `value` cannot be serialised (a map with non-string
    /// keys, a failing `Serialize` impl).
    #[cfg(feature = "json")]
    pub fn json<T: serde::Serialize + ?Sized>(value: &T) -> Result<Data, Refusal> {
        let bytes = serde_json::to_vec(value)
            .map_err(|_| Refusal::malformed("data could not be serialised as JSON"))?;
        Ok(Data { kind: DataKind::Json, bytes: bytes.into() })
    }

    /// JSON text that is already serialised; checked, and stored without surrounding
    /// whitespace.
    ///
    /// # Errors
    ///
    /// [`Refusal::Malformed`] if `text` is not one JSON value.
    #[cfg(feature = "json")]
    pub fn json_text(text: &str) -> Result<Data, Refusal> {
        let raw: &serde_json::value::RawValue =
            serde_json::from_str(text).map_err(|_| Refusal::malformed("data is not one JSON value"))?;
        Ok(Data::from_json_raw(raw.get()))
    }

    #[cfg(feature = "json")]
    pub(crate) fn from_json_raw(text: &str) -> Data {
        Data { kind: DataKind::Json, bytes: text.as_bytes().into() }
    }

    /// Text, for a non-JSON `datacontenttype` such as `text/plain` or `application/xml`.
    pub fn text(text: impl Into<String>) -> Data {
        Data { kind: DataKind::Text, bytes: text.into().into_bytes().into() }
    }

    /// Bytes, written as `data_base64` in the JSON format unless the content type is
    /// JSON and the bytes are one JSON value.
    pub fn binary(bytes: impl Into<Vec<u8>>) -> Data {
        Data { kind: DataKind::Binary, bytes: bytes.into().into() }
    }

    /// How the data arrived or was made.
    pub fn kind(&self) -> DataKind {
        self.kind
    }

    /// The bytes: JSON and text as UTF-8.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The text of `Json` and `Text` data; `None` for `Binary`.
    pub fn as_str(&self) -> Option<&str> {
        match self.kind {
            DataKind::Binary => None,
            _ => core::str::from_utf8(&self.bytes).ok(),
        }
    }

    /// The number of bytes.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether there are no bytes.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The bytes, consuming the data.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes.into_vec()
    }
}

impl PartialEq for Data {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for Data {}

impl fmt::Debug for Data {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Data").field("kind", &self.kind).field("len", &self.bytes.len()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn debug_never_shows_content() {
        let d = Data::text("secret-value");
        let s = format!("{d:?}");
        assert!(!s.contains("secret"), "{s}");
        assert!(s.contains("len: 12"), "{s}");
    }

    #[test]
    #[cfg(feature = "json")]
    fn equality_is_by_bytes() {
        assert_eq!(Data::from_json_raw("{\"a\":1}"), Data::binary(&b"{\"a\":1}"[..]));
    }
}
