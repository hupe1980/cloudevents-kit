# Threat model

## What cloudevents-kit trusts

Nothing it reads. Headers, bodies and Kafka records come from whoever can reach the
receiver: a broker, a cloud service, or an attacker who found the endpoint. Filter
expressions come from whoever may create a subscription. The application decides what to
trust after an event is read; the crate makes sure that what it hands over is a valid
CloudEvent and nothing more.

## What it defends against

| Threat | Defence |
|---|---|
| Malformed or crafted input crashes the process | No `unsafe`; indexing, `unwrap`, `expect` and `panic` denied by lint outside tests; fuzz targets on the JSON format, both bindings, filters, CESQL expressions and every value parser; CESQL integer operators are total (overflow and division by zero are errors, not panics) |
| Input exhausts memory or CPU | `Limits` on event and batch bytes, events per batch, attributes, attribute and id bytes, filter depth and nodes, checked before values are built; refusals name the limit. JSON data is held as the bytes sent and never recursed into |
| A filter exhausts the stack or memory, or matches everything | `serde_json` ≥ 1.0.157 bounds JSON nesting while the filter document is parsed (RUSTSEC-2026-0650); then depth and node limits, shared by `sql` expressions; evaluation recurses only as deep as the parsed filter; a string a CESQL function builds is capped at `attribute_bytes`; an invalid or unsupported filter is refused, never skipped; a `sql` filter matches only on `true` without an error |
| A second value for an attribute overrides a checked one (a duplicate JSON member, two `ce-id` headers, a `ce-` header beside a structured body that disagrees) | Duplicates refused in every reader; in structured mode a `ce-` header must agree with the body |
| Data smuggled in a header (`ce-data`, `ce-data_base64`) or a content type that contradicts the body (`ce-datacontenttype` in binary mode) | Refused |
| A written header value splits the HTTP response or request (CR, LF, NUL) | String values with control characters are refused on build; HTTP header values are percent-encoded so every byte written is visible ASCII; the web hook origin is echoed only when it is visible ASCII, and never `*` unless the receiver calls `allow_any` |
| Invalid or overlong UTF-8 in a header value is read as something else | Refused after percent-decoding |
| Event or filter content reaches a log or terminal and forges lines or escape sequences | `Display` of `Event` and `Refusal` escapes control and non-ASCII characters and truncates long values, the path of a filter refusal included |
| A vulnerable or yanked dependency is resolved | The manifest's minimum versions exclude known advisories (`serde_json` ≥ 1.0.157); `cargo deny` checks advisories and yanked versions in CI |
| A producer writes a `traceparent`, classification or auth context that receivers drop or refuse | A typed setter's value is refused at build when its accessor would refuse it; `ext::is_traceparent` checks a trace context before an event exists |
| A router re-writes an event and changes it | Header values decoded once, by one rule, whether copied or not; JSON strings escaped for every control character, quote and backslash; `time` and data written as read; differential and round-trip property tests |
| Event data (personal data, secrets) reaches a log | `Debug` of `Data` and `Event` shows the kind and length only; refusals never quote data; `data_as` errors name line and column, not content |
| A reader refuses a valid event because of an extension's own rule | Readers check only the CloudEvents type system; the typed accessors apply an extension's rule when called |
| An event without the classification a receiver needs is processed | `Profile::classification` refuses a missing or unknown level, regulation or category |
| A JSON body is decoded as JSON although the sender did not say so | `data_as` decodes only when `datacontenttype` declares JSON, or the data came as JSON |

## What it does not defend against

- **Anyone who can send.** A CloudEvent is not authenticated. `source`, `authtype`,
  `authid`, `dataclassification` and every other attribute are what the sender says.
  Authenticate the transport (mutual TLS, signed requests, broker ACLs) and decide what to
  trust from that, not from the event.
- **Replay and duplicates.** `id` and `source` identify an event but nothing stops a sender
  from sending it again; deduplicate in the application if it matters.
- **The web hook handshake as authorisation.** Consent says this endpoint accepts
  deliveries from an origin; it does not prove who sends them.
- **URLs in events.** `dataschema`, `dataref`, `deprecationmigration` and a web hook
  callback are never fetched by this crate. An application that fetches them must guard
  against server-side request forgery.
- **Data content.** The crate checks the envelope and that JSON data is well-formed JSON;
  what the data says is the application's to validate.
