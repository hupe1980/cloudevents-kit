//! Deliveries as Azure Event Grid, Google Eventarc, Dapr and Knative document them,
//! copied verbatim into `tests/vectors/deliveries/` with their sources. Each one reads,
//! or is refused with the code the manifest names; where the documentation prints
//! placeholders, the same delivery with them filled in must read.
#![cfg(feature = "json")]

use cloudevents_kit::{Event, Refusal, Value, http};
use serde_json::Value as J;

fn dir() -> String {
    format!("{}/tests/vectors/deliveries", env!("CARGO_MANIFEST_DIR"))
}

fn read(case: &J, fill: Option<&serde_json::Map<String, J>>) -> Result<Vec<Event>, Refusal> {
    let replace = |s: &str| {
        fill.into_iter().flatten().fold(s.to_string(), |s, (k, v)| s.replace(k, v.as_str().unwrap()))
    };
    let headers: Vec<(String, String)> = case["headers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| (h[0].as_str().unwrap().to_string(), replace(h[1].as_str().unwrap())))
        .collect();
    let body: Vec<u8> = if let Some(file) = case["file"].as_str() {
        replace(&std::fs::read_to_string(format!("{}/{file}", dir())).unwrap()).into_bytes()
    } else if let Some(hex) = case["body_hex"].as_str() {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    } else {
        replace(case["body"].as_str().unwrap()).into_bytes()
    };
    if case["mode"] == "batch" {
        http::read_batch(&headers, &body)
    } else {
        http::read(&headers, &body).map(|e| vec![e])
    }
}

#[test]
fn documented_deliveries() {
    let manifest: J =
        serde_json::from_str(&std::fs::read_to_string(format!("{}/deliveries.json", dir())).unwrap())
            .unwrap();
    let mut failures = Vec::new();
    for case in manifest["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let want = case["expect"].as_str().unwrap();
        match (read(case, None), want) {
            (Ok(_), "read") => {}
            (Err(r), code) if r.code() == code => {
                if let Some(attr) = case["attribute"].as_str() {
                    if r.attribute() != Some(attr) {
                        failures
                            .push(format!("{name}: refused about {:?}, expected {attr}: {r}", r.attribute()));
                    }
                }
            }
            (got, _) => failures.push(format!("{name}: expected {want}, got {:?}", got.map(|_| "read"))),
        }
        if let Some(fill) = case["filled"].as_object() {
            if let Err(r) = read(case, Some(fill)) {
                failures.push(format!("{name}, placeholders filled: {r}"));
            }
        }
        if let Some(file) = case["same_as"].as_str() {
            let structured = J::Object(
                [
                    ("headers", serde_json::json!([["Content-Type", "application/cloudevents+json"]])),
                    ("file", J::from(file)),
                ]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            );
            if read(case, None).ok() != read(&structured, None).ok() {
                failures.push(format!("{name}: differs from {file}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn what_the_platforms_add_reads_as_extensions() {
    let read = |file: &str| {
        let body = std::fs::read(format!("{}/{file}", dir())).unwrap();
        http::read(&[("Content-Type", "application/cloudevents+json")], &body).unwrap()
    };
    let dapr = read("dapr-envelope.json");
    assert_eq!(dapr.extension("pubsubname"), Some(&Value::String("order_pub_sub".into())));
    assert_eq!(dapr.traceparent(), Some("00-113ad9c4e42b27583ae98ba698d54255-e3743e35ff56f219-01"));
    assert_eq!(dapr.tracestate(), Some(""));
    let xml = read("dapr-xml.json");
    assert_eq!(
        xml.data().unwrap().as_str(),
        Some("<note><to></to><from>user2</from><message>Order</message></note>")
    );
    let storage = read("google-storage-finalized.json");
    assert_eq!(storage.extension("bucket"), Some(&Value::String("sample-bucket".into())));
    assert_eq!(storage.time().unwrap().subsec_nanos(), 279_744_000);
}
