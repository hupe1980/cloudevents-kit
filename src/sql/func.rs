//! Casts [CESQL §3.7] and the built-in functions [CESQL §3.5].

use alloc::{borrow::Cow, string::String, string::ToString, vec::Vec};

use super::{Evaluation, SqlError, SqlValue};

/// A CESQL type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ty {
    Boolean,
    Integer,
    String,
}

impl Ty {
    pub(crate) fn zero(self) -> SqlValue<'static> {
        match self {
            Ty::Boolean => SqlValue::Boolean(false),
            Ty::Integer => SqlValue::Integer(0),
            Ty::String => SqlValue::String(Cow::Borrowed("")),
        }
    }

    pub(crate) fn of(value: &SqlValue<'_>) -> Ty {
        match value {
            SqlValue::Boolean(_) => Ty::Boolean,
            SqlValue::Integer(_) => Ty::Integer,
            SqlValue::String(_) => Ty::String,
        }
    }
}

/// String to Integer: an optional sign and decimal digits, in 32 bits; otherwise `0`
/// and a cast error.
pub(crate) fn to_int(value: SqlValue<'_>) -> (i32, Option<SqlError>) {
    match value {
        SqlValue::Integer(n) => (n, None),
        SqlValue::Boolean(b) => (i32::from(b), None),
        SqlValue::String(s) => s.parse::<i32>().map_or((0, Some(SqlError::Cast)), |n| (n, None)),
    }
}

/// The implicit cast to Boolean, as operators apply it.
///
/// An Integer is a cast error with `false`. CESQL §3.7 lists Integer to Boolean as a cast
/// engines MUST support, but the TCK expects `NOT 10` to be `true` with a cast error
/// (`not_operator.yaml`, "Invalid int cast"), and the TCK wins. The explicit `BOOL(x)`
/// casts an Integer as §3.7 says.
pub(crate) fn to_bool(value: SqlValue<'_>) -> (bool, Option<SqlError>) {
    match value {
        SqlValue::Boolean(b) => (b, None),
        SqlValue::String(s) => text_to_bool(&s),
        SqlValue::Integer(_) => (false, Some(SqlError::Cast)),
    }
}

fn text_to_bool(s: &str) -> (bool, Option<SqlError>) {
    // Only ASCII letters lower-case to the letters of `true` and `false`, so an ASCII
    // comparison is the spec's "lower case representation".
    if s.eq_ignore_ascii_case("true") {
        (true, None)
    } else if s.eq_ignore_ascii_case("false") {
        (false, None)
    } else {
        (false, Some(SqlError::Cast))
    }
}

/// Any value to String: never fails.
pub(crate) fn to_text(value: SqlValue<'_>) -> Cow<'_, str> {
    match value {
        SqlValue::String(s) => s,
        SqlValue::Boolean(b) => Cow::Borrowed(if b { "true" } else { "false" }),
        SqlValue::Integer(n) => Cow::Owned(n.to_string()),
    }
}

/// The implicit cast of `value` to `ty`; a failed cast gives the zero value.
pub(crate) fn cast(value: SqlValue<'_>, ty: Ty) -> (SqlValue<'_>, Option<SqlError>) {
    match ty {
        Ty::String => (SqlValue::String(to_text(value)), None),
        Ty::Integer => {
            let (n, e) = to_int(value);
            (SqlValue::Integer(n), e)
        }
        Ty::Boolean => {
            let (b, e) = to_bool(value);
            (SqlValue::Boolean(b), e)
        }
    }
}

/// A built-in function, resolved by name and arity when the expression is parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Func {
    Length,
    Concat,
    ConcatWs,
    Lower,
    Upper,
    Trim,
    Left,
    Right,
    Substring,
    Abs,
    Int,
    Bool,
    String,
}

/// Name, function, least and most arguments.
const BUILTINS: [(&str, Func, usize, usize); 13] = [
    ("LENGTH", Func::Length, 1, 1),
    ("CONCAT", Func::Concat, 0, usize::MAX),
    ("CONCAT_WS", Func::ConcatWs, 1, usize::MAX),
    ("LOWER", Func::Lower, 1, 1),
    ("UPPER", Func::Upper, 1, 1),
    ("TRIM", Func::Trim, 1, 1),
    ("LEFT", Func::Left, 2, 2),
    ("RIGHT", Func::Right, 2, 2),
    ("SUBSTRING", Func::Substring, 2, 3),
    ("ABS", Func::Abs, 1, 1),
    ("INT", Func::Int, 1, 1),
    ("BOOL", Func::Bool, 1, 1),
    ("STRING", Func::String, 1, 1),
];

impl Func {
    /// The built-in called `name` (case-insensitive) that takes `arity` arguments.
    pub(crate) fn resolve(name: &str, arity: usize) -> Option<Func> {
        BUILTINS
            .iter()
            .find(|(n, _, min, max)| n.eq_ignore_ascii_case(name) && (*min..=*max).contains(&arity))
            .map(|(_, f, _, _)| *f)
    }

    pub(crate) fn returns(self) -> Ty {
        match self {
            Func::Length | Func::Abs | Func::Int => Ty::Integer,
            Func::Bool => Ty::Boolean,
            _ => Ty::String,
        }
    }

    /// The type argument `i` is cast to; `None` for the casting functions, which take
    /// any type and cast explicitly.
    fn param(self, i: usize) -> Option<Ty> {
        match self {
            Func::Int | Func::Bool | Func::String => None,
            Func::Abs => Some(Ty::Integer),
            Func::Left | Func::Right | Func::Substring if i > 0 => Some(Ty::Integer),
            _ => Some(Ty::String),
        }
    }

    /// Casts the arguments and runs the function. `max` bounds a String result in
    /// bytes; a longer one is `''` with a function-evaluation error.
    pub(crate) fn call(self, args: Vec<SqlValue<'_>>, max: usize) -> Evaluation<'_> {
        let mut first = None;
        let args: Vec<SqlValue<'_>> = args
            .into_iter()
            .enumerate()
            .map(|(i, v)| match self.param(i) {
                Some(ty) => {
                    let (v, e) = cast(v, ty);
                    first = first.or(e);
                    v
                }
                None => v,
            })
            .collect();
        let out = self.run(args, max);
        Evaluation { value: out.value, error: first.or(out.error) }
    }

    fn run(self, args: Vec<SqlValue<'_>>, max: usize) -> Evaluation<'_> {
        let mut it = args.into_iter();
        match self {
            Func::Length => {
                let n = next_text(&mut it).chars().count();
                ok(SqlValue::Integer(i32::try_from(n).unwrap_or(i32::MAX)))
            }
            Func::Lower => capped(Cow::Owned(next_text(&mut it).to_lowercase()), max),
            Func::Upper => capped(Cow::Owned(next_text(&mut it).to_uppercase()), max),
            Func::Trim => ok(SqlValue::String(match next_text(&mut it) {
                Cow::Borrowed(s) => Cow::Borrowed(s.trim()),
                Cow::Owned(s) => Cow::Owned(s.trim().into()),
            })),
            Func::Concat => join(&it.map(to_text).collect::<Vec<_>>(), "", max),
            Func::ConcatWs => {
                let sep = next_text(&mut it);
                join(&it.map(to_text).collect::<Vec<_>>(), &sep, max)
            }
            Func::Left | Func::Right | Func::Substring => {
                let s = next_text(&mut it);
                let ints: Vec<i32> = it.map(|v| to_int(v).0).collect();
                slice(self, s, &ints)
            }
            Func::Abs => {
                let n = it.next().map_or(0, |v| to_int(v).0);
                match n.checked_abs() {
                    Some(a) => ok(SqlValue::Integer(a)),
                    // ABS(-2147483648) is 2147483647 with a math error [CESQL §3.5.2].
                    None => Evaluation { value: SqlValue::Integer(i32::MAX), error: Some(SqlError::Math) },
                }
            }
            Func::Int => {
                let (n, error) = it.next().map_or((0, None), to_int);
                Evaluation { value: SqlValue::Integer(n), error }
            }
            Func::Bool => {
                let (b, error) = match it.next() {
                    // The explicit cast: an Integer is `true` unless 0 [CESQL §3.7].
                    Some(SqlValue::Integer(n)) => (n != 0, None),
                    Some(v) => to_bool(v),
                    None => (false, None),
                };
                Evaluation { value: SqlValue::Boolean(b), error }
            }
            Func::String => capped(next_text(&mut it), max),
        }
    }
}

fn next_text<'a>(it: &mut impl Iterator<Item = SqlValue<'a>>) -> Cow<'a, str> {
    it.next().map_or(Cow::Borrowed(""), to_text)
}

fn ok(value: SqlValue<'_>) -> Evaluation<'_> {
    Evaluation { value, error: None }
}

fn fn_error(value: SqlValue<'_>) -> Evaluation<'_> {
    Evaluation { value, error: Some(SqlError::FunctionEvaluation) }
}

/// A String result, or `''` with a function-evaluation error beyond `max` bytes.
fn capped(s: Cow<'_, str>, max: usize) -> Evaluation<'_> {
    if s.len() > max { fn_error(Ty::String.zero()) } else { ok(SqlValue::String(s)) }
}

/// `parts` joined by `sep`, refused before allocating when the result would exceed
/// `max` bytes.
fn join<'a>(parts: &[Cow<'a, str>], sep: &str, max: usize) -> Evaluation<'a> {
    let seps = sep.len().saturating_mul(parts.len().saturating_sub(1));
    let len = parts.iter().fold(seps, |n, p| n.saturating_add(p.len()));
    if len > max {
        return fn_error(Ty::String.zero());
    }
    let mut out = String::with_capacity(len);
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        out.push_str(p);
    }
    ok(SqlValue::String(Cow::Owned(out)))
}

/// The byte offset of character `k` of `s`, or `s.len()` past the end.
fn byte_at(s: &str, k: usize) -> usize {
    s.char_indices().nth(k).map_or(s.len(), |(i, _)| i)
}

/// Characters `from..to` of `s` (character indices, clamped to the end).
fn chars(s: Cow<'_, str>, from: usize, to: usize) -> Cow<'_, str> {
    let start = byte_at(&s, from);
    let end = byte_at(&s, to).max(start);
    match s {
        Cow::Borrowed(b) => Cow::Borrowed(b.get(start..end).unwrap_or_default()),
        Cow::Owned(o) => Cow::Owned(o.get(start..end).unwrap_or_default().into()),
    }
}

/// `LEFT`, `RIGHT` and `SUBSTRING` [CESQL §3.5.1], counting Unicode scalar values.
fn slice<'a>(f: Func, s: Cow<'a, str>, ints: &[i32]) -> Evaluation<'a> {
    let len = s.chars().count();
    let first = ints.first().copied().unwrap_or(0);
    match f {
        Func::Left | Func::Right => {
            let Ok(n) = usize::try_from(first) else {
                // A negative count returns `x` with an error.
                return fn_error(SqlValue::String(s));
            };
            if n >= len {
                ok(SqlValue::String(s))
            } else if f == Func::Left {
                ok(SqlValue::String(chars(s, 0, n)))
            } else {
                ok(SqlValue::String(chars(s, len - n, len)))
            }
        }
        _ => {
            let len = i64::try_from(len).unwrap_or(i64::MAX);
            let pos = i64::from(first);
            if pos > len || pos < -len {
                return fn_error(Ty::String.zero());
            }
            let count = match ints.get(1) {
                Some(&n) if n < 0 => return fn_error(Ty::String.zero()),
                Some(&n) => i64::from(n),
                None => len,
            };
            if pos == 0 {
                return ok(Ty::String.zero());
            }
            let start = if pos > 0 { pos - 1 } else { len + pos };
            let end = start.saturating_add(count).min(len);
            let index = |n: i64| usize::try_from(n).unwrap_or(0);
            ok(SqlValue::String(chars(s, index(start), index(end))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> SqlValue<'_> {
        SqlValue::String(Cow::Borrowed(v))
    }

    fn call(f: Func, args: alloc::vec::Vec<SqlValue<'_>>) -> Evaluation<'_> {
        f.call(args, 64)
    }

    #[test]
    fn resolution_is_case_insensitive_and_by_arity() {
        assert_eq!(Func::resolve("concat_ws", 1), Some(Func::ConcatWs));
        assert_eq!(Func::resolve("Substring", 3), Some(Func::Substring));
        assert_eq!(Func::resolve("SUBSTRING", 4), None);
        assert_eq!(Func::resolve("CONCAT_WS", 0), None);
        assert_eq!(Func::resolve("NOPE", 1), None);
    }

    #[test]
    fn multibyte_slicing_never_panics() {
        let text = "aä€😀b";
        for p in -8..=8 {
            for n in -2..=8 {
                for f in [Func::Left, Func::Right] {
                    let out = call(f, alloc::vec![s(text), SqlValue::Integer(n)]);
                    let SqlValue::String(r) = out.value else { panic!() };
                    assert!(text.contains(&*r));
                }
                let out =
                    call(Func::Substring, alloc::vec![s(text), SqlValue::Integer(p), SqlValue::Integer(n)]);
                let SqlValue::String(r) = out.value else { panic!() };
                assert!(text.contains(&*r), "{p} {n} {r}");
            }
        }
        assert_eq!(call(Func::Left, alloc::vec![s(text), SqlValue::Integer(2)]).value, s("aä"));
        assert_eq!(call(Func::Right, alloc::vec![s(text), SqlValue::Integer(2)]).value, s("😀b"));
        assert_eq!(
            call(Func::Substring, alloc::vec![s(text), SqlValue::Integer(-3), SqlValue::Integer(2)]).value,
            s("€😀")
        );
        assert_eq!(call(Func::Length, alloc::vec![s(text)]).value, SqlValue::Integer(5));
    }

    #[test]
    fn string_cap() {
        let long = "x".repeat(40);
        let out = call(Func::Concat, alloc::vec![s(&long), s(&long)]);
        assert_eq!((out.value, out.error), (s(""), Some(SqlError::FunctionEvaluation)));
        let out = call(Func::ConcatWs, alloc::vec![s(&long[..30]), s(&long[..20]), s(&long[..20])]);
        assert_eq!(out.error, Some(SqlError::FunctionEvaluation));
        let sharp = "ß".repeat(40);
        let out = call(Func::Upper, alloc::vec![s(&sharp)]);
        assert_eq!(out.error, Some(SqlError::FunctionEvaluation));
        let out = call(Func::Concat, alloc::vec![s(&long[..32]), s(&long[..32])]);
        assert_eq!(out.error, None);
    }

    #[test]
    fn casts() {
        assert_eq!(to_int(s("+7")), (7, None));
        assert_eq!(to_int(s("-2147483648")), (i32::MIN, None));
        assert_eq!(to_int(s("2147483648")), (0, Some(SqlError::Cast)));
        assert_eq!(to_int(s(" 1")), (0, Some(SqlError::Cast)));
        assert_eq!(to_bool(s("TrUe")), (true, None));
        assert_eq!(to_bool(SqlValue::Integer(1)), (false, Some(SqlError::Cast)));
        assert_eq!(call(Func::Bool, alloc::vec![SqlValue::Integer(-3)]).value, SqlValue::Boolean(true));
        assert_eq!(to_text(SqlValue::Integer(-12)), "-12");
    }
}
