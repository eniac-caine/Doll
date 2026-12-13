//! Turns Doll source text into tokens. The rules are in `docs/grammar.md` §1–2.
//!
//! The lexer never stops at the first problem: it records a [`Diagnostic`], skips the
//! offending text and carries on, so one run reports as many problems as possible.

use crate::diagnostic::Diagnostic;
use crate::span::Span;
use crate::token::{Keyword, Token, TokenKind};

/// The result of lexing: the tokens (always ending with [`TokenKind::Eof`]) and any problems.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lexed {
    pub tokens: Vec<Token>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Splits source text into tokens.
pub fn lex(source: &str) -> Lexed {
    let mut lexer = Lexer {
        src: source,
        pos: 0,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
    };
    lexer.run();
    Lexed {
        tokens: lexer.tokens,
        diagnostics: lexer.diagnostics,
    }
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
}

fn is_name_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Characters that can't continue a word, used to swallow a whole bad word after an error.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl<'a> Lexer<'a> {
    fn run(&mut self) {
        if self.src.starts_with('\u{FEFF}') {
            self.pos = '\u{FEFF}'.len_utf8();
        }
        while let Some(c) = self.peek() {
            let start = self.pos;
            match c {
                ' ' | '\t' | '\r' | '\n' => {
                    self.bump();
                }
                '/' if self.peek_at(1) == Some('/') => self.skip_comment(),
                '0'..='9' => self.number(start),
                '"' => self.text(start),
                c if c.is_ascii_alphabetic() => self.word(start),
                '_' => {
                    self.eat_while(is_word_char);
                    self.error(
                        "A name can't start with `_`.",
                        start,
                        Some("start the name with a letter, such as `total_cost`."),
                    );
                }
                c if c.is_alphabetic() => {
                    self.eat_while(is_word_char);
                    self.error(
                        "Names can only use the letters a–z and A–Z in this version of Doll.",
                        start,
                        Some("use English letters in names. Any language is fine inside text in \"quotes\"."),
                    );
                }
                _ => self.symbol(start, c),
            }
        }
        let end = self.src.len();
        self.tokens.push(Token {
            kind: TokenKind::Eof,
            span: Span::new(end, end),
        });
    }

    // ----- helpers -----

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.src[self.pos..].chars().nth(n)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat_while(&mut self, f: impl Fn(char) -> bool) {
        while let Some(c) = self.peek() {
            if !f(c) {
                break;
            }
            self.bump();
        }
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        self.tokens.push(Token {
            kind,
            span: Span::new(start, self.pos),
        });
    }

    fn error(&mut self, message: &str, start: usize, help: Option<&str>) {
        self.error_span(message, Span::new(start, self.pos.max(start + 1)), help);
    }

    fn error_span(&mut self, message: &str, span: Span, help: Option<&str>) {
        let span = Span::new(span.start, span.end.min(self.src.len()).max(span.start));
        let mut d = Diagnostic::new(message, span);
        if let Some(h) = help {
            d = d.with_help(h);
        }
        self.diagnostics.push(d);
    }

    // ----- comments -----

    fn skip_comment(&mut self) {
        self.eat_while(|c| c != '\n');
    }

    // ----- words: names, keywords, currency codes -----

    fn word(&mut self, start: usize) {
        self.eat_while(is_name_continue);
        // A word that continues with non-English letters is reported as a whole.
        if self
            .peek()
            .is_some_and(|c| is_word_char(c) && !c.is_ascii())
        {
            self.eat_while(is_word_char);
            self.error(
                "Names can only use the letters a–z and A–Z in this version of Doll.",
                start,
                Some(
                    "use English letters in names. Any language is fine inside text in \"quotes\".",
                ),
            );
            return;
        }
        let word = &self.src[start..self.pos];
        let kind = if word.len() == 3 && word.bytes().all(|b| b.is_ascii_uppercase()) {
            TokenKind::Currency
        } else if let Some(k) = Keyword::from_word(word) {
            TokenKind::Keyword(k)
        } else {
            TokenKind::Name
        };
        self.push(kind, start);
    }

    // ----- numbers, percentages and dates -----

    fn number(&mut self, start: usize) {
        if let Some(end) = self.date_end(start) {
            self.pos = end;
            self.push(TokenKind::Date, start);
            return;
        }
        if let Some(end) = self.time_end(start) {
            self.pos = end;
            self.push(TokenKind::Time, start);
            return;
        }

        let mut digits = String::new();
        let mut ok = self.digits(&mut digits);

        if self.peek() == Some('.') {
            if self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
                self.bump();
                digits.push('.');
                ok &= self.digits(&mut digits);
            } else {
                let dot = self.pos;
                self.bump();
                self.error_span(
                    "A decimal point needs digits after it.",
                    Span::new(dot, dot + 1),
                    Some(&format!(
                        "write `{}` or `{}.0`.",
                        &self.src[start..dot],
                        &self.src[start..dot]
                    )),
                );
                ok = false;
            }
        }

        // Letters straight after a number: `12abc` or `100USD`.
        if self.peek().is_some_and(is_word_char) {
            let letters_start = self.pos;
            self.eat_while(is_word_char);
            let letters = &self.src[letters_start..self.pos];
            if letters.len() == 3 && letters.bytes().all(|b| b.is_ascii_uppercase()) {
                let help = format!(
                    "put a space between the amount and the currency: `{} {}`.",
                    &self.src[start..letters_start],
                    letters
                );
                self.error(
                    "A currency code must be separated from its amount.",
                    start,
                    Some(&help),
                );
            } else {
                self.error(
                    "A number can't be followed directly by letters.",
                    start,
                    Some("put a space or a symbol between the number and the word."),
                );
            }
            return;
        }

        if self.peek() == Some('%') {
            self.bump();
            if ok {
                self.push(TokenKind::Percent(digits), start);
            }
            return;
        }

        if ok {
            self.push(TokenKind::Number(digits), start);
        }
    }

    /// Reads digits with optional single `_` separators between them, appending the digits
    /// (without separators) to `out`. Reports badly placed underscores. Returns `false`
    /// if there was a problem.
    fn digits(&mut self, out: &mut String) -> bool {
        let mut ok = true;
        let mut last_was_digit = false;
        while let Some(c) = self.peek() {
            match c {
                '0'..='9' => {
                    out.push(c);
                    last_was_digit = true;
                    self.bump();
                }
                '_' => {
                    let at = self.pos;
                    self.bump();
                    let next_is_digit = self.peek().is_some_and(|c| c.is_ascii_digit());
                    // Report only the first bad `_` in a number.
                    if ok && (!last_was_digit || !next_is_digit) {
                        self.error_span(
                            "`_` in a number must sit between two digits.",
                            Span::new(at, at + 1),
                            Some("write numbers like `1_000_000`."),
                        );
                        ok = false;
                    }
                    last_was_digit = false;
                }
                _ => break,
            }
        }
        ok
    }

    /// If the text at `start` is a time of day `dd:dd`, `dd:dd:dd` or `dd:dd:dd.d…` (up to
    /// nine digits after the point), not followed by a letter or digit, returns where it
    /// ends.
    fn time_end(&self, start: usize) -> Option<usize> {
        let b = self.src.as_bytes();
        let two = |at: usize| {
            b.get(at..at + 2)
                .is_some_and(|s| s.iter().all(u8::is_ascii_digit))
        };
        if !(two(start) && b.get(start + 2) == Some(&b':') && two(start + 3)) {
            return None;
        }
        let mut end = start + 5;
        if b.get(end) == Some(&b':') && two(end + 1) {
            end += 3;
            if b.get(end) == Some(&b'.') && b.get(end + 1).is_some_and(u8::is_ascii_digit) {
                end += 1;
                let digits = b[end..].iter().take_while(|c| c.is_ascii_digit()).count();
                if digits > 9 {
                    return None;
                }
                end += digits;
            }
        }
        let next_ok = !b
            .get(end)
            .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b':');
        next_ok.then_some(end)
    }

    /// If the text at `start` is a date `dddd-dd-dd` not followed by a letter or digit,
    /// returns the byte offset where it ends.
    fn date_end(&self, start: usize) -> Option<usize> {
        let b = self.src.as_bytes();
        let end = start + 10;
        if end > b.len() {
            return None;
        }
        let shape_ok = b[start..end].iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            _ => c.is_ascii_digit(),
        });
        // Only look past the date once we know it is all ASCII, so `end` is a char boundary.
        if !shape_ok {
            return None;
        }
        let next_ok = self.src[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_word_char(c));
        next_ok.then_some(end)
    }

    // ----- text -----

    fn text(&mut self, start: usize) {
        self.bump(); // opening quote
        let mut value = String::new();
        loop {
            match self.peek() {
                None | Some('\n') | Some('\r') => {
                    self.error_span(
                        "This text is missing its closing `\"`.",
                        Span::new(start, self.pos),
                        Some("end the text with `\"` on the same line."),
                    );
                    return;
                }
                Some('"') => {
                    self.bump();
                    break;
                }
                Some('\\') => {
                    let esc_start = self.pos;
                    self.bump();
                    match self.peek() {
                        Some('"') => value.push('"'),
                        Some('\\') => value.push('\\'),
                        Some('n') => value.push('\n'),
                        Some('t') => value.push('\t'),
                        None | Some('\n') | Some('\r') => continue,
                        Some(other) => {
                            let end = self.pos + other.len_utf8();
                            self.error_span(
                                &format!("`\\{other}` isn't a valid escape in text."),
                                Span::new(esc_start, end),
                                Some("use `\\\"` for a quote, `\\\\` for a backslash, `\\n` for a new line or `\\t` for a tab."),
                            );
                        }
                    }
                    self.bump();
                }
                Some(c) => {
                    value.push(c);
                    self.bump();
                }
            }
        }
        self.push(TokenKind::Text(value), start);
    }

    // ----- symbols -----

    fn symbol(&mut self, start: usize, c: char) {
        let next = self.peek_at(1);
        let two = |k| (k, 2);
        let one = |k| (k, 1);
        let (kind, len) = match (c, next) {
            ('>', Some('=')) => two(TokenKind::GreaterEqual),
            ('<', Some('=')) => two(TokenKind::LessEqual),
            ('=', Some('=')) => two(TokenKind::EqualEqual),
            ('!', Some('=')) => two(TokenKind::NotEqual),
            ('+', _) => one(TokenKind::Plus),
            ('-', _) => one(TokenKind::Minus),
            ('*', _) => one(TokenKind::Star),
            ('/', _) => one(TokenKind::Slash),
            ('^', _) => one(TokenKind::Caret),
            ('(', _) => one(TokenKind::LParen),
            (')', _) => one(TokenKind::RParen),
            ('{', _) => one(TokenKind::LBrace),
            ('}', _) => one(TokenKind::RBrace),
            (',', _) => one(TokenKind::Comma),
            (';', _) => one(TokenKind::Semicolon),
            ('.', _) => one(TokenKind::Dot),
            ('>', _) => one(TokenKind::Greater),
            ('<', _) => one(TokenKind::Less),
            _ => {
                self.bad_symbol(start, c, next);
                return;
            }
        };
        for _ in 0..len {
            self.bump();
        }
        self.push(kind, start);
    }

    fn bad_symbol(&mut self, start: usize, c: char, next: Option<char>) {
        self.bump();
        match (c, next) {
            ('=', _) => self.error(
                "Doll doesn't use `=` on its own.",
                start,
                Some("use `is` to name a value, `becomes` to change it, or `==` to compare."),
            ),
            ('!', _) => self.error(
                "Doll doesn't use `!` on its own.",
                start,
                Some("use `not`, or `!=` for \"not equal\"."),
            ),
            ('%', _) => self.error(
                "`%` must come straight after a number.",
                start,
                Some("write percentages like `8%`, with no space."),
            ),
            ('&', Some('&')) => {
                self.bump();
                self.error("Doll doesn't use `&&`.", start, Some("use `and`."));
            }
            ('|', Some('|')) => {
                self.bump();
                self.error("Doll doesn't use `||`.", start, Some("use `or`."));
            }
            ('\'', _) => self.error(
                "Text goes in double quotes in Doll.",
                start,
                Some("write text like \"Invoice 1042\"."),
            ),
            _ => self.error(
                &format!("Doll doesn't use the character `{c}`."),
                start,
                None,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind as T;

    /// Lexes `src`, asserts there are no problems, and returns the kinds without `Eof`.
    fn kinds(src: &str) -> Vec<TokenKind> {
        let lexed = lex(src);
        assert!(
            lexed.diagnostics.is_empty(),
            "unexpected problems: {:?}",
            lexed.diagnostics
        );
        let mut kinds: Vec<_> = lexed.tokens.into_iter().map(|t| t.kind).collect();
        assert_eq!(kinds.pop(), Some(T::Eof));
        kinds
    }

    /// Lexes `src` and returns the problem messages.
    fn problems(src: &str) -> Vec<String> {
        lex(src)
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect()
    }

    fn num(s: &str) -> TokenKind {
        T::Number(s.to_string())
    }

    #[test]
    fn empty_source_gives_only_eof() {
        let lexed = lex("");
        assert_eq!(lexed.tokens.len(), 1);
        assert_eq!(lexed.tokens[0].kind, T::Eof);
        assert_eq!(kinds("  \n\t// just a comment\r\n"), vec![]);
    }

    #[test]
    fn byte_order_mark_is_ignored() {
        assert_eq!(kinds("\u{FEFF}x"), vec![T::Name]);
    }

    #[test]
    fn names_keywords_and_contextual_words() {
        assert_eq!(
            kinds("price is total_2 starts at"),
            vec![
                T::Name,
                T::Keyword(Keyword::Is),
                T::Name,
                T::Keyword(Keyword::Starts),
                T::Name, // `at` is contextual
            ]
        );
        assert_eq!(kinds("Is"), vec![T::Name]); // keywords are case-sensitive
    }

    #[test]
    fn every_keyword_round_trips() {
        for &k in Keyword::ALL {
            assert_eq!(kinds(k.as_str()), vec![T::Keyword(k)], "{}", k.as_str());
        }
    }

    #[test]
    fn currency_codes_are_exactly_three_capitals() {
        assert_eq!(kinds("USD"), vec![T::Currency]);
        assert_eq!(kinds("Usd US USDT"), vec![T::Name, T::Name, T::Name]);
        assert_eq!(kinds("19.99 USD"), vec![num("19.99"), T::Currency]);
    }

    #[test]
    fn numbers() {
        assert_eq!(kinds("0"), vec![num("0")]);
        assert_eq!(kinds("1_000_000"), vec![num("1000000")]);
        assert_eq!(kinds("200_000.50"), vec![num("200000.50")]);
        assert_eq!(kinds("0.000_1"), vec![num("0.0001")]);
        // A minus sign is an operator, not part of the number.
        assert_eq!(kinds("-5"), vec![T::Minus, num("5")]);
    }

    #[test]
    fn percentages() {
        assert_eq!(kinds("8%"), vec![T::Percent("8".into())]);
        assert_eq!(kinds("0.25%"), vec![T::Percent("0.25".into())]);
        assert_eq!(kinds("3.500_0%"), vec![T::Percent("3.5000".into())]);
    }

    #[test]
    fn dates() {
        assert_eq!(kinds("2026-12-03"), vec![T::Date]);
        assert_eq!(kinds("2026-12-03 14:30"), vec![T::Date, T::Time]);
        assert_eq!(kinds("14:30:05.123456789"), vec![T::Time]);
        // With spaces it is subtraction.
        assert_eq!(
            kinds("2026 - 12 - 03"),
            vec![num("2026"), T::Minus, num("12"), T::Minus, num("03")]
        );
        // Wrong shapes are not dates.
        assert_eq!(
            kinds("26-12-03"),
            vec![num("26"), T::Minus, num("12"), T::Minus, num("03")]
        );
    }

    #[test]
    fn text_and_escapes() {
        assert_eq!(
            kinds(r#""Invoice 1042""#),
            vec![T::Text("Invoice 1042".into())]
        );
        assert_eq!(
            kinds(r#""say \"hi\"\n\tdone \\""#),
            vec![T::Text("say \"hi\"\n\tdone \\".into())]
        );
        assert_eq!(kinds("\"₹ और €\""), vec![T::Text("₹ और €".into())]);
        assert_eq!(kinds("\"\""), vec![T::Text(String::new())]);
    }

    #[test]
    fn symbols() {
        assert_eq!(
            kinds("+ - * / ^ ( ) { } , ; . > < >= <= == !="),
            vec![
                T::Plus,
                T::Minus,
                T::Star,
                T::Slash,
                T::Caret,
                T::LParen,
                T::RParen,
                T::LBrace,
                T::RBrace,
                T::Comma,
                T::Semicolon,
                T::Dot,
                T::Greater,
                T::Less,
                T::GreaterEqual,
                T::LessEqual,
                T::EqualEqual,
                T::NotEqual,
            ]
        );
        assert_eq!(kinds("a>=b"), vec![T::Name, T::GreaterEqual, T::Name]);
    }

    #[test]
    fn comments_end_at_line_end() {
        assert_eq!(
            kinds("tax is 18%; // GST rate\nshow tax;"),
            vec![
                T::Name,
                T::Keyword(Keyword::Is),
                T::Percent("18".into()),
                T::Semicolon,
                T::Keyword(Keyword::Show),
                T::Name,
                T::Semicolon,
            ]
        );
        // A single slash is division.
        assert_eq!(kinds("a / b"), vec![T::Name, T::Slash, T::Name]);
    }

    #[test]
    fn spans_point_at_the_source() {
        let src = "price is 19.99 USD;";
        let lexed = lex(src);
        let texts: Vec<_> = lexed
            .tokens
            .iter()
            .map(|t| &src[t.span.start..t.span.end])
            .collect();
        assert_eq!(texts, vec!["price", "is", "19.99", "USD", ";", ""]);
    }

    #[test]
    fn helpful_errors_for_unused_symbols() {
        assert_eq!(
            problems("total = 5;"),
            vec!["Doll doesn't use `=` on its own."]
        );
        assert_eq!(problems("!a"), vec!["Doll doesn't use `!` on its own."]);
        assert_eq!(
            problems("8 %"),
            vec!["`%` must come straight after a number."]
        );
        assert_eq!(problems("a && b"), vec!["Doll doesn't use `&&`."]);
        assert_eq!(problems("a || b"), vec!["Doll doesn't use `||`."]);
        assert_eq!(problems("'hi'").len(), 2);
        assert_eq!(
            problems("a @ b"),
            vec!["Doll doesn't use the character `@`."]
        );
    }

    #[test]
    fn bad_numbers() {
        assert_eq!(
            problems("1__0"),
            vec!["`_` in a number must sit between two digits."]
        );
        assert_eq!(
            problems("1_"),
            vec!["`_` in a number must sit between two digits."]
        );
        assert_eq!(
            problems("5."),
            vec!["A decimal point needs digits after it."]
        );
        assert_eq!(
            problems("100USD"),
            vec!["A currency code must be separated from its amount."]
        );
        assert_eq!(
            problems("12abc"),
            vec!["A number can't be followed directly by letters."]
        );
        let d = &lex("100USD").diagnostics[0];
        assert_eq!(
            d.help.as_deref(),
            Some("put a space between the amount and the currency: `100 USD`.")
        );
    }

    #[test]
    fn bad_names_and_text() {
        assert_eq!(problems("_x"), vec!["A name can't start with `_`."]);
        assert_eq!(
            problems("prix_é"),
            vec!["Names can only use the letters a–z and A–Z in this version of Doll."]
        );
        assert_eq!(
            problems("café is 1;"),
            vec!["Names can only use the letters a–z and A–Z in this version of Doll."]
        );
        assert_eq!(
            problems("\"open\nshow x;"),
            vec!["This text is missing its closing `\"`."]
        );
        assert_eq!(
            problems(r#""a\qb""#),
            vec!["`\\q` isn't a valid escape in text."]
        );
    }

    #[test]
    fn keeps_going_after_errors() {
        let lexed = lex("a = 1; b @ 2; c is 3;");
        assert_eq!(lexed.diagnostics.len(), 2);
        let names = lexed
            .tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Name)
            .count();
        assert_eq!(names, 3);
    }
}
