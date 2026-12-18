+++
title = "Security"
description = "What a CloudEvent can and cannot prove, what cloudevents-kit guarantees on hostile input, and how to deploy a receiver."
weight = 100

[extra]
seo_title = "CloudEvents security: what an event proves, hostile input"
+++

## What a CloudEvent cannot do

**A CloudEvent is not authenticated.** `source`, `authtype`, `authid`,
`dataclassification` and every other attribute are what the sender wrote. Anyone who can
reach your endpoint or produce to your topic can send any of them. Nothing in the
envelope prevents replay either: `id` and `source` identify an event, but a sender can
send it again.

No library can change that. Deploy accordingly:

- Authenticate the transport (mutual TLS, signed requests, broker ACLs) and decide what to
  trust from that, not from the event.
- Sign structured mode if attributes must be protected: in binary mode the `ce-` headers
  are not part of the body a signature covers.
- Deduplicate on `source` and `id` in the application if a repeated event matters.
- The web hook handshake is consent, not authorisation: see [Web hooks](@/docs/webhooks.md).
- `dataschema`, `dataref`, `deprecationmigration` and a web hook callback are URLs from
  the sender. cloudevents-kit never fetches them; an application that does must guard
  against server-side request forgery.
- The crate checks the envelope and that JSON data is well-formed JSON. What the data
  says is yours to validate.

## What cloudevents-kit guarantees

On any input, from any peer:

- **No panic, no unbounded work.** No `unsafe`; indexing, `unwrap`, `expect` and `panic`
  are denied by lint outside tests; the JSON format, both bindings, filters, CESQL and every
  value parser are fuzzed. [Limits](@/docs/limits.md) are checked before values are built;
  JSON data is held as the bytes sent and never recursed into.
- **One event, not two.** A duplicate JSON member, a repeated `ce-` header and a `ce-`
  header that disagrees with a structured body are refused, so two components reading the
  same message cannot see different events.
- **No smuggled data.** `ce-data`, `ce-data_base64` and `ce-datacontenttype` in binary mode
  are refused.
- **No header injection.** String values with control characters are refused when built;
  HTTP header values are percent-encoded, so every byte written is visible ASCII; the web
  hook origin is echoed only when it is visible ASCII, and `*` only through `allow_any`.
- **Safe to log.** `Display` of `Event` and `Refusal` escapes control and non-ASCII
  characters and cuts long values; `Debug` of `Event` and `Data` shows the data's kind and
  length, never its content; refusals never quote data.
- **No guessing.** `data_as` decodes JSON only when the event declares JSON or its data
  came as JSON.
- **Invalid filters fail closed.** A filter that cannot be evaluated is refused, never
  matched as "everything".

The full threat model is in the repository's
[THREAT_MODEL.md](https://github.com/hupe1980/cloudevents-kit/blob/main/THREAT_MODEL.md).
Report vulnerabilities privately through
[GitHub security advisories](https://github.com/hupe1980/cloudevents-kit/security/advisories/new).
