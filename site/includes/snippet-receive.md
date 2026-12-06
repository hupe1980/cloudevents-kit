```rust
use cloudevents_kit::http;

// From your server: a `&http::HeaderMap` (feature `http`), pairs, or an iterator.
# let headers = [("ce-specversion", "1.0"), ("ce-id", "1"), ("ce-source", "/meters/7"),
#                ("ce-type", "com.example.reading"), ("content-type", "text/plain")];
# let body = b"230.1";
match http::read(&headers, body) {
    Ok(event) => println!("{event}"), // "com.example.reading 1 from /meters/7"
    Err(refusal) => eprintln!("400 {}: {refusal}", refusal.code()),
}
```
