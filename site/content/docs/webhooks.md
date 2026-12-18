+++
title = "Web hooks"
description = "Answer the CloudEvents web hook validation handshake that Azure Event Grid sends before delivering: OPTIONS, WebHook-Request-Origin and WebHook-Allowed-Origin."
weight = 70

[extra]
seo_title = "CloudEvents HTTP web hook validation (Azure Event Grid) in Rust"
+++

Before a sender delivers events to a web hook, it may ask for permission: the
abuse-protection handshake of the CloudEvents web hook specification. Azure Event Grid
does this for every CloudEvents subscription. The sender sends an `OPTIONS` request with
`WebHook-Request-Origin`; the receiver consents by answering with
`WebHook-Allowed-Origin`. Without that header there is no consent, whatever the status
code.

{% <rust> %}
```rust
use cloudevents_kit::http::webhook;

let (method, headers) = ("OPTIONS", [("WebHook-Request-Origin", "eventgrid.azure.net")]);
if let Some(request) = webhook::request(method, &headers) {
    if request.origin() == "eventgrid.azure.net" {
        let consent = request.allow(); // respond 200 with these headers
        assert_eq!(consent.header("webhook-allowed-origin"), Some("eventgrid.azure.net"));
        assert_eq!(consent.header("allow"), Some("POST"));
    } else {
        // respond 403 without the headers: no consent
    }
}
// otherwise: an ordinary delivery, `http::read(...)`
```
{% </rust> %}

`webhook::request(method, headers)` returns `Some` only for an `OPTIONS` request (the
method is case-sensitive) with a usable origin. It returns `None` when the origin is
missing, empty, `*`, or not visible ASCII: a value with a space or a control character
is never echoed into a response header.

| Method | Returns |
|---|---|
| `origin()` | `WebHook-Request-Origin`, such as `eventgrid.azure.net` |
| `rate()` | `WebHook-Request-Rate` when it is a number of requests per minute |
| `callback()` | `WebHook-Request-Callback`, a URL to consent later; never called by this crate (Event Grid does not send it) |
| `allow()` | a `Message` with `WebHook-Allowed-Origin` echoing the origin, `WebHook-Allowed-Rate: *` and `Allow: POST` |
| `allow_any()` | the same with `WebHook-Allowed-Origin: *`, for an endpoint that accepts deliveries from anyone |

Consent is not authentication: it says this endpoint accepts deliveries from that
origin, not who sends them. Authenticate deliveries separately (TLS, signatures, tokens).
