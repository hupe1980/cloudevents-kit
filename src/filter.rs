//! Subscriptions API filters [SUB §3.2.4]: `exact`, `prefix`, `suffix`, `all`, `any`,
//! `not` and `sql`.
//!
//! The Subscriptions API is a working draft (0.1-wip). It leaves two questions open,
//! and this crate answers them one way, pinned by the test vectors in
//! `tests/vectors/filters/`:
//!
//! - **A missing attribute** makes an `exact`, `prefix` or `suffix` entry false, so `not`
//!   of it is true.
//! - **A value that is not a String** is compared as its canonical string: an Integer in
//!   decimal, a Boolean as `true`/`false`, Binary as Base64, `time` as the text the sender
//!   wrote.
//!
//! Comparison is case-sensitive and byte-wise. Every entry of a dialect must hold, and
//! a list of filters must all hold; an empty list matches everything.
//!
//! `sql` is a CloudEvents SQL expression (see [`sql`](crate::sql)); Knative's key
//! `cesql` is read as the same dialect, and a filter is always written back as `sql`.
//! It matches only when the expression evaluates to Boolean `true` without an error
//! [CESQL §1.2]. A `sql` filter that calls a function that does not exist (or with the
//! wrong number of arguments) is refused as `invalid-expression` at the call: it could
//! never match.
//!
//! An invalid filter is refused when it is parsed or built, never skipped: a
//! subscription with a filter it cannot evaluate would match more than it asked for.
//! (Knative Eventing skips such filters; see the vectors for each difference.) A refusal
//! from a parsed document is [`Refusal::InFilter`], with a JSON Pointer to the failing
//! filter; a shape error carries a [`FilterProblem`] with a stable code.
//!
//! ```
//! # fn main() -> Result<(), cloudevents_kit::Refusal> {
//! use cloudevents_kit::{Event, filter::{Filter, Filters}};
//!
//! // From a subscription's JSON (feature `json`) ...
//! # #[cfg(feature = "json")] {
//! let filters = Filters::parse(r#"[
//!     { "prefix": { "type": "com.example.order." } },
//!     { "not": { "exact": { "subject": "test" } } },
//!     { "sql": "source LIKE '/shop%' AND LENGTH(subject) > 3" }
//! ]"#)?;
//! # }
//! // ... or built in code.
//! let filters = Filters::new([
//!     Filter::prefix("type", "com.example.order.")?,
//!     Filter::not(Filter::exact("subject", "test")?),
//!     Filter::sql("source LIKE '/shop%' AND LENGTH(subject) > 3")?,
//! ]);
//! let event = Event::builder("1", "/shop", "com.example.order.placed").subject("order/42").build()?;
//! assert!(filters.matches(&event));
//! assert!(Filter::exact("type", "").is_err());
//! # Ok(()) }
//! ```

use alloc::{boxed::Box, string::String, vec::Vec};
use core::fmt;

#[cfg(feature = "json")]
use crate::Limits;
use crate::{Event, Refusal, codec::push_json_string, is_valid_attribute_name, sql::Expression, value::View};

/// The entries of an `exact`, `prefix` or `suffix` filter: attribute name and value.
type Entries = Vec<(Box<str>, Box<str>)>;

/// One filter expression. Built by [`Filter::exact`] and friends or parsed with
/// [`Filters::parse`]; an invalid one cannot exist.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Filter(Node);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Node {
    Exact(Entries),
    Prefix(Entries),
    Suffix(Entries),
    All(Vec<Filter>),
    Any(Vec<Filter>),
    Not(Box<Filter>),
    Sql(Expression),
}

fn entry(name: &str, value: &str) -> Result<(Box<str>, Box<str>), Refusal> {
    if !is_valid_attribute_name(name) {
        return Err(FilterProblem::AttributeName.into());
    }
    if value.is_empty() {
        return Err(FilterProblem::EmptyValue.into());
    }
    Ok((name.into(), value.into()))
}

/// A `sql` filter's expression, refused when it calls an unknown function.
fn sql_filter(expression: Expression) -> Result<Filter, Refusal> {
    if let Some(position) = expression.unknown_function() {
        return Err(Refusal::InvalidExpression {
            position,
            reason: "no function of this name takes this number of arguments [CESQL §3.5]",
        });
    }
    Ok(Filter(Node::Sql(expression)))
}

fn non_empty(filters: impl IntoIterator<Item = Filter>) -> Result<Vec<Filter>, Refusal> {
    let v: Vec<Filter> = filters.into_iter().collect();
    if v.is_empty() { Err(FilterProblem::EmptyComposite.into()) } else { Ok(v) }
}

/// What is wrong with a filter's shape [SUB §3.2.4], inside
/// [`Refusal::InvalidFilter`].
///
/// [`code`](FilterProblem::code) is stable: a key for a translated message. `Display`
/// is the English sentence. Where the refusal came from a parsed document,
/// [`Refusal::InFilter`] says where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FilterProblem {
    /// The document is not JSON.
    NotJson,
    /// The filter list is not an array.
    NotAList,
    /// A filter is not a JSON object.
    NotAnObject,
    /// A filter has no dialect, or more than one.
    DialectCount,
    /// The body of `exact`, `prefix` or `suffix` is not an object.
    EntriesNotAnObject,
    /// `exact`, `prefix` or `suffix` has no entry.
    NoEntries,
    /// An attribute name that is not `a-z0-9` [CE §Naming Conventions].
    AttributeName,
    /// An empty value in `exact`, `prefix` or `suffix`.
    EmptyValue,
    /// A value in `exact`, `prefix` or `suffix` that is not a string.
    ValueNotAString,
    /// The body of `all` or `any` is not an array.
    CompositeNotAList,
    /// `all` or `any` with no filter.
    EmptyComposite,
    /// The body of `sql` is not a string.
    SqlNotAString,
}

impl FilterProblem {
    /// A stable kebab-case code: `not-json`, `not-a-list`, `not-an-object`,
    /// `dialect-count`, `entries-not-an-object`, `no-entries`, `attribute-name`,
    /// `empty-value`, `value-not-a-string`, `composite-not-a-list`, `empty-composite`,
    /// `sql-not-a-string`.
    pub fn code(self) -> &'static str {
        match self {
            FilterProblem::NotJson => "not-json",
            FilterProblem::NotAList => "not-a-list",
            FilterProblem::NotAnObject => "not-an-object",
            FilterProblem::DialectCount => "dialect-count",
            FilterProblem::EntriesNotAnObject => "entries-not-an-object",
            FilterProblem::NoEntries => "no-entries",
            FilterProblem::AttributeName => "attribute-name",
            FilterProblem::EmptyValue => "empty-value",
            FilterProblem::ValueNotAString => "value-not-a-string",
            FilterProblem::CompositeNotAList => "composite-not-a-list",
            FilterProblem::EmptyComposite => "empty-composite",
            FilterProblem::SqlNotAString => "sql-not-a-string",
        }
    }
}

impl fmt::Display for FilterProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FilterProblem::NotJson => "the document is not valid JSON",
            FilterProblem::NotAList => "`filters` MUST be an array",
            FilterProblem::NotAnObject => "a filter MUST be a JSON object",
            FilterProblem::DialectCount => "a filter MUST have exactly one dialect",
            FilterProblem::EntriesNotAnObject => "`exact`, `prefix` and `suffix` MUST be JSON objects",
            FilterProblem::NoEntries => "`exact`, `prefix` and `suffix` MUST have at least one entry",
            FilterProblem::AttributeName => {
                "an attribute name MUST be a-z and 0-9 only [CE §Naming Conventions]"
            }
            FilterProblem::EmptyValue => "a value MUST NOT be empty",
            FilterProblem::ValueNotAString => "a value MUST be a string",
            FilterProblem::CompositeNotAList => "`all` and `any` MUST be arrays",
            FilterProblem::EmptyComposite => "`all` and `any` MUST have at least one filter",
            FilterProblem::SqlNotAString => "`sql` MUST be a string",
        })
    }
}

impl From<FilterProblem> for Refusal {
    fn from(problem: FilterProblem) -> Self {
        Refusal::InvalidFilter { problem }
    }
}

impl Filter {
    /// `exact`: the attribute equals `value`.
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidFilter`] for an invalid name or an empty value.
    pub fn exact(name: &str, value: &str) -> Result<Filter, Refusal> {
        Ok(Filter(Node::Exact(alloc::vec![entry(name, value)?])))
    }

    /// `prefix`: the attribute starts with `value`.
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidFilter`] for an invalid name or an empty value.
    pub fn prefix(name: &str, value: &str) -> Result<Filter, Refusal> {
        Ok(Filter(Node::Prefix(alloc::vec![entry(name, value)?])))
    }

    /// `suffix`: the attribute ends with `value`.
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidFilter`] for an invalid name or an empty value.
    pub fn suffix(name: &str, value: &str) -> Result<Filter, Refusal> {
        Ok(Filter(Node::Suffix(alloc::vec![entry(name, value)?])))
    }

    /// `all`: every filter matches.
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidFilter`] for no filters.
    pub fn all(filters: impl IntoIterator<Item = Filter>) -> Result<Filter, Refusal> {
        Ok(Filter(Node::All(non_empty(filters)?)))
    }

    /// `any`: at least one filter matches.
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidFilter`] for no filters.
    pub fn any(filters: impl IntoIterator<Item = Filter>) -> Result<Filter, Refusal> {
        Ok(Filter(Node::Any(non_empty(filters)?)))
    }

    /// `not`: `filter` does not match.
    #[allow(clippy::should_implement_trait)]
    pub fn not(filter: Filter) -> Filter {
        Filter(Node::Not(Box::new(filter)))
    }

    /// `sql`: a CloudEvents SQL expression [CESQL §1.2], parsed with [`Limits::DEFAULT`](crate::Limits::DEFAULT).
    /// It matches when the expression evaluates to Boolean `true` without an error.
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidExpression`] when it does not parse, [`Refusal::TooLarge`]
    /// beyond the limits; also [`Refusal::InvalidExpression`] at a call to a function
    /// that does not exist or with the wrong number of arguments.
    pub fn sql(expression: &str) -> Result<Filter, Refusal> {
        sql_filter(Expression::parse(expression)?)
    }

    /// Parses one filter object, with [`Limits::DEFAULT`] (feature `json`).
    ///
    /// ```
    /// # #[cfg(feature = "json")] {
    /// use cloudevents_kit::{Refusal, filter::{Filter, FilterProblem}};
    ///
    /// assert!(Filter::parse(r#"{"prefix": {"type": "com.example."}}"#).is_ok());
    /// let refusal = Filter::parse(r#"{"not": {"any": []}}"#).unwrap_err();
    /// let Refusal::InFilter { path, refusal } = &refusal else { panic!() };
    /// assert_eq!(&**path, "/not/any");
    /// assert_eq!(**refusal, Refusal::InvalidFilter { problem: FilterProblem::EmptyComposite });
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// As [`Filters::parse`], with the path relative to the object.
    #[cfg(feature = "json")]
    pub fn parse(json: &str) -> Result<Filter, Refusal> {
        Self::parse_with(&Limits::DEFAULT, json)
    }

    /// [`parse`](Filter::parse) with `limits`.
    ///
    /// # Errors
    ///
    /// As [`Filters::parse`].
    #[cfg(feature = "json")]
    pub fn parse_with(limits: &Limits, json: &str) -> Result<Filter, Refusal> {
        let value: serde_json::Value = serde_json::from_str(json).map_err(|_| FilterProblem::NotJson)?;
        parse_filter(limits, &value, 0, &mut 0).map_err(located)
    }

    /// Whether `event` matches. The simple dialects allocate nothing and take time linear
    /// in the expression; `sql` may allocate (see [`sql`](crate::sql)).
    // The closures pick the comparison; a method path would fix `View`'s lifetime.
    #[allow(clippy::redundant_closure_for_method_calls)]
    pub fn matches(&self, event: &Event) -> bool {
        let entries = |list: &[(Box<str>, Box<str>)], test: fn(View<'_>, &str) -> bool| {
            list.iter().all(|(n, v)| event.view(n).is_some_and(|a| test(a, v)))
        };
        match &self.0 {
            Node::Exact(l) => entries(l, |a, v| a.eq_str(v)),
            Node::Prefix(l) => entries(l, |a, v| a.starts_with(v)),
            Node::Suffix(l) => entries(l, |a, v| a.ends_with(v)),
            Node::All(fs) => fs.iter().all(|f| f.matches(event)),
            Node::Any(fs) => fs.iter().any(|f| f.matches(event)),
            Node::Not(f) => !f.matches(event),
            Node::Sql(e) => e.matches(event),
        }
    }
}

/// Writes the filter as Subscriptions API JSON, which parses back to an equal filter.
impl fmt::Display for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        write_filter(&mut out, self);
        f.write_str(&out)
    }
}

fn write_filter(out: &mut String, filter: &Filter) {
    let map = |out: &mut String, dialect: &str, list: &[(Box<str>, Box<str>)]| {
        out.push_str("{\"");
        out.push_str(dialect);
        out.push_str("\":{");
        for (i, (n, v)) in list.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_json_string(out, n);
            out.push(':');
            push_json_string(out, v);
        }
        out.push_str("}}");
    };
    let list = |out: &mut String, dialect: &str, fs: &[Filter]| {
        out.push_str("{\"");
        out.push_str(dialect);
        out.push_str("\":[");
        for (i, f) in fs.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_filter(out, f);
        }
        out.push_str("]}");
    };
    match &filter.0 {
        Node::Exact(l) => map(out, "exact", l),
        Node::Prefix(l) => map(out, "prefix", l),
        Node::Suffix(l) => map(out, "suffix", l),
        Node::All(fs) => list(out, "all", fs),
        Node::Any(fs) => list(out, "any", fs),
        Node::Not(f) => {
            out.push_str("{\"not\":");
            write_filter(out, f);
            out.push('}');
        }
        Node::Sql(e) => {
            out.push_str("{\"sql\":");
            push_json_string(out, e.as_str());
            out.push('}');
        }
    }
}

/// A list of filters, as a subscription's `filters` [SUB §3.2.4]: all must match; an
/// empty list matches everything.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Filters(Vec<Filter>);

impl Filters {
    /// A list of filters.
    pub fn new(filters: impl IntoIterator<Item = Filter>) -> Self {
        Filters(filters.into_iter().collect())
    }

    /// Parses a JSON array of filters, with [`Limits::DEFAULT`] (feature `json`).
    ///
    /// A refusal from inside the list is [`Refusal::InFilter`], whose `path` is a JSON
    /// Pointer (RFC 6901) to the place in the document, such as `/1/any/0`.
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidFilter`] for an invalid filter or invalid JSON,
    /// [`Refusal::InvalidExpression`] for a `sql` expression that does not parse,
    /// [`Refusal::UnsupportedDialect`] for a dialect other than the seven,
    /// [`Refusal::TooLarge`] beyond `filter_depth` or `filter_nodes` (a `sql`
    /// expression's nesting and nodes count toward them).
    #[cfg(feature = "json")]
    pub fn parse(json: &str) -> Result<Filters, Refusal> {
        Self::parse_with(&Limits::DEFAULT, json)
    }

    /// [`parse`](Filters::parse) with `limits`.
    ///
    /// # Errors
    ///
    /// As [`parse`](Filters::parse).
    #[cfg(feature = "json")]
    pub fn parse_with(limits: &Limits, json: &str) -> Result<Filters, Refusal> {
        let value: serde_json::Value = serde_json::from_str(json).map_err(|_| FilterProblem::NotJson)?;
        Self::from_json_value(limits, &value)
    }

    #[cfg(feature = "json")]
    fn from_json_value(limits: &Limits, value: &serde_json::Value) -> Result<Filters, Refusal> {
        let serde_json::Value::Array(items) = value else {
            return Err(FilterProblem::NotAList.into());
        };
        let mut nodes = 0;
        items
            .iter()
            .enumerate()
            .map(|(i, v)| parse_filter(limits, v, 0, &mut nodes).map_err(within(i)))
            .collect::<Result<_, _>>()
            .map(Filters)
            .map_err(located)
    }

    /// Whether `event` matches every filter.
    pub fn matches(&self, event: &Event) -> bool {
        self.0.iter().all(|f| f.matches(event))
    }

    /// The filters.
    pub fn iter(&self) -> core::slice::Iter<'_, Filter> {
        self.0.iter()
    }

    /// The number of filters.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the list is empty (and so matches everything).
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<Filter> for Filters {
    fn from_iter<I: IntoIterator<Item = Filter>>(iter: I) -> Self {
        Filters::new(iter)
    }
}

impl<'a> IntoIterator for &'a Filters {
    type Item = &'a Filter;
    type IntoIter = core::slice::Iter<'a, Filter>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// Writes the list as a JSON array.
impl fmt::Display for Filters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[")?;
        for (i, filter) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(",")?;
            }
            fmt::Display::fmt(filter, f)?;
        }
        f.write_str("]")
    }
}

/// A refusal and the path to it, innermost segment first (each level pushes its own on
/// the way out, so the success path never builds one).
#[cfg(feature = "json")]
type Located = (Vec<String>, Refusal);

#[cfg(feature = "json")]
fn here(refusal: impl Into<Refusal>) -> Located {
    (Vec::new(), refusal.into())
}

/// Prepends `segment` (a key or an index) to the path, escaped for JSON Pointer.
#[cfg(feature = "json")]
fn within(segment: impl fmt::Display) -> impl FnOnce(Located) -> Located {
    move |(mut path, refusal)| {
        let raw = alloc::format!("{segment}");
        path.push(raw.replace('~', "~0").replace('/', "~1"));
        (path, refusal)
    }
}

/// The refusal, wrapped in [`Refusal::InFilter`] when it is not about the document itself.
#[cfg(feature = "json")]
fn located((path, refusal): Located) -> Refusal {
    if path.is_empty() {
        return refusal;
    }
    let mut pointer = String::new();
    for segment in path.iter().rev() {
        pointer.push('/');
        pointer.push_str(segment);
    }
    Refusal::InFilter { path: pointer.into(), refusal: Box::new(refusal) }
}

#[cfg(feature = "json")]
fn parse_filter(
    limits: &Limits,
    v: &serde_json::Value,
    depth: usize,
    nodes: &mut usize,
) -> Result<Filter, Located> {
    use serde_json::Value as J;
    *nodes += 1;
    if *nodes > limits.filter_nodes {
        return Err(here(Refusal::too_large("filter_nodes", limits.filter_nodes, *nodes)));
    }
    if depth >= limits.filter_depth {
        return Err(here(Refusal::too_large("filter_depth", limits.filter_depth, depth + 1)));
    }
    let J::Object(obj) = v else {
        return Err(here(FilterProblem::NotAnObject));
    };
    let mut it = obj.iter();
    let (Some((dialect, body)), None) = (it.next(), it.next()) else {
        return Err(here(FilterProblem::DialectCount));
    };
    let entries = |body: &J, nodes: &mut usize| -> Result<Entries, Located> {
        let J::Object(map) = body else {
            return Err(here(FilterProblem::EntriesNotAnObject));
        };
        if map.is_empty() {
            return Err(here(FilterProblem::NoEntries));
        }
        let mut out = Vec::with_capacity(map.len());
        for (name, value) in map {
            *nodes += 1;
            if *nodes > limits.filter_nodes {
                return Err(here(Refusal::too_large("filter_nodes", limits.filter_nodes, *nodes)));
            }
            let J::String(value) = value else {
                return Err(within(name)(here(FilterProblem::ValueNotAString)));
            };
            out.push(entry(name, value).map_err(|r| within(name)(here(r)))?);
        }
        Ok(out)
    };
    let list = |body: &J, nodes: &mut usize| -> Result<Vec<Filter>, Located> {
        let J::Array(items) = body else {
            return Err(here(FilterProblem::CompositeNotAList));
        };
        let filters = items
            .iter()
            .enumerate()
            .map(|(i, f)| parse_filter(limits, f, depth + 1, nodes).map_err(within(i)))
            .collect::<Result<Vec<_>, _>>()?;
        non_empty(filters).map_err(here)
    };
    let node = match dialect.as_str() {
        "exact" => entries(body, nodes).map(Node::Exact),
        "prefix" => entries(body, nodes).map(Node::Prefix),
        "suffix" => entries(body, nodes).map(Node::Suffix),
        "all" => list(body, nodes).map(Node::All),
        "any" => list(body, nodes).map(Node::Any),
        "not" => parse_filter(limits, body, depth + 1, nodes).map(|f| Node::Not(Box::new(f))),
        "sql" | "cesql" => {
            let J::String(text) = body else {
                return Err(within(dialect)(here(FilterProblem::SqlNotAString)));
            };
            return Expression::parse_in(limits, text, depth, nodes)
                .and_then(sql_filter)
                .map_err(|r| within(dialect)(here(r)));
        }
        other => return Err(here(Refusal::UnsupportedDialect { dialect: other.into() })),
    };
    node.map(Filter).map_err(within(dialect))
}

#[cfg(feature = "json")]
impl<'de> serde::Deserialize<'de> for Filters {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        Filters::from_json_value(&Limits::DEFAULT, &value).map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "json")]
impl<'de> serde::Deserialize<'de> for Filter {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        parse_filter(&Limits::DEFAULT, &value, 0, &mut 0).map_err(|e| serde::de::Error::custom(located(e)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev() -> Event {
        Event::builder("1", "/s", "de.ems.grid.reported").subject("x").extension("n", 42).build().unwrap()
    }

    #[test]
    fn semantics() {
        let e = ev();
        assert!(Filter::exact("type", "de.ems.grid.reported").unwrap().matches(&e));
        assert!(Filter::prefix("type", "de.ems.").unwrap().matches(&e));
        assert!(Filter::suffix("type", ".reported").unwrap().matches(&e));
        assert!(!Filter::exact("type", "DE.ems.grid.reported").unwrap().matches(&e));
        assert!(!Filter::exact("missing", "x").unwrap().matches(&e));
        assert!(Filter::not(Filter::exact("missing", "x").unwrap()).matches(&e));
        assert!(Filter::exact("n", "42").unwrap().matches(&e));
        assert!(Filter::exact("specversion", "1.0").unwrap().matches(&e));
        assert!(Filters::default().matches(&e));
        assert!(
            Filter::any([Filter::exact("subject", "y").unwrap(), Filter::exact("subject", "x").unwrap()])
                .unwrap()
                .matches(&e)
        );
    }

    #[test]
    fn invalid_filters_cannot_exist() {
        assert!(Filter::exact("type", "").is_err());
        assert!(Filter::exact("Type", "x").is_err());
        assert!(Filter::all([]).is_err());
        assert!(Filter::any(Vec::new()).is_err());
    }

    #[cfg(feature = "json")]
    #[test]
    fn parse_rules() {
        for (json, code) in [
            (r#"[{"exact":{"type":""}}]"#, "invalid-filter"),
            (r#"[{"exact":{}}]"#, "invalid-filter"),
            (r#"[{"exact":{"type":"a"},"prefix":{"type":"b"}}]"#, "invalid-filter"),
            (r"[{}]", "invalid-filter"),
            (r#"[{"all":[]}]"#, "invalid-filter"),
            (r#"[{"not":{}}]"#, "invalid-filter"),
            (r#"[{"exact":{"n":1}}]"#, "invalid-filter"),
            (r#"[{"sql":"type = "}]"#, "invalid-expression"),
            (r#"[{"cesql":"NOPE(type)"}]"#, "invalid-expression"),
            (r#"[{"sql":true}]"#, "invalid-filter"),
            (r#"[{"xpath":"/a"}]"#, "unsupported-dialect"),
            (r#"{"exact":{"type":"x"}}"#, "invalid-filter"),
            ("[", "invalid-filter"),
        ] {
            assert_eq!(Filters::parse(json).map_err(|r| r.code()), Err(code), "{json}");
        }
        let deep =
            alloc::format!("[{}{{\"exact\":{{\"a\":\"b\"}}}}{}]", "{\"not\":".repeat(32), "}".repeat(32));
        assert_eq!(Filters::parse(&deep).unwrap_err().code(), "too-large");
        let shallow =
            alloc::format!("[{}{{\"exact\":{{\"a\":\"b\"}}}}{}]", "{\"not\":".repeat(31), "}".repeat(31));
        assert!(Filters::parse(&shallow).is_ok());
    }

    #[cfg(feature = "json")]
    #[test]
    fn display_round_trips() {
        let json = r#"[{"cesql":"type = '\"' OR subject = \"a\\\\b\""},{"all":[{"prefix":{"type":"a\"b"}},{"not":{"any":[{"exact":{"subject":"x","id":"1"}}]}}]},{"suffix":{"type":".x"}}]"#;
        let f = Filters::parse(json).unwrap();
        assert_eq!(Filters::parse(&alloc::string::ToString::to_string(&f)).unwrap(), f);
    }
}
