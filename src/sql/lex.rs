//! Tokens of a CESQL expression, with byte offsets [CESQL §2].
//!
//! The lexer looks at bytes. Every boundary it cuts at is an ASCII byte (a quote, an
//! operator, the end of a word), so every slice falls on a character boundary; a
//! non-ASCII character outside a string literal is an error.

/// One token and the byte offset where it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token<'s> {
    pub(crate) kind: Kind<'s>,
    pub(crate) pos: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind<'s> {
    /// Decimal digits, unsigned; the parser applies a sign and checks the range.
    Int(&'s str),
    /// A string literal: the text between the quotes, still escaped, and the quote.
    Str(&'s str, u8),
    /// Letters, digits and `_`, not all digits: a keyword, function name or attribute.
    Word(&'s str),
    LParen,
    RParen,
    Comma,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    End,
}

/// A lexing error: the byte offset and the reason.
pub(crate) type LexError = (usize, &'static str);

/// A cursor over the expression. `Copy`, so the parser peeks by copying it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lexer<'s> {
    src: &'s str,
    pos: usize,
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

impl<'s> Lexer<'s> {
    pub(crate) fn new(src: &'s str) -> Self {
        Lexer { src, pos: 0 }
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.src.as_bytes().get(at).copied()
    }

    /// The next token, consuming it.
    pub(crate) fn next_token(&mut self) -> Result<Token<'s>, LexError> {
        while self.byte(self.pos).is_some_and(|b| b.is_ascii_whitespace()) {
            self.pos += 1;
        }
        let start = self.pos;
        let Some(b) = self.byte(start) else {
            return Ok(Token { kind: Kind::End, pos: start });
        };
        let (kind, len) = match b {
            b'(' => (Kind::LParen, 1),
            b')' => (Kind::RParen, 1),
            b',' => (Kind::Comma, 1),
            b'=' => (Kind::Eq, 1),
            b'+' => (Kind::Plus, 1),
            b'-' => (Kind::Minus, 1),
            b'*' => (Kind::Star, 1),
            b'/' => (Kind::Slash, 1),
            b'%' => (Kind::Percent, 1),
            b'!' if self.byte(start + 1) == Some(b'=') => (Kind::Ne, 2),
            b'<' => match self.byte(start + 1) {
                Some(b'>') => (Kind::Ne, 2),
                Some(b'=') => (Kind::Le, 2),
                _ => (Kind::Lt, 1),
            },
            b'>' if self.byte(start + 1) == Some(b'=') => (Kind::Ge, 2),
            b'>' => (Kind::Gt, 1),
            b'\'' | b'"' => return self.string(b),
            b if is_word_byte(b) => {
                let mut end = start;
                while self.byte(end).is_some_and(is_word_byte) {
                    end += 1;
                }
                let text = self.src.get(start..end).unwrap_or_default();
                self.pos = end;
                let kind =
                    if text.bytes().all(|b| b.is_ascii_digit()) { Kind::Int(text) } else { Kind::Word(text) };
                return Ok(Token { kind, pos: start });
            }
            _ => return Err((start, "unexpected character [CESQL §2]")),
        };
        self.pos = start + len;
        Ok(Token { kind, pos: start })
    }

    /// A string literal opened by `quote` at `self.pos`. `\` followed by the quote
    /// escapes it; any other `\` is a plain character [CESQL §2.2].
    fn string(&mut self, quote: u8) -> Result<Token<'s>, LexError> {
        let start = self.pos;
        let mut at = start + 1;
        loop {
            match self.byte(at) {
                None => return Err((start, "unterminated string literal [CESQL §2.2]")),
                Some(b'\\') if self.byte(at + 1) == Some(quote) => at += 2,
                Some(b) if b == quote => break,
                Some(_) => at += 1,
            }
        }
        let text = self.src.get(start + 1..at).unwrap_or_default();
        self.pos = at + 1;
        Ok(Token { kind: Kind::Str(text, quote), pos: start })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn kinds(src: &str) -> Vec<Kind<'_>> {
        let mut lx = Lexer::new(src);
        let mut out = Vec::new();
        loop {
            let t = lx.next_token().unwrap();
            if t.kind == Kind::End {
                return out;
            }
            out.push(t.kind);
        }
    }

    #[test]
    fn tokens() {
        assert_eq!(
            kinds("a1 = 'x' AND <> != <= >= < > ( ) , + - * / % 123 \"y\""),
            [
                Kind::Word("a1"),
                Kind::Eq,
                Kind::Str("x", b'\''),
                Kind::Word("AND"),
                Kind::Ne,
                Kind::Ne,
                Kind::Le,
                Kind::Ge,
                Kind::Lt,
                Kind::Gt,
                Kind::LParen,
                Kind::RParen,
                Kind::Comma,
                Kind::Plus,
                Kind::Minus,
                Kind::Star,
                Kind::Slash,
                Kind::Percent,
                Kind::Int("123"),
                Kind::Str("y", b'"'),
            ]
        );
        assert_eq!(
            kinds("CONCAT_WS(1abc)"),
            [Kind::Word("CONCAT_WS"), Kind::LParen, Kind::Word("1abc"), Kind::RParen]
        );
    }

    #[test]
    fn strings_and_escapes() {
        assert_eq!(kinds(r"'a\'b'"), [Kind::Str(r"a\'b", b'\'')]);
        assert_eq!(kinds(r#""a\"b'""#), [Kind::Str(r#"a\"b'"#, b'"')]);
        assert_eq!(kinds(r"'ab\c'"), [Kind::Str(r"ab\c", b'\'')]);
        assert_eq!(kinds("'äö€'"), [Kind::Str("äö€", b'\'')]);
    }

    #[test]
    fn errors_with_offsets() {
        let err = |src| {
            let mut lx = Lexer::new(src);
            loop {
                match lx.next_token() {
                    Err(e) => return e.0,
                    Ok(t) if t.kind == Kind::End => panic!("{src} lexes"),
                    Ok(_) => {}
                }
            }
        };
        assert_eq!(err("a = 'x"), 4);
        assert_eq!(err("a ! b"), 2);
        assert_eq!(err("a = ä"), 4);
        assert_eq!(err(r"'\'"), 0);
        assert_eq!(err("a ; b"), 2);
    }
}
