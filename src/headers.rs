//! Headers in, from any HTTP or Kafka library, without a trait to implement.

use alloc::vec::Vec;

use crate::Refusal;

/// The callback a [`Headers`] implementation feeds each header to.
type Visit<'a> = dyn FnMut(&str, &[u8]) -> Result<(), Refusal> + 'a;

mod sealed {
    pub trait Sealed {}
}

/// Headers a reader accepts: name and value pairs.
///
/// Implemented for
/// - `&http::HeaderMap` (feature `http`): axum, hyper and reqwest users pass
///   `req.headers()` as it is;
/// - slices, arrays and `Vec`s of pairs whose name is `AsRef<str>` and value
///   `AsRef<[u8]>`: `&[("ce-id", "1")]`, a [`Message`](crate::http::Message)'s headers,
///   a Kafka [`Record`](crate::kafka::Record)'s;
/// - [`headers(iter)`](headers) over any iterator of `(&str, &[u8])`: httparse, a Kafka
///   client, a WASI request.
///
/// The trait is sealed: the crate can add implementations without breaking anyone.
pub trait Headers: sealed::Sealed {
    #[doc(hidden)]
    fn for_each_header(self, f: &mut Visit<'_>) -> Result<(), Refusal>;
}

impl<N: AsRef<str>, V: AsRef<[u8]>> sealed::Sealed for &[(N, V)] {}
impl<N: AsRef<str>, V: AsRef<[u8]>> Headers for &[(N, V)] {
    fn for_each_header(self, f: &mut Visit<'_>) -> Result<(), Refusal> {
        self.iter().try_for_each(|(n, v)| f(n.as_ref(), v.as_ref()))
    }
}

impl<N: AsRef<str>, V: AsRef<[u8]>, const M: usize> sealed::Sealed for &[(N, V); M] {}
impl<N: AsRef<str>, V: AsRef<[u8]>, const M: usize> Headers for &[(N, V); M] {
    fn for_each_header(self, f: &mut Visit<'_>) -> Result<(), Refusal> {
        self.as_slice().for_each_header(f)
    }
}

impl<N: AsRef<str>, V: AsRef<[u8]>> sealed::Sealed for &Vec<(N, V)> {}
impl<N: AsRef<str>, V: AsRef<[u8]>> Headers for &Vec<(N, V)> {
    fn for_each_header(self, f: &mut Visit<'_>) -> Result<(), Refusal> {
        self.as_slice().for_each_header(f)
    }
}

#[cfg(feature = "http")]
impl sealed::Sealed for &::http::HeaderMap {}
#[cfg(feature = "http")]
impl Headers for &::http::HeaderMap {
    fn for_each_header(self, f: &mut Visit<'_>) -> Result<(), Refusal> {
        self.iter().try_for_each(|(n, v)| f(n.as_str(), v.as_bytes()))
    }
}

/// [`Headers`] over any iterator of `(&str, &[u8])` pairs; made by [`headers`].
#[derive(Debug, Clone)]
pub struct HeaderIter<I>(I);

/// Wraps an iterator of `(name, value)` pairs as [`Headers`].
///
/// ```
/// # fn main() -> Result<(), cloudevents_kit::Refusal> {
/// use cloudevents_kit::{headers, kafka};
///
/// // A Kafka client's headers, `Option<&[u8]>` values mapped to bytes.
/// let raw: [(&str, Option<&[u8]>); 4] = [
///     ("ce_specversion", Some(b"1.0")),
///     ("ce_id", Some(b"1")),
///     ("ce_source", Some(b"/sensors/tn-1")),
///     ("ce_type", Some(b"com.example.reading")),
/// ];
/// let event = kafka::read(headers(raw.iter().map(|(n, v)| (*n, v.unwrap_or_default()))), None)?;
/// assert_eq!(event.source(), "/sensors/tn-1");
/// # Ok(()) }
/// ```
pub fn headers<'a, I: IntoIterator<Item = (&'a str, &'a [u8])>>(iter: I) -> HeaderIter<I> {
    HeaderIter(iter)
}

impl<'a, I: IntoIterator<Item = (&'a str, &'a [u8])>> sealed::Sealed for HeaderIter<I> {}
impl<'a, I: IntoIterator<Item = (&'a str, &'a [u8])>> Headers for HeaderIter<I> {
    fn for_each_header(self, f: &mut Visit<'_>) -> Result<(), Refusal> {
        self.0.into_iter().try_for_each(|(n, v)| f(n, v))
    }
}
