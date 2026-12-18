+++
title = "cloudevents-kit"
template = "index.html"

[[extra.faq]]
q = "How do I receive a CloudEvent in Rust?"
a = "Pass the request's headers and body to cloudevents_kit::http::read. It detects binary and structured mode, checks every rule of the specification and returns an Event or a Refusal with a stable code. With the http feature, an axum or hyper HeaderMap is accepted as it is."

[[extra.faq]]
q = "Does it work with axum, actix, hyper or reqwest?"
a = "With all of them, without an integration crate: the bindings are pure functions over headers and bytes. A reader takes a &http::HeaderMap (feature http), a slice of pairs or any iterator of name and value; a writer returns a Message with headers and a body that you hand to your client or response."

[[extra.faq]]
q = "How do I send CloudEvents to Kafka?"
a = "kafka::binary or kafka::structured turn an Event into a Record with key, headers and value for any Kafka client. The key is your choice: none, given bytes, or the event's partitionkey."

[[extra.faq]]
q = "How do I put a W3C traceparent on a CloudEvent?"
a = "Call .traceparent(value) on the builder; build() refuses a value that is not W3C Trace Context, so a receiver never drops what you wrote. To check a span's context before an event exists, call ext::is_traceparent. On the receiving side, event.traceparent() returns the value only when it is valid."

[[extra.faq]]
q = "How fast is it?"
a = "Faster than the official cloudevents-sdk crate at reading and writing the JSON format, and on par for HTTP binary mode, while checking every rule the SDK skips. just bench in the repository prints both side by side."

[[extra.faq]]
q = "Why was my event refused?"
a = "Refusal::code() names the class (missing-attribute, invalid-attribute, duplicate-attribute, ...) and attribute() names the attribute. The Display text says what was wrong and cites the section of the specification it breaks. The Refusals page lists every code."

[[extra.faq]]
q = "Can it filter events like a broker?"
a = "Yes. filter::Filters parses the Subscriptions API dialects exact, prefix, suffix, all, any, not and sql. An invalid filter is refused when parsed, never treated as match-all."

[[extra.faq]]
q = "How do I tell a subscriber which filter is invalid?"
a = "A refusal from inside a filter list is Refusal::InFilter: path is a JSON Pointer to the failing filter or entry (/1/any/0), and the wrapped refusal says why. A shape error carries a FilterProblem whose code() is stable, so a service can answer in its users' language at /filters{path}."

[[extra.faq]]
q = "Does it read what Azure Event Grid, Google Eventarc, Dapr and Knative deliver?"
a = "Yes. The deliveries each platform documents are test vectors, copied verbatim with their sources. Examples that print placeholders, such as {subscription-id} in an Event Grid source, are refused as printed and read once filled in."

[[extra.faq]]
q = "Does it support CloudEvents SQL (CESQL)?"
a = "Yes, CESQL v1.0 with every built-in function, as the sql filter dialect (Knative's cesql key is read too) and as sql::Expression, which returns the value and the first error. Every case of the CESQL TCK passes. A filter matches only when the expression is true without an error."

[[extra.faq]]
q = "How do I answer the Azure Event Grid validation request?"
a = "http::webhook::request(method, headers) recognises the OPTIONS handshake; request.allow() returns the consent headers for a 200 response."

[[extra.faq]]
q = "Does it run without std?"
a = "Yes. The crate is no_std with alloc. Without features it has no dependencies and reads and writes binary mode on HTTP and Kafka; the json feature (default) adds the JSON format with serde and serde_json."

[[extra.faq]]
q = "Is a CloudEvent authenticated?"
a = "No. source, authid, the classification attributes and every other attribute are claims by the sender. Authenticate the transport (mutual TLS, signed requests, broker ACLs) and decide what to trust from that."
+++
