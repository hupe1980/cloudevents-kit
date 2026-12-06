//! Every example in the CloudEvents 1.0.2 documents this crate implements, read and
//! written back: the core specification, the JSON format, the HTTP and Kafka bindings.
#![cfg(feature = "json")]

use cloudevents_kit::{Data, DataKind, Event, Value, http, json, kafka};

/// CE §Example: the context attributes of a pull request event.
#[test]
fn core_spec_example() {
    let e = json::from_slice(
        br#"{
            "specversion" : "1.0",
            "type" : "com.github.pull_request.opened",
            "source" : "https://github.com/cloudevents/spec/pull",
            "subject" : "123",
            "id" : "A234-1234-1234",
            "time" : "2018-04-05T17:31:00Z",
            "comexampleextension1" : "value",
            "comexampleothervalue" : 5,
            "datacontenttype" : "text/xml",
            "data" : "<much wow=\"xml\"/>"
        }"#,
    )
    .unwrap();
    assert_eq!(e.ty(), "com.github.pull_request.opened");
    assert_eq!(e.source(), "https://github.com/cloudevents/spec/pull");
    assert_eq!(e.subject(), Some("123"));
    assert_eq!(e.time().unwrap().as_str(), "2018-04-05T17:31:00Z");
    assert_eq!(e.extension("comexampleextension1"), Some(&Value::String("value".into())));
    assert_eq!(e.extension("comexampleothervalue"), Some(&Value::Integer(5)));
    assert_eq!(e.data().unwrap().as_str(), Some("<much wow=\"xml\"/>"));
    assert_eq!(e.data().unwrap().kind(), DataKind::Text);
    assert_eq!(json::from_slice(&json::to_vec(&e)).unwrap(), e);
}

/// JSON §3.1.1: binary data travels as `data_base64`.
#[test]
fn json_data_base64_example() {
    let e = json::from_slice(
        br#"{
            "specversion" : "1.0",
            "type" : "com.example.someevent",
            "source" : "/mycontext",
            "id" : "A234-1234-1234",
            "time" : "2018-04-05T17:31:00Z",
            "comexampleextension1" : "value",
            "comexampleothervalue" : 5,
            "datacontenttype" : "application/vnd.apache.thrift.binary",
            "data_base64" : "Zm9vYmFy"
        }"#,
    )
    .unwrap();
    assert_eq!(e.data().unwrap().as_bytes(), b"foobar");
    assert_eq!(e.data().unwrap().kind(), DataKind::Binary);
    let out = String::from_utf8(json::to_vec(&e)).unwrap();
    assert!(out.contains(r#""data_base64":"Zm9vYmFy""#), "{out}");
}

/// JSON §3.1: JSON data is embedded as a JSON value, not a string.
#[test]
fn json_data_example() {
    let e = json::from_slice(
        br#"{
            "specversion" : "1.0",
            "type" : "com.example.someevent",
            "source" : "/mycontext",
            "subject": null,
            "id" : "C234-1234-1234",
            "time" : "2018-04-05T17:31:00Z",
            "comexampleextension1" : "value",
            "comexampleothervalue" : 5,
            "datacontenttype" : "application/json",
            "data" : { "appinfoA" : "abc", "appinfoB" : 123, "appinfoC" : true }
        }"#,
    )
    .unwrap();
    assert_eq!(e.subject(), None, "a null attribute is an absent one [JSON §2.4]");
    assert_eq!(e.data().unwrap().kind(), DataKind::Json);
    let v: serde_json::Value = e.data_as().unwrap();
    assert_eq!(v["appinfoB"], 123);
    let out = String::from_utf8(json::to_vec(&e)).unwrap();
    assert!(out.contains(r#""data":{"#), "{out}");
}

/// JSON §4: a batch, and an empty one.
#[test]
fn json_batch_example() {
    let batch = json::batch_from_slice(
        br#"[
            {"specversion":"1.0","type":"com.example.someevent","source":"/mycontext/4","id":"B234-1234-1234",
             "time":"2018-04-05T17:31:00Z","comexampleextension1":"value","comexampleothervalue":5,
             "datacontenttype":"application/vnd.apache.thrift.binary","data_base64":"... base64 encoded string ..."},
            {"specversion":"1.0","type":"com.example.someotherevent","source":"/mycontext/9","id":"C234-1234-1234",
             "time":"2018-04-05T17:31:05Z","comexampleextension1":"value","comexampleothervalue":5,
             "datacontenttype":"application/vnd.apache.thrift.binary","data_base64":"... base64 encoded string ..."}
        ]"#,
    );
    // The specification's batch example carries a placeholder, not Base64.
    let refusal = batch.unwrap_err();
    assert_eq!(refusal.code(), "invalid-attribute");
    assert_eq!(refusal.attribute(), Some("data_base64"));

    let fixed = br#"[
        {"specversion":"1.0","type":"com.example.someevent","source":"/mycontext/4","id":"B234-1234-1234",
         "datacontenttype":"application/vnd.apache.thrift.binary","data_base64":"Zm9v"},
        {"specversion":"1.0","type":"com.example.someotherevent","source":"/mycontext/9","id":"C234-1234-1234"}
    ]"#;
    let batch = json::batch_from_slice(fixed).unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(json::batch_from_slice(&json::batch_to_vec(&batch)).unwrap(), batch);
    assert_eq!(json::batch_from_slice(b"[]").unwrap(), []);
}

/// HTTP §3.1.4: binary mode.
#[test]
fn http_binary_example() {
    let headers = [
        ("ce-specversion", "1.0"),
        ("ce-type", "com.example.someevent"),
        ("ce-time", "2018-04-05T03:56:24Z"),
        ("ce-id", "1234-1234-1234"),
        ("ce-source", "/mycontext/subcontext"),
        ("Content-Type", "application/json; charset=utf-8"),
        ("Content-Length", "nnnn"),
    ];
    let body = br#"{"key":"value"}"#;
    let e = http::read(&headers, body).unwrap();
    assert_eq!(e.source(), "/mycontext/subcontext");
    assert_eq!(e.datacontenttype(), Some("application/json; charset=utf-8"));
    assert_eq!(e.data().unwrap().as_bytes(), body);
    let out = http::binary(&e);
    assert_eq!(out.header("ce-time"), Some("2018-04-05T03:56:24Z"));
    assert_eq!(out.header("content-type"), Some("application/json; charset=utf-8"));
    assert_eq!(http::read(&out.headers, &out.body).unwrap(), e);
}

/// HTTP §3.2.4: structured mode, where the body is the JSON format.
#[test]
fn http_structured_example() {
    let headers = [("Content-Type", "application/cloudevents+json; charset=utf-8")];
    let body = br#"{
        "specversion" : "1.0",
        "type" : "com.example.someevent",
        "time" : "2018-04-05T03:56:24Z",
        "id" : "1234-1234-1234",
        "source" : "/mycontext/subcontext",
        "datacontenttype" : "application/json",
        "data" : { "key" : "value" }
    }"#;
    let e = http::read(&headers, body).unwrap();
    assert_eq!(e.id(), "1234-1234-1234");
    let out = http::structured(&e);
    assert_eq!(http::read(&out.headers, &out.body).unwrap(), e);
}

/// HTTP §3.3: batched mode.
#[test]
fn http_batch_example() {
    let headers = [("Content-Type", "application/cloudevents-batch+json; charset=utf-8")];
    let body = br#"[{"specversion":"1.0","type":"com.example.someevent","time":"2018-04-05T03:56:24Z",
                     "id":"1234-1234-1234","source":"/mycontext/subcontext","data":{"key":"value"}}]"#;
    let events = http::read_batch(&headers, body).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(http::read(&headers, body).unwrap_err().code(), "unsolicited-batch");
    let out = http::batch(&events);
    assert_eq!(http::read_batch(&out.headers, &out.body).unwrap(), events);
}

/// KAFKA §3.2.3: binary mode, the partition key in the message key.
#[test]
fn kafka_binary_example() {
    let headers: [(&str, &[u8]); 7] = [
        ("ce_specversion", b"1.0"),
        ("ce_type", b"com.example.someevent"),
        ("ce_source", b"/mycontext/subcontext"),
        ("ce_id", b"1234-1234-1234"),
        ("ce_time", b"2018-04-05T03:56:24Z"),
        ("content-type", b"application/avro"),
        ("ce_comexampleextension1", b"value"),
    ];
    let e = kafka::read(&headers, Some(b"\x00avro")).unwrap();
    assert_eq!(e.datacontenttype(), Some("application/avro"));
    assert_eq!(e.data().unwrap().as_bytes(), b"\x00avro");
    let e = e.into_builder().partitionkey("mykey").build().unwrap();
    let record = kafka::binary(&e, kafka::Key::PartitionKey).unwrap();
    assert_eq!(record.key.as_deref(), Some(&b"mykey"[..]));
    assert_eq!(kafka::read(&record.headers, record.value.as_deref()).unwrap(), e);
}

/// KAFKA §3.3.3: structured mode.
#[test]
fn kafka_structured_example() {
    let headers: [(&str, &[u8]); 1] = [("content-type", b"application/cloudevents+json; charset=UTF-8")];
    let value = br#"{"specversion":"1.0","type":"com.example.someevent","source":"/mycontext/subcontext",
                     "id":"1234-1234-1234","time":"2018-04-05T03:56:24Z","datacontenttype":"application/xml",
                     "data":"<much wow=\"xml\"/>"}"#;
    let e = kafka::read(&headers, Some(value)).unwrap();
    assert_eq!(e.data().unwrap().as_str(), Some("<much wow=\"xml\"/>"));
    let record = kafka::structured(&e, kafka::Key::None).unwrap();
    assert_eq!(kafka::read(&record.headers, record.value.as_deref()).unwrap(), e);
}

/// KAFKA §3.2: a record without a value is an event without data (a tombstone).
#[test]
fn kafka_tombstone() {
    let headers: [(&str, &[u8]); 4] =
        [("ce_specversion", b"1.0"), ("ce_type", b"t"), ("ce_source", b"/s"), ("ce_id", b"1")];
    let e = kafka::read(&headers, None).unwrap();
    assert!(e.data().is_none());
    let record = kafka::binary(&e, kafka::Key::None).unwrap();
    assert_eq!(record.value, None);
}

/// The builder writes what the readers read.
#[test]
fn builder_example() {
    let e = Event::builder("A234-1234-1234", "/mycontext", "com.example.someevent")
        .datacontenttype("text/plain")
        .data(Data::text("hello"))
        .build()
        .unwrap();
    for m in [http::binary(&e), http::structured(&e)] {
        assert_eq!(http::read(&m.headers, &m.body).unwrap(), e);
    }
}
