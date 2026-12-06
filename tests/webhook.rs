//! The web hook abuse-protection handshake [WH §4].
//!
//! Consent echoes the origin exactly; `*` only through `allow_any`.

use cloudevents_kit::http::webhook;

#[test]
fn event_grid_validation_request() {
    let headers = [("WebHook-Request-Origin", "eventgrid.azure.net"), ("Host", "example.com")];
    let r = webhook::request("OPTIONS", &headers).unwrap();
    assert_eq!(r.origin(), "eventgrid.azure.net");
    assert_eq!((r.rate(), r.callback()), (None, None));
    let m = r.allow();
    assert_eq!(m.header("WebHook-Allowed-Origin"), Some("eventgrid.azure.net"));
    assert_eq!(m.header("webhook-allowed-rate"), Some("*"));
    assert_eq!(m.header("allow"), Some("POST"));
    assert_eq!(m.body, b"");
}

#[test]
fn rate_and_callback() {
    let headers = [
        ("webhook-request-origin", "sender.example"),
        ("webhook-request-rate", "120"),
        ("webhook-request-callback", "https://sender.example/consent?id=1"),
    ];
    let r = webhook::request("OPTIONS", &headers).unwrap();
    assert_eq!(r.rate(), Some("120"));
    assert_eq!(r.callback(), Some("https://sender.example/consent?id=1"));
    let bad_rate =
        webhook::request("OPTIONS", &[("webhook-request-origin", "a"), ("webhook-request-rate", "lots")]);
    assert_eq!(bad_rate.unwrap().rate(), None);
}

#[test]
fn not_a_validation_request() {
    let origin = [("WebHook-Request-Origin", "eventgrid.azure.net")];
    assert!(webhook::request("POST", &origin).is_none());
    assert!(webhook::request("options", &origin).is_none(), "methods are case-sensitive");
    assert!(webhook::request("OPTIONS", &[] as &[(&str, &str)]).is_none());
    assert!(webhook::request("OPTIONS", &[("WebHook-Request-Origin", "")]).is_none());
    let two = [("WebHook-Request-Origin", "a.example"), ("WebHook-Request-Origin", "b.example")];
    assert!(webhook::request("OPTIONS", &two).is_none(), "ambiguous");
}

#[test]
fn an_origin_that_could_split_a_header_is_never_echoed() {
    for bad in ["a\r\nSet-Cookie: x", "a b", "a\0", "ä.example"] {
        let headers = [("WebHook-Request-Origin", bad)];
        assert!(webhook::request("OPTIONS", &headers).is_none(), "{bad:?}");
    }
    let raw: [(&str, &[u8]); 1] = [("WebHook-Request-Origin", b"\xFFevil")];
    assert!(webhook::request("OPTIONS", &raw).is_none());
}

#[test]
fn wildcard_only_on_request() {
    // `*` names no sender: echoing it would grant every origin, so it is no request.
    assert!(webhook::request("OPTIONS", &[("WebHook-Request-Origin", "*")]).is_none());
    let r = webhook::request("OPTIONS", &[("WebHook-Request-Origin", "a.example")]).unwrap();
    assert_eq!(r.allow().header("webhook-allowed-origin"), Some("a.example"));
    assert_eq!(r.allow_any().header("webhook-allowed-origin"), Some("*"));
}
