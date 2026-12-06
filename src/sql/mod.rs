//! CloudEvents SQL Expression Language (CESQL) v1.0: the Subscriptions API's `sql`
//! filter dialect [CESQL §1.2], [SUB §3.2.4.1].
//!
//! An [`Expression`] is parsed once and evaluated against any number of events. CESQL is
//! total: every operator and function returns a value, also when it fails, and the
//! failure is reported next to it. [`Expression::evaluate`] returns both, the value and
//! the first error; [`Expression::matches`] is the filter verdict: Boolean `true` with
//! no error [CESQL §1.2].
//!
//! ```
//! # fn main() -> Result<(), cloudevents_kit::Refusal> {
//! use cloudevents_kit::{Event, sql::{Expression, SqlError, SqlValue}};
//!
//! let event = Event::builder("1", "/shop", "com.example.order.placed")
//!     .extension("sequence", "10")
//!     .build()?;
//!
//! let expr = Expression::parse("type LIKE 'com.example.%' AND sequence = 10")?;
//! assert!(expr.matches(&event));
//!
//! let length = Expression::parse("LENGTH(subject)")?;
//! let eval = length.evaluate(&event);
//! assert_eq!(eval.value, SqlValue::Integer(0));
//! assert_eq!(eval.error, Some(SqlError::MissingAttribute));
//!
//! assert_eq!(Expression::parse("type = 'a' AND").unwrap_err().code(), "invalid-expression");
//! # Ok(()) }
//! ```
//!
//! # Semantics
//!
//! - **Attributes**: an Integer extension is an Integer, a Boolean extension a Boolean;
//!   every other attribute (`time`, URIs, Binary) is its canonical String
//!   [CESQL §3.2]. `data` is not addressable.
//! - **Missing attributes**: the operator or function that receives one returns the
//!   zero value of its return type (`false`, `0`, `''`) with
//!   [`SqlError::MissingAttribute`]; a bare missing attribute is `false` [CESQL §3.2].
//! - **Errors**: an operator or function whose operand ended in an error returns its
//!   zero value and passes the error on; a failed implicit cast gives the zero value of
//!   the target type and evaluation goes on. The first error is kept (complete
//!   evaluation mode, [CESQL §4.1]). `AND` and `OR` short-circuit: the side they skip
//!   reports nothing.
//! - **Casts** [CESQL §3.7]: `=`, `!=` and `<>` cast the left operand to the type of the
//!   right; `IN` casts the elements to the type of the left operand; the other operators
//!   cast to their parameter types. Integer to Boolean is a cast error when implicit and
//!   allowed in `BOOL(x)`, as the CESQL TCK expects.
//! - **Integers** are 32-bit and every operator is total: `x / 0` and `x % 0` are `0`
//!   with [`SqlError::Math`]; an overflow of `+`, `-`, `*`, `/` (`-2147483648 / -1`) or
//!   unary `-` wraps around with [`SqlError::Math`]; `ABS(-2147483648)` is `2147483647`
//!   with [`SqlError::Math`].
//! - **Strings** count Unicode scalar values (`LENGTH('ä')` is 1). A function whose
//!   String result would be longer than [`Limits::attribute_bytes`] returns `''` with
//!   [`SqlError::FunctionEvaluation`], so an expression cannot grow memory without bound.
//! - **Functions**: `LENGTH`, `CONCAT`, `CONCAT_WS`, `LOWER`, `UPPER`, `TRIM`, `LEFT`,
//!   `RIGHT`, `SUBSTRING` (2 or 3 arguments), `ABS`, `INT`, `BOOL`, `STRING`, by any
//!   case. An unknown function or a wrong number of arguments evaluates to `false` with
//!   [`SqlError::MissingFunction`]; a [`Filter`](crate::filter::Filter) refuses it as
//!   `invalid-expression` at the call.
//! - **Precedence** follows [CESQL §3.6]: functions, unary `NOT` and `-`, `LIKE`,
//!   `EXISTS`, `IN`, `* / %`, `+ -`, comparisons, then `AND`/`OR`/`XOR`. So
//!   `NOT a = b` is `(NOT a) = b`: write `NOT (a = b)` or `a != b`. `AND`, `OR` and `XOR`
//!   mixed without parentheses are refused, since implementations disagree on their
//!   order.
//! - **Names**: keywords, function names and attribute names are case-insensitive (the
//!   TCK reads `EXISTS SOURCE`). Integer literals outside 32 bits are refused.

mod func;
mod lex;
mod parse;

use alloc::{borrow::Cow, boxed::Box, vec::Vec};
use core::fmt;

use func::{Func, Ty};

use crate::{Event, Limits, Refusal, value::View};

/// A parsed CESQL expression. It displays as the text it was parsed from.
///
/// Parsing bounds the expression by [`Limits`]: nesting (parentheses, unary operators,
/// arguments) and the height of the tree by `filter_depth`, operators, operands and
/// list elements by `filter_nodes`. String results of functions are bounded by
/// `attribute_bytes`, taken when the expression is parsed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Expression {
    source: Box<str>,
    root: Expr,
    max_string: usize,
    unknown_function: Option<usize>,
}

impl Expression {
    /// Parses `text` with [`Limits::DEFAULT`].
    ///
    /// # Errors
    ///
    /// [`Refusal::InvalidExpression`] with the byte offset of a syntax error, an integer
    /// literal outside 32 bits or a `LIKE` pattern that is not a string literal;
    /// [`Refusal::TooLarge`] beyond `filter_depth` or `filter_nodes`.
    ///
    /// ```
    /// use cloudevents_kit::{Refusal, sql::Expression};
    ///
    /// let refusal = Expression::parse("type LIKE subject").unwrap_err();
    /// assert!(matches!(refusal, Refusal::InvalidExpression { position: 10, .. }));
    /// ```
    pub fn parse(text: &str) -> Result<Expression, Refusal> {
        Self::parse_with(&Limits::DEFAULT, text)
    }

    /// [`parse`](Expression::parse) with `limits`.
    ///
    /// # Errors
    ///
    /// As [`parse`](Expression::parse).
    pub fn parse_with(limits: &Limits, text: &str) -> Result<Expression, Refusal> {
        Self::parse_in(limits, text, 0, &mut 0)
    }

    /// Parses inside a filter whose nesting and node count are `depth` and `nodes`.
    pub(crate) fn parse_in(
        limits: &Limits,
        text: &str,
        depth: usize,
        nodes: &mut usize,
    ) -> Result<Expression, Refusal> {
        let parsed = parse::parse(limits, text, depth, nodes)?;
        Ok(Expression {
            source: text.into(),
            root: parsed.root,
            max_string: limits.attribute_bytes,
            unknown_function: parsed.unknown_function,
        })
    }

    /// The byte offset of the first call to a function that does not exist, or with the
    /// wrong number of arguments.
    pub(crate) fn unknown_function(&self) -> Option<usize> {
        self.unknown_function
    }

    /// Evaluates the expression against `event`: the value and the first error.
    ///
    /// Strings in the value borrow from the event or the expression where they can.
    /// Recursion is bounded by the height of the tree, which parsing bounded.
    ///
    /// ```
    /// # fn main() -> Result<(), cloudevents_kit::Refusal> {
    /// use cloudevents_kit::{Event, sql::{Expression, SqlError, SqlValue}};
    ///
    /// let event = Event::builder("1", "/s", "t").build()?;
    /// let expr = Expression::parse("5 / 0")?;
    /// let eval = expr.evaluate(&event);
    /// assert_eq!((eval.value, eval.error), (SqlValue::Integer(0), Some(SqlError::Math)));
    /// # Ok(()) }
    /// ```
    pub fn evaluate<'a>(&'a self, event: &'a Event) -> Evaluation<'a> {
        eval(&Cx { event, max: self.max_string }, &self.root)
    }

    /// Whether `event` passes the expression as a filter: it evaluates to Boolean `true`
    /// without an error [CESQL §1.2].
    pub fn matches(&self, event: &Event) -> bool {
        matches!(self.evaluate(event), Evaluation { value: SqlValue::Boolean(true), error: None })
    }

    /// The text the expression was parsed from.
    pub fn as_str(&self) -> &str {
        &self.source
    }
}

/// Writes the text the expression was parsed from, which parses to an equal expression.
impl fmt::Display for Expression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.source)
    }
}

/// The result of [`Expression::evaluate`]: a value, always, and the first error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation<'a> {
    /// The value. After an error, the value the failing operator or function returned.
    pub value: SqlValue<'a>,
    /// The first error, if any [CESQL §3.3].
    pub error: Option<SqlError>,
}

/// A CESQL value [CESQL §3.1].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SqlValue<'a> {
    /// `true` or `false`.
    Boolean(bool),
    /// A 32-bit signed integer.
    Integer(i32),
    /// Text, borrowed from the event or the expression where it can be.
    String(Cow<'a, str>),
}

impl SqlValue<'_> {
    /// The value with its text owned, to keep beyond the event and the expression.
    pub fn into_owned(self) -> SqlValue<'static> {
        match self {
            SqlValue::Boolean(b) => SqlValue::Boolean(b),
            SqlValue::Integer(n) => SqlValue::Integer(n),
            SqlValue::String(s) => SqlValue::String(Cow::Owned(s.into_owned())),
        }
    }
}

/// `true`/`false`, the integer in decimal, or the text.
impl fmt::Display for SqlValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SqlValue::Boolean(b) => write!(f, "{b}"),
            SqlValue::Integer(n) => write!(f, "{n}"),
            SqlValue::String(s) => f.write_str(s),
        }
    }
}

/// An evaluation error [CESQL §3.3]. Parse errors are [`Refusal::InvalidExpression`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SqlError {
    /// Division or modulo by zero, an integer overflow, `ABS(-2147483648)`.
    Math,
    /// An implicit or explicit cast that failed, such as `INT('abc')`.
    Cast,
    /// An attribute the event does not have.
    MissingAttribute,
    /// A function that does not exist, or a wrong number of arguments.
    MissingFunction,
    /// A function given arguments outside its domain, such as `SUBSTRING('a', 5)`, or a
    /// String result longer than [`Limits::attribute_bytes`].
    FunctionEvaluation,
    /// Any other error. The built-in operators and functions do not raise it.
    Generic,
}

impl SqlError {
    /// A stable kebab-case code: `math`, `cast`, `missing-attribute`,
    /// `missing-function`, `function-evaluation`, `generic`.
    pub fn code(self) -> &'static str {
        match self {
            SqlError::Math => "math",
            SqlError::Cast => "cast",
            SqlError::MissingAttribute => "missing-attribute",
            SqlError::MissingFunction => "missing-function",
            SqlError::FunctionEvaluation => "function-evaluation",
            SqlError::Generic => "generic",
        }
    }
}

impl fmt::Display for SqlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SqlError::Math => "math error: division by zero or integer overflow [CESQL §3.4.2]",
            SqlError::Cast => "cast error: the value cannot be cast to the type required [CESQL §3.7]",
            SqlError::MissingAttribute => "missing attribute: the event has no such attribute [CESQL §3.2]",
            SqlError::MissingFunction => {
                "missing function: no function of that name takes that many arguments [CESQL §3.5]"
            }
            SqlError::FunctionEvaluation => {
                "function evaluation error: an argument outside the function's domain, or a String \
                 result above the limit [CESQL §3.5]"
            }
            SqlError::Generic => "generic error [CESQL §3.3]",
        })
    }
}

impl core::error::Error for SqlError {}

/// The tree. Built only by `parse`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Expr {
    Bool(bool),
    Int(i32),
    Str(Box<str>),
    Attr(Box<str>),
    Exists(Box<str>),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    /// Left-associative binary operators of one precedence level.
    Chain(Box<Expr>, Vec<(Op, Expr)>),
    Like {
        operand: Box<Expr>,
        pattern: Vec<Pat>,
        negated: bool,
    },
    In {
        operand: Box<Expr>,
        set: Vec<Expr>,
        negated: bool,
    },
    /// A call; `None` for a function that does not exist with that arity.
    Call(Option<Func>, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Op {
    And,
    Or,
    Xor,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl Op {
    pub(crate) fn is_logical(self) -> bool {
        matches!(self, Op::And | Op::Or | Op::Xor)
    }

    fn returns(self) -> Ty {
        match self {
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem => Ty::Integer,
            _ => Ty::Boolean,
        }
    }
}

/// One element of a `LIKE` pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Pat {
    /// `%`: any run of characters.
    Any,
    /// `_`: one character.
    One,
    /// The character itself.
    Char(char),
}

struct Cx<'a> {
    event: &'a Event,
    max: usize,
}

fn ok(value: SqlValue<'_>) -> Evaluation<'_> {
    Evaluation { value, error: None }
}

/// The zero value of `ty` with `error`.
fn failed(ty: Ty, error: Option<SqlError>) -> Evaluation<'static> {
    Evaluation { value: ty.zero(), error }
}

fn boolean(b: bool, error: Option<SqlError>) -> Evaluation<'static> {
    Evaluation { value: SqlValue::Boolean(b), error }
}

fn attribute(view: View<'_>) -> SqlValue<'_> {
    match view {
        View::Str(s) => SqlValue::String(Cow::Borrowed(s)),
        View::Bool(b) => SqlValue::Boolean(b),
        View::Int(n) => SqlValue::Integer(n),
        bin @ View::Bin(_) => SqlValue::String(Cow::Owned(bin.to_text())),
    }
}

fn eval<'a>(cx: &Cx<'a>, expr: &'a Expr) -> Evaluation<'a> {
    match expr {
        Expr::Bool(b) => ok(SqlValue::Boolean(*b)),
        Expr::Int(n) => ok(SqlValue::Integer(*n)),
        Expr::Str(s) => ok(SqlValue::String(Cow::Borrowed(s))),
        // The type of the subexpression is unknown here, so Boolean [CESQL §3.2].
        Expr::Attr(name) => cx
            .event
            .view(name)
            .map_or_else(|| failed(Ty::Boolean, Some(SqlError::MissingAttribute)), |v| ok(attribute(v))),
        Expr::Exists(name) => ok(SqlValue::Boolean(cx.event.view(name).is_some())),
        Expr::Not(x) => {
            let o = eval(cx, x);
            if o.error.is_some() {
                return failed(Ty::Boolean, o.error);
            }
            let (b, error) = func::to_bool(o.value);
            boolean(!b, error)
        }
        Expr::Neg(x) => {
            let o = eval(cx, x);
            if o.error.is_some() {
                return failed(Ty::Integer, o.error);
            }
            let (n, error) = func::to_int(o.value);
            let (v, overflow) = n.overflowing_neg();
            Evaluation { value: SqlValue::Integer(v), error: error.or(overflow.then_some(SqlError::Math)) }
        }
        Expr::Chain(first, rest) => {
            let mut acc = eval(cx, first);
            for (op, rhs) in rest {
                acc = if acc.error.is_some() {
                    failed(op.returns(), acc.error)
                } else {
                    binary(cx, *op, acc.value, rhs)
                };
            }
            acc
        }
        Expr::Like { operand, pattern, negated } => {
            let o = eval(cx, operand);
            if o.error.is_some() {
                return failed(Ty::Boolean, o.error);
            }
            boolean(like(&func::to_text(o.value), pattern) != *negated, None)
        }
        Expr::In { operand, set, negated } => {
            let left = eval(cx, operand);
            if left.error.is_some() {
                return failed(Ty::Boolean, left.error);
            }
            let mut first = None;
            for element in set {
                let r = eval(cx, element);
                if r.error.is_some() {
                    return failed(Ty::Boolean, first.or(r.error));
                }
                let (same, error) = same_as(&left.value, r.value);
                first = first.or(error);
                if same {
                    return boolean(!*negated, first);
                }
            }
            boolean(*negated, first)
        }
        Expr::Call(None, _) => failed(Ty::Boolean, Some(SqlError::MissingFunction)),
        Expr::Call(Some(f), args) => {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                let o = eval(cx, arg);
                if o.error.is_some() {
                    return failed(f.returns(), o.error);
                }
                values.push(o.value);
            }
            f.call(values, cx.max)
        }
    }
}

/// `other` cast to the type of `target`, compared with it: the `=` of [CESQL §3.4.2].
fn same_as(target: &SqlValue<'_>, other: SqlValue<'_>) -> (bool, Option<SqlError>) {
    let (cast, error) = func::cast(other, Ty::of(target));
    (&cast == target, error)
}

fn binary<'a>(cx: &Cx<'a>, op: Op, left: SqlValue<'a>, rhs: &'a Expr) -> Evaluation<'a> {
    if let Op::And | Op::Or = op {
        let (l, e1) = func::to_bool(left);
        // Short-circuit: the right side is not evaluated [CESQL §3.4.2].
        if l == (op == Op::Or) {
            return boolean(l, e1);
        }
        let r = eval(cx, rhs);
        if r.error.is_some() {
            return failed(Ty::Boolean, e1.or(r.error));
        }
        let (r, e2) = func::to_bool(r.value);
        return boolean(r, e1.or(e2));
    }
    let r = eval(cx, rhs);
    if r.error.is_some() {
        return failed(op.returns(), r.error);
    }
    match op {
        Op::Xor => {
            let (l, e1) = func::to_bool(left);
            let (r, e2) = func::to_bool(r.value);
            boolean(l != r, e1.or(e2))
        }
        // Ambiguous: the left operand is cast to the right's type [CESQL §3.7].
        Op::Eq | Op::Ne => {
            let (same, error) = same_as(&r.value, left);
            boolean(same == (op == Op::Eq), error)
        }
        _ => {
            let (x, e1) = func::to_int(left);
            let (y, e2) = func::to_int(r.value);
            let cast_error = e1.or(e2);
            let compare = |b: bool| boolean(b, cast_error);
            match op {
                Op::Lt => compare(x < y),
                Op::Le => compare(x <= y),
                Op::Gt => compare(x > y),
                Op::Ge => compare(x >= y),
                _ => {
                    let (n, error) = arithmetic(op, x, y);
                    Evaluation { value: SqlValue::Integer(n), error: cast_error.or(error) }
                }
            }
        }
    }
}

/// Total 32-bit arithmetic: division by zero is `0` and an overflow wraps, both with a
/// math error.
fn arithmetic(op: Op, x: i32, y: i32) -> (i32, Option<SqlError>) {
    let checked = |(n, overflow): (i32, bool)| (n, overflow.then_some(SqlError::Math));
    match op {
        Op::Add => checked(x.overflowing_add(y)),
        Op::Sub => checked(x.overflowing_sub(y)),
        Op::Mul => checked(x.overflowing_mul(y)),
        Op::Div | Op::Rem if y == 0 => (0, Some(SqlError::Math)),
        Op::Div => checked(x.overflowing_div(y)),
        // -2147483648 % -1 is 0, which fits.
        _ => (x.wrapping_rem(y), None),
    }
}

/// Whether `text` matches `pattern`, by character, case-sensitively. Backtracks only to
/// the last `%`, so time is at most text × pattern.
fn like(text: &str, pattern: &[Pat]) -> bool {
    let next = |at: usize| text.get(at..).and_then(|r| r.chars().next());
    let (mut t, mut p) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    loop {
        let c = next(t);
        match (pattern.get(p), c) {
            (Some(Pat::Any), _) => {
                p += 1;
                star = Some((p, t));
                continue;
            }
            (Some(Pat::One), Some(c)) => {
                p += 1;
                t += c.len_utf8();
                continue;
            }
            (Some(Pat::Char(want)), Some(c)) if *want == c => {
                p += 1;
                t += c.len_utf8();
                continue;
            }
            (None, None) => return true,
            _ => {}
        }
        // Mismatch: let the last `%` take one more character.
        let Some((sp, st)) = star else { return false };
        let Some(c) = next(st) else { return false };
        t = st + c.len_utf8();
        p = sp;
        star = Some((sp, t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    fn event() -> Event {
        Event::builder("1", "/s", "t")
            .extension("n", 5)
            .extension("b", true)
            .extension("s", "10")
            .extension("bin", &b"\x00\xff"[..])
            .build()
            .unwrap()
    }

    fn run(src: &str) -> (SqlValue<'static>, Option<SqlError>) {
        let e = event();
        let x = Expression::parse(src).unwrap();
        let out = x.evaluate(&e);
        (out.value.into_owned(), out.error)
    }

    fn int(n: i32) -> SqlValue<'static> {
        SqlValue::Integer(n)
    }

    #[test]
    fn total_arithmetic() {
        assert_eq!(run("-2147483648 / -1"), (int(i32::MIN), Some(SqlError::Math)));
        assert_eq!(run("-2147483648 % -1"), (int(0), None));
        assert_eq!(run("2147483647 + 1"), (int(i32::MIN), Some(SqlError::Math)));
        assert_eq!(run("-2147483648 - 1"), (int(i32::MAX), Some(SqlError::Math)));
        assert_eq!(run("65536 * 65536"), (int(0), Some(SqlError::Math)));
        assert_eq!(run("-(-2147483648)"), (int(i32::MIN), Some(SqlError::Math)));
        assert_eq!(run("ABS(-2147483648)"), (int(i32::MAX), Some(SqlError::Math)));
        assert_eq!(run("-7 % 3"), (int(-1), None));
        assert_eq!(run("-7 / 2"), (int(-3), None));
    }

    #[test]
    fn attribute_types() {
        assert_eq!(run("n + 1"), (int(6), None));
        assert_eq!(run("b"), (SqlValue::Boolean(true), None));
        assert_eq!(run("s = 10"), (SqlValue::Boolean(true), None));
        assert_eq!(run("bin"), (SqlValue::String("AP8=".into()), None));
        assert_eq!(run("specversion"), (SqlValue::String("1.0".into()), None));
        assert_eq!(run("EXISTS id AND NOT EXISTS subject"), (SqlValue::Boolean(true), None));
    }

    #[test]
    fn errors_and_short_circuit() {
        assert_eq!(run("FALSE AND missing"), (SqlValue::Boolean(false), None));
        assert_eq!(run("TRUE OR missing"), (SqlValue::Boolean(true), None));
        assert_eq!(run("NOT (missing = 'x')"), (SqlValue::Boolean(false), Some(SqlError::MissingAttribute)));
        assert_eq!(run("LENGTH(missing) + 1"), (int(0), Some(SqlError::MissingAttribute)));
        assert_eq!(run("NOPE(1)"), (SqlValue::Boolean(false), Some(SqlError::MissingFunction)));
        assert_eq!(run("'abc' + 1"), (int(1), Some(SqlError::Cast)));
        // The first error is kept.
        assert_eq!(run("INT('x') + 1 / 0"), (int(0), Some(SqlError::Cast)));
        assert_eq!(run("1 / 0 + INT('x')"), (int(0), Some(SqlError::Math)));
        assert_eq!(run("1 IN ('x', 1)"), (SqlValue::Boolean(true), Some(SqlError::Cast)));
        assert_eq!(run("1 NOT IN (2, 3)"), (SqlValue::Boolean(true), None));
        assert_eq!(run("1 IN (2, missing, 1)"), (SqlValue::Boolean(false), Some(SqlError::MissingAttribute)));
    }

    #[test]
    fn like_patterns() {
        let pat = |p: &str| match Expression::parse(&alloc::format!("'' LIKE '{p}'")).unwrap().root {
            Expr::Like { pattern, .. } => pattern,
            _ => unreachable!(),
        };
        assert!(like("äbc", &pat("_bc")));
        assert!(like("", &pat("%")));
        assert!(like("abc", &pat("%%c")));
        assert!(!like("abc", &pat("%b")));
        assert!(like("a%c", &pat(r"a\%c")));
        assert!(!like("abc", &pat(r"a\%c")));
        assert!(like(&"a".repeat(200), &pat("%a%a%a%a%a%a%a%a")));
        assert!(!like(&"a".repeat(200), &pat("%a%a%a%a%a%a%a%b")));
    }

    #[test]
    fn display_and_errors() {
        let x = Expression::parse("type  =  'a'").unwrap();
        assert_eq!(x.to_string(), "type  =  'a'");
        assert_eq!(x.as_str(), "type  =  'a'");
        assert_eq!(Expression::parse(&x.to_string()).unwrap(), x);
        assert_eq!(SqlValue::String("x".into()).to_string(), "x");
        assert_eq!(int(-3).to_string(), "-3");
        assert_eq!(SqlError::MissingAttribute.code(), "missing-attribute");
        assert!(SqlError::Math.to_string().contains("CESQL"));
    }
}
