//! The Kafka binding fed arbitrary headers and value: never panics; an accepted event
//! written in binary and in structured mode reads back as the same event.
//!
//! The input is `name: value` lines, then an empty line, then the value; without the
//! empty line the record has no value (a tombstone).
#![no_main]

use cloudevents_kit::kafka::{self, Key};
use libfuzzer_sys::fuzz_target;

/// One header: name and raw value.
type Header<'a> = (&'a str, &'a [u8]);

fn split(data: &[u8]) -> (Vec<Header<'_>>, Option<&[u8]>) {
    let (head, value) = match data.windows(2).position(|w| w == b"\n\n") {
        Some(i) => (&data[..i], Some(&data[i + 2..])),
        None => (data, None),
    };
    let headers = head
        .split(|&b| b == b'\n')
        .filter_map(|line| {
            let colon = line.iter().position(|&b| b == b':')?;
            let name = std::str::from_utf8(&line[..colon]).ok()?;
            Some((name, line[colon + 1..].trim_ascii_start()))
        })
        .collect();
    (headers, value)
}

fuzz_target!(|data: &[u8]| {
    let (headers, value) = split(data);
    if let Ok(event) = kafka::read(&headers, value) {
        let r = kafka::binary(&event, Key::None).expect("Key::None never refuses");
        assert_eq!(kafka::read(&r.headers, r.value.as_deref()).as_ref(), Ok(&event), "binary: {r:?}");
        let r = kafka::structured(&event, Key::None).expect("Key::None never refuses");
        assert_eq!(kafka::read(&r.headers, r.value.as_deref()).as_ref(), Ok(&event), "structured: {r:?}");
    }
});
