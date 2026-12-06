```rust
use cloudevents_kit::{Data, Event, http};

let event = Event::builder("1", "/meters/7", "com.example.reading")
    .datacontenttype("text/plain")
    .data(Data::text("230.1"))
    .build()?;
let message = http::binary(&event); // headers and body; send them with any client
assert_eq!(message.header("ce-source"), Some("/meters/7"));
# Ok::<(), cloudevents_kit::Refusal>(())
```
