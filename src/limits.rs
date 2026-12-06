//! Bounds on every input a peer controls.

/// Bounds every reader and filter parser applies. Input beyond a bound is refused with
/// [`Refusal::TooLarge`](crate::Refusal::TooLarge), never clamped.
///
/// ```
/// use cloudevents_kit::Limits;
///
/// // A batch receiver behind Azure Event Grid, which sends up to 5,000 events.
/// const BATCHES: Limits = Limits { batch_events: 5_000, batch_bytes: 5 << 20, ..Limits::DEFAULT };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Limits {
    /// One event: a structured body, or a binary body plus its headers. Default 1 MiB,
    /// Event Grid's per-event maximum; the specification asks receivers to accept at
    /// least 64 KiB.
    pub event_bytes: usize,
    /// One batch body. Default 1 MiB.
    pub batch_bytes: usize,
    /// Events in one batch. Default 1,000.
    pub batch_events: usize,
    /// Attributes in one event, core and extensions. Default 128.
    pub attributes: usize,
    /// One attribute value, in bytes, and a String result of a CloudEvents SQL function.
    /// Default 64 KiB.
    pub attribute_bytes: usize,
    /// The `id`, in bytes. Default 256: ids are keys in deduplication stores and logs.
    pub id_bytes: usize,
    /// Nesting of `all`, `any` and `not` in a parsed filter, and of a CloudEvents SQL
    /// expression (parentheses, operators, arguments) within it. Default 32.
    pub filter_depth: usize,
    /// Filter expressions and `exact`/`prefix`/`suffix` entries in a parsed filter list,
    /// and the operators, operands and list elements of a CloudEvents SQL expression.
    /// Default 1,024.
    pub filter_nodes: usize,
}

impl Limits {
    /// The defaults listed on each field.
    pub const DEFAULT: Limits = Limits {
        event_bytes: 1 << 20,
        batch_bytes: 1 << 20,
        batch_events: 1_000,
        attributes: 128,
        attribute_bytes: 64 << 10,
        id_bytes: 256,
        filter_depth: 32,
        filter_nodes: 1_024,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
