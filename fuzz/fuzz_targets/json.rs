//! The JSON event format fed arbitrary bytes: never panics; an accepted event or batch
//! writes to JSON that reads back as the same event, and writing is deterministic.
#![no_main]

use cloudevents_kit::json;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(event) = json::from_slice(data) {
        let out = json::to_vec(&event);
        let again = json::from_slice(&out).expect("a written event reads back");
        assert_eq!(again, event);
        assert_eq!(json::to_vec(&again), out);
    }
    if let Ok(events) = json::batch_from_slice(data) {
        let out = json::batch_to_vec(&events);
        let again = json::batch_from_slice(&out).expect("a written batch reads back");
        assert_eq!(again, events);
        assert_eq!(json::batch_to_vec(&again), out);
    }
});
