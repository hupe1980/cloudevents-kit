//! The CESQL parser: precedence climbing over the tokens of `lex` [CESQL §2, §3.6].
//!
//! Levels, loosest first: `AND OR XOR`; comparisons; `+ -`; `* / %`; `IN`; `LIKE`;
//! unary `NOT` and `-`; primaries (literals, attributes, `EXISTS`, calls, parentheses).
//! Binary operators of one level associate to the left and become one `Chain`, so a
//! long `a OR b OR c …` is wide, not deep.
//!
//! Recursion (parentheses, unary operators, arguments, set elements) and the height of
//! the tree are bounded by `Limits::filter_depth`, nodes by `Limits::filter_nodes`.

use alloc::{boxed::Box, string::String, vec::Vec};

use super::{
    Expr, Op, Pat,
    func::Func,
    lex::{Kind, LexError, Lexer, Token},
};
use crate::{Limits, Refusal};

type R<T> = Result<T, Refusal>;

/// An expression and the height of its tree.
type Node = (Expr, usize);

const KEYWORDS: [&str; 9] = ["AND", "OR", "XOR", "NOT", "LIKE", "IN", "EXISTS", "TRUE", "FALSE"];

fn invalid(position: usize, reason: &'static str) -> Refusal {
    Refusal::InvalidExpression { position, reason }
}

fn lex_error((position, reason): LexError) -> Refusal {
    invalid(position, reason)
}

fn is_kw(t: &Token<'_>, kw: &str) -> bool {
    matches!(t.kind, Kind::Word(w) if w.eq_ignore_ascii_case(kw))
}

/// CESQL §3.6 puts `AND`, `OR` and `XOR` on one level, left to right; the Go SDK (and so
/// Knative) reads them right to left, and SQL binds `AND` tighter. `a OR b AND c` has a
/// different verdict under each, so a mixture needs parentheses.
const MIXED_LOGIC: &str = "`AND`, `OR` and `XOR` mixed without parentheses: implementations \
                           disagree on the order [CESQL §3.6]";

/// A parsed expression: the tree and the offset of the first call to a function that
/// does not exist.
pub(crate) struct Parsed {
    pub(crate) root: Expr,
    pub(crate) unknown_function: Option<usize>,
}

/// Parses `src`. `depth` and `nodes` carry the counts of an enclosing filter, so the
/// expression and the filter around it share one budget.
pub(crate) fn parse(limits: &Limits, src: &str, depth: usize, nodes: &mut usize) -> R<Parsed> {
    let mut p = Parser { lx: Lexer::new(src), limits, base: depth, depth, nodes, unknown_function: None };
    let (root, _) = p.expr()?;
    let end = p.bump()?;
    if end.kind != Kind::End {
        return Err(invalid(end.pos, "expected an operator or the end of the expression [CESQL §2.1]"));
    }
    Ok(Parsed { root, unknown_function: p.unknown_function })
}

struct Parser<'s, 'n> {
    lx: Lexer<'s>,
    limits: &'n Limits,
    base: usize,
    depth: usize,
    nodes: &'n mut usize,
    unknown_function: Option<usize>,
}

impl<'s> Parser<'s, '_> {
    fn peek(&self) -> R<Token<'s>> {
        let mut lx = self.lx;
        lx.next_token().map_err(lex_error)
    }

    fn peek2(&self) -> R<Token<'s>> {
        let mut lx = self.lx;
        lx.next_token().map_err(lex_error)?;
        lx.next_token().map_err(lex_error)
    }

    fn bump(&mut self) -> R<Token<'s>> {
        self.lx.next_token().map_err(lex_error)
    }

    fn count(&mut self) -> R<()> {
        *self.nodes += 1;
        if *self.nodes > self.limits.filter_nodes {
            return Err(Refusal::too_large("filter_nodes", self.limits.filter_nodes, *self.nodes));
        }
        Ok(())
    }

    fn height(&self, h: usize) -> R<()> {
        let total = self.base.saturating_add(h);
        if total > self.limits.filter_depth {
            return Err(Refusal::too_large("filter_depth", self.limits.filter_depth, total));
        }
        Ok(())
    }

    /// Counts a new node of height `h`.
    fn node(&mut self, e: Expr, h: usize) -> R<Node> {
        self.count()?;
        self.height(h)?;
        Ok((e, h))
    }

    /// Runs `f` one level of recursion deeper.
    fn nested(&mut self, f: impl FnOnce(&mut Self) -> R<Node>) -> R<Node> {
        self.depth += 1;
        if self.depth > self.limits.filter_depth {
            return Err(Refusal::too_large("filter_depth", self.limits.filter_depth, self.depth));
        }
        let out = f(self);
        self.depth -= 1;
        out
    }

    fn expr(&mut self) -> R<Node> {
        self.nested(Self::logic)
    }

    /// One level of left-associative binary operators.
    fn chain(&mut self, next: fn(&mut Self) -> R<Node>, op: fn(&Token<'_>) -> Option<Op>) -> R<Node> {
        let (first, mut h) = next(self)?;
        let mut rest: Vec<(Op, Expr)> = Vec::new();
        while let Some(o) = op(&self.peek()?) {
            let t = self.bump()?;
            if o.is_logical() && rest.first().is_some_and(|(o1, _)| *o1 != o) {
                return Err(invalid(t.pos, MIXED_LOGIC));
            }
            self.count()?;
            let (e, eh) = next(self)?;
            h = h.max(eh);
            rest.push((o, e));
        }
        if rest.is_empty() {
            return Ok((first, h));
        }
        self.height(h + 1)?;
        Ok((Expr::Chain(Box::new(first), rest), h + 1))
    }

    fn logic(&mut self) -> R<Node> {
        self.chain(Self::comparison, |t| match t.kind {
            Kind::Word(w) if w.eq_ignore_ascii_case("AND") => Some(Op::And),
            Kind::Word(w) if w.eq_ignore_ascii_case("OR") => Some(Op::Or),
            Kind::Word(w) if w.eq_ignore_ascii_case("XOR") => Some(Op::Xor),
            _ => None,
        })
    }

    fn comparison(&mut self) -> R<Node> {
        self.chain(Self::additive, |t| match t.kind {
            Kind::Eq => Some(Op::Eq),
            Kind::Ne => Some(Op::Ne),
            Kind::Lt => Some(Op::Lt),
            Kind::Le => Some(Op::Le),
            Kind::Gt => Some(Op::Gt),
            Kind::Ge => Some(Op::Ge),
            _ => None,
        })
    }

    fn additive(&mut self) -> R<Node> {
        self.chain(Self::multiplicative, |t| match t.kind {
            Kind::Plus => Some(Op::Add),
            Kind::Minus => Some(Op::Sub),
            _ => None,
        })
    }

    fn multiplicative(&mut self) -> R<Node> {
        self.chain(Self::in_set, |t| match t.kind {
            Kind::Star => Some(Op::Mul),
            Kind::Slash => Some(Op::Div),
            Kind::Percent => Some(Op::Rem),
            _ => None,
        })
    }

    /// `NOT`, when the keyword after it is `kw`; consumes both.
    fn negated(&mut self, kw: &str) -> R<Option<bool>> {
        let t = self.peek()?;
        let negated = if is_kw(&t, "NOT") && is_kw(&self.peek2()?, kw) {
            self.bump()?;
            true
        } else if is_kw(&t, kw) {
            false
        } else {
            return Ok(None);
        };
        self.bump()?;
        Ok(Some(negated))
    }

    /// `x [NOT] IN (y1, …)` [CESQL §3.4.5].
    fn in_set(&mut self) -> R<Node> {
        let (mut e, mut h) = self.like()?;
        while let Some(negated) = self.negated("IN")? {
            let open = self.bump()?;
            if open.kind != Kind::LParen {
                return Err(invalid(
                    open.pos,
                    "IN takes a parenthesised list of at least one expression [CESQL §2.3]",
                ));
            }
            let mut set = Vec::new();
            let mut sh = h;
            loop {
                let (x, xh) = self.expr()?;
                sh = sh.max(xh);
                set.push(x);
                let t = self.bump()?;
                match t.kind {
                    Kind::Comma => {}
                    Kind::RParen => break,
                    _ => return Err(invalid(t.pos, "expected `,` or `)` in the IN list [CESQL §2.3]")),
                }
            }
            (e, h) = self.node(Expr::In { operand: Box::new(e), set, negated }, sh + 1)?;
        }
        Ok((e, h))
    }

    /// `x [NOT] LIKE 'pattern'` [CESQL §3.4.3].
    fn like(&mut self) -> R<Node> {
        let (mut e, mut h) = self.unary()?;
        while let Some(negated) = self.negated("LIKE")? {
            let t = self.bump()?;
            let Kind::Str(raw, quote) = t.kind else {
                return Err(invalid(t.pos, "the pattern of LIKE MUST be a string literal [CESQL §3.4.3]"));
            };
            let pattern = compile(&unescape(raw, quote));
            (e, h) = self.node(Expr::Like { operand: Box::new(e), pattern, negated }, h + 1)?;
        }
        Ok((e, h))
    }

    fn unary(&mut self) -> R<Node> {
        let t = self.peek()?;
        if is_kw(&t, "NOT") {
            self.bump()?;
            let (x, h) = self.nested(Self::unary)?;
            return self.node(Expr::Not(Box::new(x)), h + 1);
        }
        match t.kind {
            Kind::Minus => {
                self.bump()?;
                let next = self.peek()?;
                if let Kind::Int(digits) = next.kind {
                    // A signed literal, so `-2147483648` is in range [CESQL §2.2].
                    self.bump()?;
                    return self.node(Expr::Int(literal(digits, true, t.pos)?), 1);
                }
                let (x, h) = self.nested(Self::unary)?;
                self.node(Expr::Neg(Box::new(x)), h + 1)
            }
            Kind::Plus => {
                self.bump()?;
                let next = self.bump()?;
                let Kind::Int(digits) = next.kind else {
                    return Err(invalid(next.pos, "`+` is only the sign of an integer literal [CESQL §2.2]"));
                };
                self.node(Expr::Int(literal(digits, false, t.pos)?), 1)
            }
            _ => self.primary(),
        }
    }

    fn primary(&mut self) -> R<Node> {
        let t = self.bump()?;
        match t.kind {
            Kind::Int(digits) => self.node(Expr::Int(literal(digits, false, t.pos)?), 1),
            Kind::Str(raw, quote) => self.node(Expr::Str(unescape(raw, quote).into()), 1),
            Kind::LParen => {
                let inner = self.expr()?;
                let close = self.bump()?;
                if close.kind != Kind::RParen {
                    return Err(invalid(close.pos, "expected `)` [CESQL §2.1]"));
                }
                Ok(inner)
            }
            Kind::Word(w) if w.eq_ignore_ascii_case("TRUE") => self.node(Expr::Bool(true), 1),
            Kind::Word(w) if w.eq_ignore_ascii_case("FALSE") => self.node(Expr::Bool(false), 1),
            Kind::Word(w) if w.eq_ignore_ascii_case("EXISTS") => {
                let id = self.bump()?;
                match id.kind {
                    Kind::Word(name) if is_identifier(name) => self.node(Expr::Exists(lower(name)), 1),
                    _ => Err(invalid(id.pos, "EXISTS takes an attribute name [CESQL §2.3]")),
                }
            }
            Kind::Word(w) if KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(w)) => {
                Err(invalid(t.pos, "expected an expression [CESQL §2.1]"))
            }
            Kind::Word(w) if self.peek()?.kind == Kind::LParen => self.call(w, t.pos),
            Kind::Word(w) if is_identifier(w) => self.node(Expr::Attr(lower(w)), 1),
            Kind::Word(_) => Err(invalid(t.pos, "not an attribute name: a-z and 0-9 only [CESQL §2.2]")),
            _ => Err(invalid(t.pos, "expected an expression [CESQL §2.1]")),
        }
    }

    /// `NAME(arg, …)` [CESQL §2.4]; `(` is next.
    fn call(&mut self, name: &str, pos: usize) -> R<Node> {
        let valid = name.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
            && name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')
            && !KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(name));
        if !valid {
            return Err(invalid(pos, "not a function name: letters and `_` only [CESQL §2.4]"));
        }
        self.bump()?;
        let mut args = Vec::new();
        let mut h = 0;
        if self.peek()?.kind == Kind::RParen {
            self.bump()?;
        } else {
            loop {
                let (x, xh) = self.expr()?;
                h = h.max(xh);
                args.push(x);
                let t = self.bump()?;
                match t.kind {
                    Kind::Comma => {}
                    Kind::RParen => break,
                    _ => return Err(invalid(t.pos, "expected `,` or `)` in the argument list [CESQL §2.4]")),
                }
            }
        }
        let func = Func::resolve(name, args.len());
        if func.is_none() && self.unknown_function.is_none() {
            self.unknown_function = Some(pos);
        }
        self.node(Expr::Call(func, args), h + 1)
    }
}

/// An attribute name: `a-z0-9`, in any case.
///
/// CESQL §2.2 allows lower-case only, but the TCK expects `EXISTS SOURCE` to be true
/// (`exists_expression.yaml`), so a name is read case-insensitively; attribute names are
/// lower-case, so nothing else changes.
fn is_identifier(w: &str) -> bool {
    w.bytes().all(|b| b.is_ascii_alphanumeric()) && !KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(w))
}

fn lower(w: &str) -> Box<str> {
    w.to_ascii_lowercase().into()
}

/// An integer literal; `negative` when a `-` came before it. Out of 32 bits is a parse
/// error [CESQL §2.2].
fn literal(digits: &str, negative: bool, pos: usize) -> R<i32> {
    let out_of_range = || invalid(pos, "integer literals MUST be 32-bit signed integers [CESQL §2.2]");
    let n: u32 = digits.parse().map_err(|_| out_of_range())?;
    let n = if negative { -i64::from(n) } else { i64::from(n) };
    i32::try_from(n).map_err(|_| out_of_range())
}

/// The text of a string literal: `\` before the quote that opened it is dropped.
fn unescape(raw: &str, quote: u8) -> String {
    let (escape, plain) = if quote == b'"' { ("\\\"", "\"") } else { ("\\'", "'") };
    if raw.contains(escape) { raw.replace(escape, plain) } else { raw.into() }
}

/// A `LIKE` pattern: `%`, `_`, and `\%`, `\_` for the characters themselves. Any other
/// `\` is a plain character (the TCK matches `'ab\c' LIKE 'ab\c'`).
fn compile(pattern: &str) -> Vec<Pat> {
    let mut out = Vec::new();
    let mut it = pattern.chars().peekable();
    while let Some(c) = it.next() {
        out.push(match c {
            '\\' => match it.next_if(|n| matches!(n, '%' | '_')) {
                Some(n) => Pat::Char(n),
                None => Pat::Char('\\'),
            },
            '%' => Pat::Any,
            '_' => Pat::One,
            c => Pat::Char(c),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(src: &str) -> Expr {
        parse(&Limits::DEFAULT, src, 0, &mut 0).unwrap_or_else(|r| panic!("{src}: {r}")).root
    }

    fn refused(src: &str) -> (usize, &'static str) {
        match parse(&Limits::DEFAULT, src, 0, &mut 0) {
            Err(Refusal::InvalidExpression { position, reason }) => (position, reason),
            Err(other) => panic!("{src}: {other}"),
            Ok(_) => panic!("{src} parses"),
        }
    }

    fn int(n: i32) -> Expr {
        Expr::Int(n)
    }

    #[test]
    fn precedence_and_associativity() {
        // 4 * 2 + 4 / 2: `*` and `/` bind tighter than `+`.
        assert_eq!(
            tree("4 * 2 + 4 / 2"),
            Expr::Chain(
                Box::new(Expr::Chain(Box::new(int(4)), alloc::vec![(Op::Mul, int(2))])),
                alloc::vec![(Op::Add, Expr::Chain(Box::new(int(4)), alloc::vec![(Op::Div, int(2))]))]
            )
        );
        // A chain of one logical operator is left to right; a mixture needs parentheses.
        assert_eq!(
            tree("a OR b OR c"),
            Expr::Chain(
                Box::new(Expr::Attr("a".into())),
                alloc::vec![(Op::Or, Expr::Attr("b".into())), (Op::Or, Expr::Attr("c".into()))]
            )
        );
        for (src, at) in [("a OR b AND c", 7), ("a AND b XOR c", 8), ("a XOR b OR c", 8)] {
            let r = parse(&Limits::DEFAULT, src, 0, &mut 0).err().unwrap();
            assert!(matches!(r, Refusal::InvalidExpression { position, .. } if position == at), "{src}");
        }
        assert!(parse(&Limits::DEFAULT, "(a OR b) AND c", 0, &mut 0).is_ok());
        // NOT binds tighter than `=`.
        assert_eq!(
            tree("NOT a = b"),
            Expr::Chain(
                Box::new(Expr::Not(Box::new(Expr::Attr("a".into())))),
                alloc::vec![(Op::Eq, Expr::Attr("b".into()))]
            )
        );
        assert_eq!(tree("-2147483648"), int(i32::MIN));
        assert_eq!(tree("+5"), int(5));
        assert_eq!(tree("--10"), Expr::Neg(Box::new(int(-10))));
        assert_eq!(tree("(((1)))"), int(1));
    }

    #[test]
    fn keywords_and_names_are_case_insensitive() {
        assert_eq!(tree("tRuE"), Expr::Bool(true));
        assert_eq!(tree("exists SOURCE"), Expr::Exists("source".into()));
        assert_eq!(
            tree("concat_ws(',')"),
            Expr::Call(Some(Func::ConcatWs), alloc::vec![Expr::Str(",".into())])
        );
        assert_eq!(
            tree("a not like 'x%'"),
            Expr::Like {
                operand: Box::new(Expr::Attr("a".into())),
                pattern: alloc::vec![Pat::Char('x'), Pat::Any],
                negated: true
            }
        );
        assert_eq!(
            tree("a NOT IN (1)"),
            Expr::In { operand: Box::new(Expr::Attr("a".into())), set: alloc::vec![int(1)], negated: true }
        );
    }

    #[test]
    fn escapes() {
        assert_eq!(tree(r"'a\'b'"), Expr::Str("a'b".into()));
        assert_eq!(tree(r#""a\"b\'""#), Expr::Str(r#"a"b\'"#.into()));
        assert_eq!(
            compile(r"a\%\_\c%_"),
            [
                Pat::Char('a'),
                Pat::Char('%'),
                Pat::Char('_'),
                Pat::Char('\\'),
                Pat::Char('c'),
                Pat::Any,
                Pat::One
            ]
        );
    }

    #[test]
    fn unknown_functions_parse() {
        let p = parse(&Limits::DEFAULT, "NOPE(1) OR CONCAT_WS()", 0, &mut 0).unwrap();
        assert_eq!(p.unknown_function, Some(0));
        assert_eq!(parse(&Limits::DEFAULT, "CONCAT()", 0, &mut 0).unwrap().unknown_function, None);
    }

    #[test]
    fn errors_with_offsets() {
        assert_eq!(refused("type = 'a' AND").0, 14);
        assert_eq!(refused("").0, 0);
        assert_eq!(refused("ABC(").0, 4);
        assert_eq!(refused("type LIKE subject").0, 10);
        assert_eq!(refused("2147483648 = sequence").0, 0);
        assert_eq!(refused("1 = -2147483649").0, 4);
        assert_eq!(refused("(1").0, 2);
        assert_eq!(refused("1 2").0, 2);
        assert_eq!(refused("a IN 1").0, 5);
        assert_eq!(refused("a IN ()").0, 6);
        assert_eq!(refused("EXISTS 'a'").0, 7);
        assert_eq!(refused("my_ext = 1").0, 0);
        assert_eq!(refused("F1(1)").0, 0);
        assert_eq!(refused("a NOT b").0, 2);
        assert_eq!(refused("+ a").0, 2);
        assert_eq!(refused("AND").0, 0);
        assert!(refused("x LIKE 123").1.contains("§3.4.3"));
    }

    #[test]
    fn limits() {
        let limits = Limits { filter_depth: 4, filter_nodes: 6, ..Limits::DEFAULT };
        let depth = |src: &str| match parse(&limits, src, 0, &mut 0) {
            Err(Refusal::TooLarge { limit, .. }) => Some(limit),
            Err(other) => panic!("{other}"),
            Ok(_) => None,
        };
        assert_eq!(depth("((1))"), None);
        assert_eq!(depth("((((1))))"), Some("filter_depth"));
        assert_eq!(depth("NOT NOT NOT TRUE"), None);
        assert_eq!(depth("NOT NOT NOT NOT TRUE"), Some("filter_depth"));
        assert_eq!(depth("1 + 1 + 1"), None);
        assert_eq!(depth("1 + 1 + 1 + 1"), Some("filter_nodes"));
        assert_eq!(depth("'a' LIKE 'a' LIKE 'a' LIKE 'a'"), None);
        assert_eq!(depth("'a' LIKE 'a' LIKE 'a' LIKE 'a' LIKE 'a'"), Some("filter_depth"));
    }
}
