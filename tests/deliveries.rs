//! Deliveries shaped after the examples each platform documents (Azure Event Grid,
//! Google Eventarc, Dapr pub/sub, Knative brokers), with the placeholders replaced by
//! well-formed values. Every one must read: a refusal here is a bug, or a tolerance to
//! decide on and document.
#![cfg(feature = "json")]

use cloudevents_kit::{Value, http};

#[test]
fn azure_event_grid_structured_and_batch() {
    let one = br#"{
        "specversion": "1.0",
        "type": "Microsoft.Storage.BlobCreated",
        "source": "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg/providers/Microsoft.Storage/storageAccounts/acct",
        "id": "831e1650-001e-001b-66ab-eeb76e069631",
        "time": "2017-06-26T18:41:00.9584103Z",
        "subject": "/blobServices/default/containers/c/blobs/new-file.txt",
        "data": {"api": "PutBlockList", "contentType": "text/plain", "contentLength": 524288,
                 "url": "https://acct.blob.core.windows.net/c/new-file.txt"}
    }"#;
    let e = http::read(&[("Content-Type", "application/cloudevents+json; charset=utf-8")], one).unwrap();
    assert_eq!(e.time().unwrap().subsec_nanos(), 958_410_300);
    let batch = [&b"["[..], one, b",", one, b"]"].concat();
    let events =
        http::read_batch(&[("Content-Type", "application/cloudevents-batch+json; charset=utf-8")], &batch)
            .unwrap();
    assert_eq!(events.len(), 2);
}

#[test]
fn google_eventarc_binary_with_audit_log_extensions() {
    let headers = [
        ("ce-id", "1096434104173400"),
        ("ce-source", "//cloudaudit.googleapis.com/projects/my-project/logs/activity"),
        ("ce-specversion", "1.0"),
        ("ce-type", "google.cloud.audit.log.v1.written"),
        ("ce-time", "2022-03-16T20:20:43.123456789Z"),
        ("ce-subject", "storage.googleapis.com/projects/_/buckets/my-bucket/objects/file.txt"),
        ("ce-methodname", "storage.objects.create"),
        ("ce-servicename", "storage.googleapis.com"),
        ("ce-resourcename", "projects/_/buckets/my-bucket/objects/file.txt"),
        ("ce-recordedtime", "2022-03-16T20:20:43.456Z"),
        (
            "ce-dataschema",
            "https://googleapis.github.io/google-cloudevents/jsonschema/google/events/cloud/audit/v1/LogEntryData.json",
        ),
        ("Content-Type", "application/json; charset=utf-8"),
        ("traceparent", "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
    ];
    let e = http::read(&headers, br#"{"protoPayload":{"methodName":"storage.objects.create"}}"#).unwrap();
    assert_eq!(e.source(), "//cloudaudit.googleapis.com/projects/my-project/logs/activity");
    assert_eq!(e.extension("methodname"), Some(&Value::String("storage.objects.create".into())));
    // A plain `traceparent` HTTP header is W3C Trace Context for the request, not an attribute.
    assert_eq!(e.traceparent(), None);
}

#[test]
fn dapr_pubsub_structured() {
    let body = br#"{
        "specversion": "1.0",
        "type": "com.dapr.event.sent",
        "source": "checkout",
        "id": "5929aaac-a5e2-4ca1-859c-edfe73f11565",
        "datacontenttype": "application/json",
        "data": {"orderId": 1},
        "topic": "orders",
        "pubsubname": "order-pub-sub",
        "traceid": "00-113ad9c4e42b27583ae98ba698d54255-e3743e35ff56f219-01",
        "traceparent": "00-113ad9c4e42b27583ae98ba698d54255-e3743e35ff56f219-01",
        "tracestate": "",
        "time": "2026-12-06T09:30:00Z"
    }"#;
    let r = http::read(&[("content-type", "application/cloudevents+json")], body);
    // Dapr sends an empty `tracestate`; an empty String is valid, so it reads.
    let e = r.unwrap();
    assert_eq!(e.tracestate(), Some(""));
    assert_eq!(e.extension("pubsubname"), Some(&Value::String("order-pub-sub".into())));
}

#[test]
fn knative_broker_binary() {
    let headers = [
        ("Ce-Id", "dfa5b8d6-5c4f-4f9e-9a3b-2f1b2c3d4e5f"),
        ("Ce-Source", "https://knative.dev/eventing/samples/heartbeat"),
        ("Ce-Specversion", "1.0"),
        ("Ce-Type", "dev.knative.eventing.samples.heartbeat"),
        ("Ce-Time", "2026-12-06T09:30:00.123456Z"),
        ("Ce-Knativearrivaltime", "2026-12-06T09:30:00.2Z"),
        ("Ce-Beats", "true"),
        ("Ce-Heart", "yes"),
        ("Ce-The", "42"),
        ("Content-Type", "application/json"),
    ];
    let e = http::read(&headers, br#"{"id":1,"label":""}"#).unwrap();
    assert_eq!(
        e.extension("knativearrivaltime").map(ToString::to_string).as_deref(),
        Some("2026-12-06T09:30:00.2Z")
    );
}
