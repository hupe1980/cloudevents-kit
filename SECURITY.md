# Security policy

cloudevents-kit reads events sent by other parties. A panic, an unbounded allocation, an
event accepted that a profile should refuse, or a filter that matches what it should
not, on any input, is a bug; please report one privately.

## Reporting

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/hupe1980/cloudevents-kit/security/advisories/new)
rather than a public issue. Include the input if you can.

## Supported versions

Until 1.0, only the latest release receives fixes.
