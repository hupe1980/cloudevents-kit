//! Rough numbers for the hot paths, side by side with `cloudevents-sdk` where it has the
//! same operation: `just bench`. Not a gate; a regression shows here first.

use std::hint::black_box;
use std::time::Instant;

use cloudevents_kit::{Event, filter::Filters, http, json};

fn time(name: &str, mut f: impl FnMut()) {
    const N: u32 = 200_000;
    for _ in 0..N / 10 {
        f();
    }
    let t = Instant::now();
    for _ in 0..N {
        f();
    }
    println!("{name:44} {:>6.0} ns", t.elapsed().as_nanos() as f64 / f64::from(N));
}

const JSON: &[u8] = br#"{"specversion":"1.0","id":"A234-1234-1234","source":"https://example.com/meters/7","type":"com.example.reading","subject":"meter-7","time":"2026-12-06T09:30:00.123Z","datacontenttype":"application/json","traceparent":"00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01","partitionkey":"meter-7","data":{"kwh":230.1,"phase":[1,2,3]}}"#;
const BODY: &[u8] = br#"{"kwh":230.1,"phase":[1,2,3]}"#;
const HEADERS: [(&str, &str); 9] = [
    ("ce-specversion", "1.0"),
    ("ce-id", "A234-1234-1234"),
    ("ce-source", "https://example.com/meters/7"),
    ("ce-type", "com.example.reading"),
    ("ce-subject", "meter-7"),
    ("ce-time", "2026-12-06T09:30:00.123Z"),
    ("content-type", "application/json"),
    ("ce-traceparent", "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
    ("ce-partitionkey", "meter-7"),
];

fn main() {
    let event = json::from_slice(JSON).unwrap();
    let sdk: cloudevents::Event = serde_json::from_slice(JSON).unwrap();
    let mut map = ::http::HeaderMap::new();
    for (k, v) in HEADERS {
        map.insert(::http::HeaderName::from_static(k), ::http::HeaderValue::from_static(v));
    }
    let filters = Filters::parse(
        r#"[{"prefix":{"type":"com.example."}},{"not":{"exact":{"source":"/test"}}},
            {"sql":"subject LIKE 'meter-%' AND partitionkey = 'meter-7'"}]"#,
    )
    .unwrap();

    time("read JSON            kit", || drop(black_box(json::from_slice(black_box(JSON)))));
    time("read JSON            cloudevents-sdk", || {
        drop(black_box(serde_json::from_slice::<cloudevents::Event>(black_box(JSON))));
    });
    time("write JSON           kit", || drop(black_box(json::to_vec(black_box(&event)))));
    time("write JSON           cloudevents-sdk", || drop(black_box(serde_json::to_vec(black_box(&sdk)))));
    time("read HTTP binary     kit", || drop(black_box(http::read(black_box(&HEADERS), black_box(BODY)))));
    time("read HTTP binary     cloudevents-sdk", || {
        drop(black_box(cloudevents::binding::http::to_event(black_box(&map), BODY.to_vec())));
    });
    time("write HTTP binary    kit", || drop(black_box(http::binary(black_box(&event)))));
    time("build, 2 extensions  kit", || {
        drop(black_box(
            Event::builder("A234-1234-1234", "https://example.com/meters/7", "com.example.reading")
                .traceparent("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
                .partitionkey("meter-7")
                .build(),
        ));
    });
    time("match 3 filters (one sql)  kit", || {
        black_box(filters.matches(black_box(&event)));
    });
}
