# Security policy

cloudevents-kit reads events sent by other parties. On any input, each of these is a
bug; please report it privately:

- a panic, a hang, or memory beyond the configured `Limits`;
- an event accepted that the specification or a `Profile` refuses;
- a filter that matches what it should not, or an invalid filter accepted;
- a header value written with a byte outside visible ASCII (header injection);
- event data shown by `Debug` or quoted in a `Refusal`.

What the crate does not do is in [THREAT_MODEL.md](THREAT_MODEL.md): it does not
authenticate senders, and a CloudEvent's attributes are the sender's claims.

## Reporting

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/hupe1980/cloudevents-kit/security/advisories/new)
rather than a public issue. Include the input if you can.

## Supported versions

Until 1.0, only the latest release receives fixes.
