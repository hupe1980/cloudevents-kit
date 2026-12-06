# Expected disagreements with cloudevents-sdk 0.9

`tests/sdk.rs` reads a corpus of JSON-format events with `cloudevents_kit::json::from_slice`
and with cloudevents-sdk's serde `Deserialize for Event`, and compares accept/refuse and,
when both accept, every attribute and the data. The disagreements below are the complete
set; the `EXPECTED` table in `tests/sdk.rs` mirrors this table, so a new disagreement (or
one that disappears) fails the test.

Spec references are CloudEvents 1.0.2: [CE] the core spec, [JSON] the JSON event format,
[HTTP] the HTTP protocol binding.

"kit" is cloudevents-kit, "sdk" is cloudevents-sdk 0.9.0.

| Case | Input (members beyond a minimal event) | kit | sdk | Follows the spec | Why |
|---|---|---|---|---|---|
| `specversion-0.3` | `"specversion":"0.3"` | refuses (unsupported version) | accepts as a 0.3 event | both | Scope, not conformance: kit implements 1.0 only and says so; reading 0.3 is not required by 1.0. |
| `id-empty` | `"id":""` | refuses | accepts | kit | [CE §id]: "MUST be a non-empty string". |
| `id-control-char` | `"id":"a\nb"` | refuses | accepts | kit | [CE §Type System] String: U+0000–U+001F are disallowed. |
| `source-empty` | `"source":""` | refuses | accepts | kit | [CE §source]: "MUST be a non-empty URI-reference". |
| `source-space` | `"source":"not a uri"` | refuses | accepts | kit | [CE §source] is a URI-reference, [CE §Type System] RFC 3986 §4.1; a space is not allowed unencoded in any RFC 3986 production. sdk stores `source` as an unchecked `String`. |
| `source-non-ascii` | `"source":"/säo"` | refuses | accepts | kit | RFC 3986 URIs are ASCII (an IRI, RFC 3987, is not a URI-reference); `ä` must be percent-encoded. |
| `type-empty` | `"type":""` | refuses | accepts | kit | [CE §type]: "MUST be a non-empty string". |
| `subject-empty` | `"subject":""` | refuses | accepts | kit | [CE §subject]: "If present, MUST be a non-empty string". |
| `subject-noncharacter` | `"subject":"a￾b"` | refuses | accepts | kit | [CE §Type System] String: Unicode noncharacters are disallowed. |
| `datacontenttype-not-media-type` | `"datacontenttype":"json"` | refuses | accepts | kit | [CE §datacontenttype]: "If present, MUST adhere to the format specified in RFC 2046"; `json` has no `type/subtype`. |
| `datacontenttype-upper-case-json` | `"datacontenttype":"APPLICATION/JSON","data":{"a":1}` | accepts, JSON data | refuses ("expected a string") | kit | Media types are case-insensitive (RFC 2045 §5.1, RFC 6838 §4.2), so this declares JSON [JSON §3.1.1] and `data` is a JSON value [JSON §3.1.2]. sdk matches `starts_with("application/json")` case-sensitively, treats the data as text and refuses the object. |
| `datacontenttype-json-suffix-with-parameter` | `"datacontenttype":"application/vnd.example+json; charset=utf-8","data":{"a":1}` | accepts, JSON data | refuses | kit | [JSON §3.1.1]: JSON is a content type that "when stripped of parameters, has the form `*/json` or `*/*+json`". sdk checks `ends_with("+json")` on the whole string, parameters included. |
| `datacontenttype-jsonp-prefix` | `"datacontenttype":"application/jsonp","data":"x"` | accepts, text data `x` | accepts, JSON data `"x"` | kit | `application/jsonp` is not `*/json` or `*/*+json` [JSON §3.1.1], so `data` is an encoded content string [JSON §3.1.2]. sdk's `starts_with("application/json")` prefix match classes it as JSON. |
| `dataschema-fragment` | `"dataschema":"https://example.com/s.json#/defs/a"` | refuses | accepts | kit | [CE §dataschema] is a `URI`, [CE §Type System]: "Absolute URI as defined in RFC 3986 Section 4.3"; `absolute-URI` has no fragment. sdk parses with WHATWG `url::Url`, which allows one. |
| `dataschema-space` | `"dataschema":"https://example.com/a b"` | refuses | accepts, rewritten to `…/a%20b` | kit | A space is not valid in an RFC 3986 URI; sdk's WHATWG parser silently percent-encodes it, changing the attribute. |
| `dataschema-normalised` | `"dataschema":"HTTPS://Example.COM"` | accepts, keeps the text | accepts, rewritten to `https://example.com/` | kit | Valid RFC 3986 absolute URI. sdk normalises (lower-cases scheme and host, adds `/`), so the attribute changes in transit; [CE §Type System] canonical string encoding and filters on `dataschema` see a different value. |
| `time-space-separator` | `"time":"2018-04-05 17:31:00Z"` | refuses | accepts | kit | [CE §time] RFC 3339: `date-time = full-date "T" full-time` (§5.6). The space is only a NOTE allowing applications to agree on it for readability, not part of the grammar. chrono's `parse_from_rfc3339` accepts it. |
| `extension-upper-case-name` | `"Ext":"v"` | refuses | accepts | kit | [CE §Attribute Naming Convention]: names "MUST consist of lower-case letters ('a' to 'z') or digits". |
| `extension-underscore-name` | `"my_ext":"v"` | refuses | accepts | kit | Same rule: `_` is not allowed. |
| `extension-int-above-i32` | `"ext":2147483648` | refuses | accepts (as i64) | kit | [CE §Type System] Integer: range −2,147,483,648 to +2,147,483,647; formats "MUST only use Integer values in this range". sdk's `ExtensionValue::Integer` is i64. |
| `extension-int-below-i32` | `"ext":-2147483649` | refuses | accepts | kit | Same. |
| `extension-control-char` | `"ext":"a\u0007b"` | refuses | accepts | kit | [CE §Type System] String: control characters are disallowed. |
| `duplicate-id` | `"id":"1",…,"id":"2"` | refuses | accepts, last wins (`2`) | kit (hardening) | [JSON §3]: each attribute becomes *a* member; RFC 8259 §4: names SHOULD be unique and with duplicates "the behavior of software … is unpredictable". Two parsers can then see two different events (one keeps the first, one the last), which an attacker can use to get past a filter; kit refuses. Neither side breaks a MUST. |
| `duplicate-extension` | `"ext":1,"ext":2` | refuses | accepts, last wins | kit (hardening) | Same as `duplicate-id`. |

## Agreements worth noting

Both refuse: missing `specversion`/`id`/`source`/`type`, `specversion` `2.0` or a number,
non-string `id`, `datacontenttype` or `time`, a `data_base64` that is unpadded, has non-zero pad bits (`Zm9vYh==`; RFC 4648 §3.5
lets a decoder reject them, both do), has an invalid character or whitespace, or is
not a string, `data` together with `data_base64`,
`time` without offset or with an invalid date, a fractional or exponent number as an
extension, an object or array as an extension, a lone surrogate, a non-object, trailing
bytes. Both accept the specification's examples, leap seconds (`23:59:60`, the same
instant), year 0000, lower-case `t`/`z`, `null` as unset, `data: null`, and `data_base64`
whose bytes are JSON (sdk turns it into JSON data, kit keeps the bytes; the values agree).

## Upstream notes for cloudevents-sdk

Every `kit` row above where sdk accepts is an sdk receiver that does not enforce a MUST.
The ones most worth an issue, because sdk changes or misreads a valid event rather than
only being lenient:

1. JSON content-type detection (`is_json_content_type`): case-sensitive, ignores the
   "stripped of parameters" rule, and uses a prefix match, so `APPLICATION/JSON` and
   `application/vnd.x+json; charset=utf-8` with object data are refused and
   `application/jsonp` is read as JSON [JSON §3.1.1, §3.1.2; RFC 2045 §5.1].
2. `dataschema` is a WHATWG `url::Url`: valid RFC 3986 URIs are rewritten
   (`HTTPS://Example.COM` → `https://example.com/`), invalid ones are repaired
   (`a b` → `a%20b`), and fragments are accepted [CE §Type System URI = RFC 3986 §4.3].
3. Extension integers are i64 [CE §Type System Integer is 32-bit].
4. No attribute-name check on read [CE §Attribute Naming Convention].
