//! The web hook abuse-protection handshake [WH §4], as Azure Event Grid uses it for
//! every CloudEvents subscription.
//!
//! A sender asks for permission with an `OPTIONS` request carrying
//! `WebHook-Request-Origin`. The receiver consents by answering with
//! `WebHook-Allowed-Origin` (and `WebHook-Allowed-Rate`); without those headers there is
//! no consent, whatever the status code.
//!
//! ```
//! use cloudevents_kit::http::webhook;
//!
//! let (method, headers) = ("OPTIONS", [("WebHook-Request-Origin", "eventgrid.azure.net")]);
//! if let Some(request) = webhook::request(method, &headers) {
//!     if request.origin() == "eventgrid.azure.net" {
//!         let consent = request.allow();   // respond 200 with these headers
//!         assert_eq!(consent.header("webhook-allowed-origin"), Some("eventgrid.azure.net"));
//!     } else {
//!         // respond 403 without the headers: no consent
//!     }
//! }
//! // otherwise: an ordinary delivery, `http::read(...)`
//! ```
//!
//! Consent is not authentication: it only says this endpoint accepts deliveries from that
//! origin. Authenticate deliveries separately (TLS, signatures, tokens).

use alloc::{boxed::Box, string::String, vec, vec::Vec};

use super::Message;
use crate::Headers;

/// A validation request: an `OPTIONS` with a well-formed `WebHook-Request-Origin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    origin: Box<str>,
    rate: Option<Box<str>>,
    callback: Option<Box<str>>,
}

/// A header value that is a non-empty run of visible ASCII: safe to echo into a header.
fn token(v: &[u8]) -> Option<Box<str>> {
    let v = core::str::from_utf8(v).ok()?.trim_matches([' ', '\t']);
    (!v.is_empty() && v.bytes().all(|b| (0x21..=0x7e).contains(&b))).then(|| v.into())
}

/// The validation request in `method` and `headers`, or `None` for any other request.
///
/// `None` also when the origin is missing, repeated, empty, `*`, or not visible ASCII (a value
/// with a space or a control character is never echoed into a response header).
pub fn request(method: &str, headers: impl Headers) -> Option<Request> {
    if method != "OPTIONS" {
        return None;
    }
    let mut origin = None;
    let mut origins = 0;
    let mut rate = None;
    let mut callback = None;
    let _ = headers.for_each_header(&mut |name, value| {
        if name.eq_ignore_ascii_case("webhook-request-origin") {
            // `*` names no sender; echoing it would grant every origin.
            origin = token(value).filter(|o| &**o != "*");
            origins += 1;
        } else if name.eq_ignore_ascii_case("webhook-request-rate") {
            rate = token(value).filter(|r| r.bytes().all(|b| b.is_ascii_digit()));
        } else if name.eq_ignore_ascii_case("webhook-request-callback") {
            callback = token(value);
        }
        Ok(())
    });
    // Two origins are ambiguous: consent to neither.
    if origins != 1 {
        return None;
    }
    Some(Request { origin: origin?, rate, callback })
}

impl Request {
    /// `WebHook-Request-Origin`: the name the sender gives itself, such as
    /// `eventgrid.azure.net`.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// `WebHook-Request-Rate`: requests per minute the sender asks for, if it asked.
    pub fn rate(&self) -> Option<&str> {
        self.rate.as_deref()
    }

    /// `WebHook-Request-Callback`: a URL to call to consent later instead of now. This
    /// crate never calls it (Event Grid does not send it).
    pub fn callback(&self) -> Option<&str> {
        self.callback.as_deref()
    }

    /// Consent for this origin: `WebHook-Allowed-Origin` echoing it,
    /// `WebHook-Allowed-Rate: *` and `Allow: POST`. Respond with status 200.
    pub fn allow(&self) -> Message {
        consent(String::from(&*self.origin))
    }

    /// Consent for every origin (`WebHook-Allowed-Origin: *`). Only for an endpoint
    /// that accepts deliveries from anyone.
    pub fn allow_any(&self) -> Message {
        consent(String::from("*"))
    }
}

fn consent(origin: String) -> Message {
    let headers: Vec<(String, String)> = vec![
        ("webhook-allowed-origin".into(), origin),
        ("webhook-allowed-rate".into(), "*".into()),
        ("allow".into(), "POST".into()),
    ];
    Message { headers, body: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_grid() {
        let h = [("WebHook-Request-Origin", "eventgrid.azure.net"), ("WebHook-Request-Rate", "120")];
        let r = request("OPTIONS", &h).unwrap();
        assert_eq!((r.origin(), r.rate(), r.callback()), ("eventgrid.azure.net", Some("120"), None));
        let m = r.allow();
        assert_eq!(m.header("WebHook-Allowed-Origin"), Some("eventgrid.azure.net"));
        assert_eq!(m.header("WebHook-Allowed-Rate"), Some("*"));
        assert_eq!(m.header("Allow"), Some("POST"));
        assert_eq!(r.allow_any().header("webhook-allowed-origin"), Some("*"));
    }

    #[test]
    fn not_a_validation_request() {
        let h = [("WebHook-Request-Origin", "eventgrid.azure.net")];
        assert!(request("POST", &h).is_none());
        assert!(request("OPTIONS", &[("x", "y")]).is_none());
        assert!(request("OPTIONS", &[("WebHook-Request-Origin", "evil\r\nSet-Cookie: x")]).is_none());
        assert!(request("OPTIONS", &[("WebHook-Request-Origin", "")]).is_none());
    }
}
