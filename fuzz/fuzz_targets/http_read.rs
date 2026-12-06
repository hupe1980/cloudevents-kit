//! The HTTP binding fed arbitrary headers and body: never panics; an accepted event
//! written in binary and in structured mode reads back as the same event.
//!
//! The input is `name: value` lines, then an empty line, then the body.
#![no_main]

use cloudevents_kit::http;
use libfuzzer_sys::fuzz_target;

/// One header: name and raw value.
type Header<'a> = (&'a str, &'a [u8]);

fn split(data: &[u8]) -> (Vec<Header<'_>>, &[u8]) {
    let (head, body) = match data.windows(2).position(|w| w == b"\n\n") {
        Some(i) => (&data[..i], &data[i + 2..]),
        None => (data, &[][..]),
    };
    let headers = head
        .split(|&b| b == b'\n')
        .filter_map(|line| {
            let colon = line.iter().position(|&b| b == b':')?;
            let name = std::str::from_utf8(&line[..colon]).ok()?;
            Some((name, line[colon + 1..].trim_ascii_start()))
        })
        .collect();
    (headers, body)
}

fuzz_target!(|data: &[u8]| {
    let (headers, body) = split(data);
    if let Ok(event) = http::read(&headers, body) {
        let m = http::binary(&event);
        assert_eq!(http::read(&m.headers, &m.body).as_ref(), Ok(&event), "binary: {m:?}");
        let m = http::structured(&event);
        assert_eq!(http::read(&m.headers, &m.body).as_ref(), Ok(&event), "structured: {m:?}");
    }
    if let Ok(events) = http::read_batch(&headers, body) {
        let m = http::batch(&events);
        assert_eq!(http::read_batch(&m.headers, &m.body).as_ref(), Ok(&events), "batch: {m:?}");
    }
    let _ = http::webhook::request("OPTIONS", &headers);
});
