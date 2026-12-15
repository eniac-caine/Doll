//! Builds a syntax tree from tokens. The grammar is in `docs/grammar.md` §3–5.
//!
//! The parser is hand-written recursive descent. Like the lexer, it doesn't stop at
//! the first problem: after an error it skips to the end of the statement and carries
//! on, reporting at most one problem per statement.

use crate::ast::*;
use crate::diagnostic::Diagnostic;
use crate::lexer::lex;
use crate::span::Span;
use crate::token::{Keyword as K, Token, TokenKind as T};

/// The result of parsing: the program (as much as could be understood) and any problems,
/// including those found by the lexer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
}

/// Parses a whole source file.
pub fn parse(source: &str) -> Parsed {
    parse_at(source, 0)
}

/// Parses a source file whose text starts at byte `base` of a larger text that holds
/// several files. Every span in the result is shifted by `base`.
pub fn parse_at(source: &str, base: usize) -> Parsed {
    let mut lexed = lex(source);
    let shift = |s: &mut Span| {
        s.start += base;
        s.end += base;
    };
    for t in &mut lexed.tokens {
        shift(&mut t.span);
    }
    for d in &mut lexed.diagnostics {
        shift(&mut d.span);
    }
    let mut p = Parser {
        src: source,
        base,
        tokens: lexed.tokens,
        pos: 0,
        diagnostics: lexed.diagnostics,
        block_depth: 0,
        formula_depth: 0,
        test_depth: 0,
        nesting: 0,
        item_index: 0,
        no_record: 0,
        per_item: 0,
    };
    let program = p.program();
    p.diagnostics.sort_by_key(|d| d.span.start);
    Parsed {
        program,
        diagnostics: p.diagnostics,
    }
}

/// Marks that a problem was reported and the current statement should be abandoned.
#[derive(Debug)]
struct Stopped;

type PResult<T> = Result<T, Stopped>;

/// Deepest nesting of brackets and prefix operators before the parser gives up.
const MAX_NESTING: usize = 64;

struct Parser<'a> {
    src: &'a str,
    /// Where `src` starts in the combined text all spans refer to.
    base: usize,
    tokens: Vec<Token>,
    pos: usize,
    diagnostics: Vec<Diagnostic>,
    block_depth: usize,
    formula_depth: usize,
    test_depth: usize,
    nesting: usize,
    /// Above zero while parsing the index of `item … of`, where `name of` ends the index.
    item_index: usize,
    /// Above zero where `name with …` belongs to a phrase, as in `convolve a with b`,
    /// rather than making a record.
    no_record: usize,
    /// Above zero inside a calculation worked out for each item of a list phrase, such
    /// as the condition of `where`. There, `or else`, `or stop`, `where`, `sorted` and
    /// `grouped` belong to the phrase, not to the calculation, unless inside brackets.
    per_item: usize,
}

impl<'a> Parser<'a> {
    // ===== token helpers =====

    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn kind(&self) -> &T {
        &self.peek().kind
    }

    fn nth_kind(&self, n: usize) -> &T {
        let i = (self.pos + n).min(self.tokens.len() - 1);
        &self.tokens[i].kind
    }

    fn text(&self, token: &Token) -> &'a str {
        &self.src[token.span.start - self.base..token.span.end - self.base]
    }

    fn at_kw(&self, k: K) -> bool {
        *self.kind() == T::Keyword(k)
    }

    /// Is the token `n` ahead the contextual word `word`?
    fn nth_is_word(&self, n: usize, word: &str) -> bool {
        let i = (self.pos + n).min(self.tokens.len() - 1);
        let t = &self.tokens[i];
        t.kind == T::Name && self.text(t) == word
    }

    fn at_word(&self, word: &str) -> bool {
        self.nth_is_word(0, word)
    }

    fn advance(&mut self) -> Token {
        let t = self.tokens[self.pos].clone();
        if t.kind != T::Eof {
            self.pos += 1;
        }
        t
    }

    /// The end of the last token consumed.
    fn prev_end(&self) -> usize {
        if self.pos == 0 {
            self.base
        } else {
            self.tokens[self.pos - 1].span.end
        }
    }

    fn span_from(&self, start: usize) -> Span {
        Span::new(start, self.prev_end().max(start))
    }

    /// Describes the current token for messages, such as "`show`" or "the end of the file".
    fn describe_current(&self) -> String {
        let t = self.peek();
        match t.kind {
            T::Eof => "the end of the file".into(),
            T::Text(_) => "some text".into(),
            _ => format!("`{}`", self.text(t)),
        }
    }

    // ===== problems =====

    fn report(&mut self, span: Span, message: impl Into<String>, help: Option<&str>) {
        let mut d = Diagnostic::new(message, span);
        if let Some(h) = help {
            d = d.with_help(h);
        }
        self.diagnostics.push(d);
    }

    fn error(&mut self, span: Span, message: impl Into<String>, help: Option<&str>) -> Stopped {
        self.report(span, message, help);
        Stopped
    }

    fn error_here(&mut self, message: impl Into<String>, help: Option<&str>) -> Stopped {
        let span = self.peek().span;
        self.error(span, message, help)
    }

    fn enter(&mut self) -> PResult<()> {
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            return Err(self.error_here(
                "This calculation is nested too deeply.",
                Some("split it into smaller named steps."),
            ));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.nesting -= 1;
    }

    // ===== expectations =====

    fn expect(&mut self, kind: T, what: &str, help: Option<&str>) -> PResult<Token> {
        if *self.kind() == kind {
            Ok(self.advance())
        } else {
            let found = self.describe_current();
            Err(self.error_here(
                format!("Doll expected {what} here, but found {found}."),
                help,
            ))
        }
    }

    fn expect_kw(&mut self, k: K, help: Option<&str>) -> PResult<Token> {
        self.expect(T::Keyword(k), &format!("`{}`", k.as_str()), help)
    }

    fn expect_word(&mut self, word: &str, help: Option<&str>) -> PResult<()> {
        if self.at_word(word) {
            self.advance();
            Ok(())
        } else {
            let found = self.describe_current();
            Err(self.error_here(
                format!("Doll expected `{word}` here, but found {found}."),
                help,
            ))
        }
    }

    /// Every statement ends with `;`. If it's missing, report it but carry on as if it
    /// were there, so one missing `;` doesn't hide the next statement.
    fn expect_semicolon(&mut self) {
        if *self.kind() == T::Semicolon {
            self.advance();
        } else if self.pos > 0 && self.tokens[self.pos - 1].kind == T::RBrace {
            // A statement that ends with `}`, such as `a is matrix { … }`, needs no `;`.
        } else {
            let at = self.prev_end();
            self.report(
                Span::new(at, at),
                "This statement needs a `;` at the end.",
                Some("every statement ends with `;`, like a full stop."),
            );
        }
    }

    fn expect_name(&mut self, what: &str) -> PResult<Name> {
        let t = self.peek().clone();
        match t.kind {
            T::Name => {
                self.advance();
                Ok(Name {
                    text: self.text(&t).to_string(),
                    span: t.span,
                })
            }
            T::Keyword(k) => Err(self.error(
                t.span,
                format!("`{}` is a reserved word, so it can't be used as {what}.", k.as_str()),
                Some("choose another name, such as adding a word: `total_amount`."),
            )),
            T::Currency => Err(self.error(
                t.span,
                format!(
                    "`{}` looks like a currency code, so it can't be used as {what}.",
                    self.text(&t)
                ),
                Some("names that are exactly three capital letters are currency codes. Use lowercase letters."),
            )),
            _ => {
                let found = self.describe_current();
                Err(self.error_here(format!("Doll expected {what} here, but found {found}."), None))
            }
        }
    }

    // ===== recovery =====

    /// Skips to the end of the current statement: past the next `;`, past a balanced
    /// `{ … }` block, or up to a `}` that closes the enclosing block.
    fn synchronize(&mut self) {
        loop {
            match self.kind() {
                T::Eof => return,
                T::Semicolon => {
                    self.advance();
                    return;
                }
                T::RBrace => {
                    if self.block_depth > 0 {
                        return;
                    }
                    self.advance();
                }
                T::LBrace => {
                    self.skip_balanced_block();
                    return;
                }
                _ => {
                    self.advance();
                }
            }
        }
    }

    fn skip_balanced_block(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.kind() {
                T::Eof => return,
                T::LBrace => depth += 1,
                T::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        self.advance();
                        return;
                    }
                }
                _ => {}
            }
            self.advance();
        }
    }

    // ===== program and statements =====

    fn program(&mut self) -> Program {
        let mut statements = Vec::new();
        while *self.kind() != T::Eof {
            if *self.kind() == T::RBrace {
                let span = self.advance().span;
                self.report(
                    span,
                    "This `}` doesn't close anything.",
                    Some("check that every `{` has exactly one matching `}`."),
                );
                continue;
            }
            match self.statement(true) {
                Ok(Some(s)) => statements.push(s),
                Ok(None) => {}
                Err(Stopped) => self.synchronize(),
            }
        }
        Program { statements }
    }

    fn statement(&mut self, top_level: bool) -> PResult<Option<Stmt>> {
        let start = self.peek().span.start;
        let kind = self.kind().clone();
        let stmt = match kind {
            T::Keyword(K::If) => self.if_stmt()?,
            T::Keyword(K::Check) => self.check_stmt()?,
            T::Keyword(K::Repeat) => self.repeat_stmt()?,
            T::Keyword(K::For) => self.for_stmt()?,
            T::Keyword(K::Formula) => self.formula_stmt(top_level, false, false)?,
            T::Keyword(K::Answer) => self.answer_stmt()?,
            T::Keyword(K::Fail) => self.fail_stmt()?,
            T::Keyword(K::Use) => self.use_stmt(top_level)?,
            T::Keyword(K::Test) => self.test_stmt(top_level)?,
            T::Keyword(K::Expect) => self.expect_stmt()?,
            T::Keyword(K::Shared) => {
                let keyword = self.advance().span;
                if !top_level {
                    self.report(
                        keyword,
                        "Only names at the top level of a file can be `shared`.",
                        Some("move the definition to the top level of the file."),
                    );
                }
                let shareable = matches!(
                    self.kind(),
                    T::Keyword(K::Formula | K::Record | K::Choice | K::Realtime) | T::Name
                );
                if !shareable {
                    let found = self.describe_current();
                    return Err(self.error_here(
                        format!("`shared` goes before a formula, record, choice or value, but found {found}."),
                        Some("write `shared formula …`, `shared record …` or `shared rate is 5%;`."),
                    ));
                }
                let Some(mut inner) = self.statement(top_level)? else {
                    return Ok(None);
                };
                if matches!(
                    inner.kind,
                    StmtKind::Variable { .. } | StmtKind::Reassign { .. }
                ) {
                    self.report(
                        inner.span,
                        "Only values named with `is` or `are` can be shared, because shared values never change.",
                        None,
                    );
                }
                inner.shared = true;
                inner.span = self.span_from(start);
                return Ok(Some(inner));
            }
            T::Keyword(K::Record) => self.record_stmt(top_level)?,
            T::Keyword(K::Choice) => self.choice_stmt(top_level)?,
            T::Keyword(K::Show) => self.show_stmt()?,
            T::Keyword(K::Add) => self.add_stmt()?,
            T::Keyword(K::Subtract) => self.subtract_stmt()?,
            T::Name if self.at_word("write") && self.write_follows() => self.write_stmt()?,
            T::Name if self.at_word("chart") && self.write_follows() => self.chart_stmt()?,
            T::Name
                if self.at_word("strategy")
                    && *self.nth_kind(1) == T::Name
                    && *self.nth_kind(2) == T::LParen =>
            {
                self.formula_stmt(top_level, false, true)?
            }
            T::Name if (self.at_word("buy") || self.at_word("sell")) && self.write_follows() => {
                self.order_stmt()?
            }
            T::Name if self.at_word("limit") && self.write_follows() => self.limit_stmt()?,
            T::Name => self.name_stmt()?,

            T::Keyword(K::Realtime) => {
                self.advance();
                if !self.at_kw(K::Formula) {
                    let found = self.describe_current();
                    return Err(self.error_here(
                        format!("`realtime` goes before `formula`, but found {found}."),
                        Some("write `realtime formula spread(bid as whole, ask as whole) { … }`."),
                    ));
                }
                self.formula_stmt(top_level, true, false)?
            }
            T::Keyword(K::Otherwise) => {
                return Err(self.error_here(
                    "This `otherwise` isn't attached to anything.",
                    Some("`otherwise` follows the `}` of an `if` block, or is the last case inside a `check`."),
                ));
            }
            T::Keyword(K::When) => {
                return Err(self.error_here(
                    "`when` can only be used inside a `check` block.",
                    Some("write `check value { when … { … } }`."),
                ));
            }
            T::Semicolon => {
                let span = self.advance().span;
                self.report(span, "There's an extra `;` here.", Some("remove it."));
                return Ok(None);
            }
            T::LBrace => {
                return Err(self.error_here(
                    "A block `{ … }` can't stand on its own.",
                    Some("blocks follow `if`, `check`, `repeat`, `for each` or `formula`."),
                ));
            }
            T::Currency => {
                return Err(self.error_here(
                    "A statement can't start with a currency code.",
                    Some("names that are exactly three capital letters are currency codes. Use lowercase letters for names."),
                ));
            }
            _ => {
                let found = self.describe_current();
                return Err(self.error_here(
                    format!("A statement can't start with {found}."),
                    Some("statements start with a name (`total is …`) or a word such as `if`, `show` or `repeat`."),
                ));
            }
        };
        Ok(Some(Stmt {
            kind: stmt,
            span: self.span_from(start),
            shared: false,
        }))
    }

    fn name_stmt(&mut self) -> PResult<StmtKind> {
        let name = self.expect_name("a name")?;
        match self.kind() {
            T::Keyword(K::Is) => {
                self.advance();
                let value = self.expr()?;
                let decimals = self.decimals()?;
                self.expect_semicolon();
                Ok(StmtKind::Binding {
                    name,
                    value,
                    decimals,
                })
            }
            T::Keyword(K::Are) => {
                self.advance();
                let mut items = vec![self.expr()?];
                while *self.kind() == T::Comma {
                    self.advance();
                    items.push(self.expr()?);
                }
                self.expect_semicolon();
                Ok(StmtKind::ListBinding { name, items })
            }
            T::Keyword(K::Starts) => {
                self.advance();
                self.expect_word("at", Some("write `balance starts at 0 USD;`."))?;
                let value = self.expr()?;
                let decimals = self.decimals()?;
                self.expect_semicolon();
                Ok(StmtKind::Variable {
                    name,
                    value,
                    decimals,
                })
            }
            T::Keyword(K::Becomes) => {
                self.advance();
                let value = self.expr()?;
                self.expect_semicolon();
                Ok(StmtKind::Reassign { name, value })
            }
            T::LParen => Err(self.error(
                name.span,
                format!("The answer of `{}(…)` isn't used.", name.text),
                Some("give the answer a name, such as `result is …;`, or `show` it."),
            )),
            T::Dot => Err(self.error_here(
                "The fields of a record can't be changed.",
                Some("make a new record instead, such as `updated is Account with …;`."),
            )),
            _ => {
                let found = self.describe_current();
                Err(self.error_here(
                    format!(
                        "After `{}`, Doll expected `is`, `are`, `starts at` or `becomes`, but found {found}.",
                        name.text
                    ),
                    Some("write `price is 10 USD;` for a value that never changes, or `balance starts at 0 USD;` for one that can."),
                ))
            }
        }
    }

    fn block(&mut self, after: &str) -> PResult<Block> {
        let help = format!("write `{after} {{ … }}`.");
        let open = self.expect(T::LBrace, "`{` to start a block", Some(&help))?;
        self.block_depth += 1;
        let mut statements = Vec::new();
        loop {
            match self.kind() {
                T::RBrace => {
                    self.advance();
                    break;
                }
                T::Eof => {
                    self.block_depth -= 1;
                    return Err(self.error(
                        open.span,
                        "This `{` is never closed.",
                        Some("add a matching `}` at the end of the block."),
                    ));
                }
                _ => match self.statement(false) {
                    Ok(Some(s)) => statements.push(s),
                    Ok(None) => {}
                    Err(Stopped) => self.synchronize(),
                },
            }
        }
        self.block_depth -= 1;
        Ok(Block {
            statements,
            span: self.span_from(open.span.start),
        })
    }

    fn if_stmt(&mut self) -> PResult<StmtKind> {
        self.advance();
        let cond = self.expr()?;
        let body = self.block("if condition")?;
        let mut branches = vec![(cond, body)];
        let mut otherwise = None;
        while self.at_kw(K::Otherwise) {
            self.advance();
            if self.at_kw(K::If) {
                self.advance();
                let cond = self.expr()?;
                let body = self.block("otherwise if condition")?;
                branches.push((cond, body));
            } else {
                otherwise = Some(self.block("otherwise")?);
                break;
            }
        }
        Ok(StmtKind::If {
            branches,
            otherwise,
        })
    }

    fn check_stmt(&mut self) -> PResult<StmtKind> {
        let check_span = self.advance().span;
        let subject = self.expr()?;
        self.expect(
            T::LBrace,
            "`{`",
            Some("write `check value { when … { … } }`."),
        )?;
        self.block_depth += 1;
        let result = self.check_arms(check_span);
        self.block_depth -= 1;
        let (arms, otherwise) = result?;
        Ok(StmtKind::Check {
            subject,
            arms,
            otherwise,
        })
    }

    fn check_arms(&mut self, check_span: Span) -> PResult<(Vec<WhenArm>, Option<Block>)> {
        let mut arms = Vec::new();
        let mut otherwise: Option<Block> = None;
        loop {
            match self.kind() {
                T::Keyword(K::When) => {
                    let when_span = self.advance().span;
                    if otherwise.is_some() {
                        self.report(
                            when_span,
                            "A `when` can't come after `otherwise`.",
                            Some("`otherwise` must be the last case in a `check`."),
                        );
                    }
                    let mut patterns = vec![self.pattern()?];
                    while *self.kind() == T::Comma {
                        self.advance();
                        patterns.push(self.pattern()?);
                    }
                    let body = self.block("when value")?;
                    arms.push(WhenArm { patterns, body });
                }
                T::Keyword(K::Otherwise) => {
                    let span = self.advance().span;
                    let body = self.block("otherwise")?;
                    if otherwise.is_some() {
                        self.report(span, "This `check` already has an `otherwise`.", None);
                    } else {
                        otherwise = Some(body);
                    }
                }
                T::RBrace => {
                    self.advance();
                    break;
                }
                T::Eof => {
                    return Err(self.error(
                        check_span,
                        "This `check` is never closed with `}`.",
                        None,
                    ));
                }
                _ => {
                    let found = self.describe_current();
                    self.report(
                        self.peek().span,
                        format!("Inside `check`, each case starts with `when` or `otherwise`, but found {found}."),
                        None,
                    );
                    // Skip to the next case or the end of the check.
                    while !matches!(
                        self.kind(),
                        T::Keyword(K::When | K::Otherwise) | T::RBrace | T::Eof
                    ) {
                        if *self.kind() == T::LBrace {
                            self.skip_balanced_block();
                        } else {
                            self.advance();
                        }
                    }
                }
            }
        }
        if arms.is_empty() {
            self.report(
                check_span,
                "This `check` has no `when` cases.",
                Some("add at least one `when value { … }`."),
            );
        }
        Ok((arms, otherwise))
    }

    fn pattern(&mut self) -> PResult<Pattern> {
        let low = self.expr()?;
        let high = if self.at_word("to") {
            self.advance();
            Some(self.expr()?)
        } else {
            None
        };
        Ok(Pattern { low, high })
    }

    fn repeat_stmt(&mut self) -> PResult<StmtKind> {
        self.advance();
        // `repeat at most 100 times until change < 0.0001 { … }`
        if self.at_word("at") && self.nth_is_word(1, "most") {
            let help = "write `repeat at most 100 times until change < 0.0001 { … }`.";
            self.advance();
            self.advance();
            let limit = self.expr()?;
            self.expect_word("times", Some(help))?;
            self.expect_word("until", Some(help))?;
            let condition = self.expr()?;
            let body = self.block("the condition of `repeat … until`")?;
            let otherwise = if self.at_kw(K::Otherwise) {
                self.advance();
                Some(self.block("otherwise")?)
            } else {
                None
            };
            return Ok(StmtKind::RepeatUntil {
                limit,
                condition,
                body,
                otherwise,
            });
        }
        let count = self.expr()?;
        self.expect_word("times", Some("write `repeat 12 times { … }`."))?;
        let body = self.block("repeat 12 times")?;
        Ok(StmtKind::Repeat { count, body })
    }

    fn for_stmt(&mut self) -> PResult<StmtKind> {
        self.advance();
        self.expect_kw(
            K::Each,
            Some("write `for each month from 1 to 12 { … }` or `for each payment in payments { … }`."),
        )?;
        let var = self.expect_name("the name of each value")?;
        if self.at_word("from") {
            self.advance();
            let from = self.expr()?;
            self.expect_word("to", Some("write `for each month from 1 to 12 { … }`."))?;
            let to = self.expr()?;
            let body = self.block("for each … from … to …")?;
            Ok(StmtKind::ForRange {
                var,
                from,
                to,
                body,
            })
        } else if self.at_word("in") {
            self.advance();
            let list = self.expr()?;
            // `at the same time`: the items may be worked on in parallel.
            let parallel = self.at_word("at")
                && self.nth_is_word(1, "the")
                && self.nth_is_word(2, "same")
                && self.nth_is_word(3, "time");
            if parallel {
                for _ in 0..4 {
                    self.advance();
                }
            }
            let body = self.block("for each … in …")?;
            Ok(StmtKind::ForIn {
                var,
                list,
                body,
                parallel,
            })
        } else {
            let found = self.describe_current();
            Err(self.error_here(
                format!("Doll expected `from` or `in` here, but found {found}."),
                Some("write `for each month from 1 to 12 { … }` or `for each payment in payments { … }`."),
            ))
        }
    }

    fn formula_stmt(
        &mut self,
        top_level: bool,
        realtime: bool,
        strategy: bool,
    ) -> PResult<StmtKind> {
        let keyword = self.advance().span;
        if !top_level {
            let what = if strategy { "strategy" } else { "formula" };
            self.report(
                keyword,
                format!("A {what} can't be defined inside a block."),
                Some(format!("move the {what} to the top level of the file.").as_str()),
            );
        }
        let name = self.expect_name("the formula's name")?;
        self.expect(
            T::LParen,
            "`(`",
            Some("write `formula name(input as kind) { … }`."),
        )?;
        let mut params = Vec::new();
        if *self.kind() != T::RParen {
            loop {
                let pname = self.expect_name("an input name")?;
                let ty = if self.at_kw(K::As) {
                    self.advance();
                    let ty = self.parse_type()?;
                    Some(self.with_decimals(ty)?)
                } else {
                    None
                };
                params.push(Param { name: pname, ty });
                if *self.kind() == T::Comma {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect(
            T::RParen,
            "`)` or `,`",
            Some("separate inputs with commas and close them with `)`."),
        )?;
        self.formula_depth += 1;
        let body = self.block("formula name(…)");
        self.formula_depth -= 1;
        Ok(StmtKind::Formula {
            name,
            params,
            body: body?,
            realtime,
            strategy,
        })
    }

    /// `buy quantity [at price];` or `sell quantity [at price];`
    fn order_stmt(&mut self) -> PResult<StmtKind> {
        let side = if self.at_word("buy") {
            Side::Buy
        } else {
            Side::Sell
        };
        self.advance();
        let quantity = self.expr()?;
        let price = if self.at_word("at") {
            self.advance();
            Some(self.expr()?)
        } else {
            None
        };
        self.expect_semicolon();
        Ok(StmtKind::Order {
            side,
            quantity,
            price,
        })
    }

    /// `chart line of a [named "…"], b against x titled "…" to "out.svg";`
    fn chart_stmt(&mut self) -> PResult<StmtKind> {
        let help =
            "write `chart line of prices against days titled \"Prices\" to \"prices.svg\";`.";
        self.advance();
        let style_name = self.expect_name("`line`, `bars` or `points`")?;
        let style = match ChartStyle::from_word(&style_name.text) {
            Some(s) => s,
            None => {
                self.report(
                    style_name.span,
                    format!(
                        "A chart is drawn as a `line`, `bars` or `points`, not `{}`.",
                        style_name.text
                    ),
                    Some(help),
                );
                ChartStyle::Line
            }
        };
        self.expect_kw(K::Of, Some(help))?;
        let mut series = Vec::new();
        loop {
            let values = self.expr()?;
            let label = if self.at_word("named") {
                self.advance();
                match self.kind().clone() {
                    T::Text(t) => {
                        self.advance();
                        t
                    }
                    _ => {
                        let found = self.describe_current();
                        return Err(self.error_here(
                            format!("`named` needs the series' name in quotes, but found {found}."),
                            Some("write `named \"Close\"`."),
                        ));
                    }
                }
            } else {
                self.src[values.span.start - self.base..values.span.end - self.base].to_string()
            };
            series.push(ChartSeries { values, label });
            if *self.kind() == T::Comma {
                self.advance();
            } else {
                break;
            }
        }
        let against = if self.at_word("against") {
            self.advance();
            Some(self.expr()?)
        } else {
            None
        };
        let title = if self.at_word("titled") {
            self.advance();
            Some(self.expr()?)
        } else {
            None
        };
        self.expect_word("to", Some(help))?;
        let path = self.primary()?;
        self.expect_semicolon();
        Ok(StmtKind::Chart(Box::new(ChartData {
            style,
            series,
            against,
            title,
            path,
            folder: String::new(),
        })))
    }

    /// `limit position to 100;`
    fn limit_stmt(&mut self) -> PResult<StmtKind> {
        let help =
            "write `limit position to 100;`, `limit order to 20;` or `limit loss to 5_000 USD;`.";
        self.advance();
        let what = self.expect_name("`position`, `order` or `loss`")?;
        if !LIMITS.contains(&what.text.as_str()) {
            self.report(
                what.span,
                format!(
                    "A strategy can limit its `position`, each `order` or its `loss`, but not `{}`.",
                    what.text
                ),
                Some(help),
            );
        }
        self.expect_word("to", Some(help))?;
        let value = self.expr()?;
        self.expect_semicolon();
        Ok(StmtKind::Limit { what, value })
    }

    fn answer_stmt(&mut self) -> PResult<StmtKind> {
        let span = self.advance().span;
        if self.formula_depth == 0 {
            self.report(
                span,
                "`answer` can only be used inside a formula.",
                Some("use `show` to display a value."),
            );
        }
        let value = self.expr()?;
        self.expect_semicolon();
        Ok(StmtKind::Answer(value))
    }

    fn show_stmt(&mut self) -> PResult<StmtKind> {
        self.advance();
        let mut items = vec![self.expr()?];
        while *self.kind() == T::Comma {
            self.advance();
            items.push(self.expr()?);
        }
        self.expect_semicolon();
        Ok(StmtKind::Show(items))
    }

    /// Whether `write` here starts a `write … to` statement rather than naming a value
    /// called `write`.
    fn write_follows(&self) -> bool {
        !matches!(
            self.nth_kind(1),
            T::Keyword(K::Is | K::Are | K::Starts | K::Becomes) | T::LParen | T::Dot | T::Semicolon
        )
    }

    /// `write sales to "out.csv" [sheet "…" | table "…"] [column "…"];`
    fn write_stmt(&mut self) -> PResult<StmtKind> {
        let help = "write `write sales to \"sales.csv\";`: the list, `to`, then the file.";
        self.advance();
        let value = self.expr()?;
        self.expect_word("to", Some(help))?;
        let path = self.primary()?;
        let mut data = WriteData {
            value,
            path,
            place: None,
            column: None,
            folder: String::new(),
            item_kind: std::sync::OnceLock::new(),
        };
        loop {
            if !matches!(self.nth_kind(1), T::Text(_)) {
                break;
            }
            let word = self.text(&self.peek().clone());
            let place = match word {
                "sheet" => Some(ReadPlace::Sheet),
                "table" => Some(ReadPlace::Table),
                "column" => None,
                "query" => {
                    return Err(self.error_here(
                        "`write` can't use a query: it writes a whole table.",
                        Some("write `table \"name\"` to say which table to fill."),
                    ));
                }
                _ => break,
            };
            let start = self.advance().span.start;
            let T::Text(name) = self.advance().kind else {
                unreachable!("checked above")
            };
            match place {
                Some(place) => {
                    if let Some((before, _)) = data.place {
                        return Err(self.error(
                            self.span_from(start),
                            format!(
                                "This already says `{}`, so it can't also say `{}`.",
                                before.word(),
                                place.word()
                            ),
                            Some("data goes to one sheet or one table"),
                        ));
                    }
                    data.place = Some((place, name));
                }
                None => {
                    if data.column.is_some() {
                        return Err(self.error(
                            self.span_from(start),
                            "The column is given twice.",
                            None,
                        ));
                    }
                    data.column = Some(name);
                }
            }
        }
        self.expect_semicolon();
        Ok(StmtKind::Write(Box::new(data)))
    }

    fn add_stmt(&mut self) -> PResult<StmtKind> {
        self.advance();
        let amount = self.expr()?;
        self.expect_word("to", Some("write `add 250 EUR to balance;`."))?;
        let target = self.expect_name("the name of the value to change")?;
        self.expect_semicolon();
        Ok(StmtKind::Add { amount, target })
    }

    fn subtract_stmt(&mut self) -> PResult<StmtKind> {
        self.advance();
        let amount = self.expr()?;
        self.expect_word("from", Some("write `subtract 20 EUR from balance;`."))?;
        let target = self.expect_name("the name of the value to change")?;
        self.expect_semicolon();
        Ok(StmtKind::Subtract { amount, target })
    }

    fn fail_stmt(&mut self) -> PResult<StmtKind> {
        let span = self.advance().span;
        if self.formula_depth == 0 {
            self.report(
                span,
                "`fail` can only be used inside a formula.",
                Some("a formula fails to say it can't give an answer; whoever uses it decides what happens next."),
            );
        }
        let reason = self.expr()?;
        self.expect_semicolon();
        Ok(StmtKind::Fail(reason))
    }

    fn use_stmt(&mut self, top_level: bool) -> PResult<StmtKind> {
        let keyword = self.advance().span;
        if !top_level {
            self.report(
                keyword,
                "`use` can only be written at the top level of a file.",
                Some("move it to the top of the file."),
            );
        }
        let help = "write `use \"loans.doll\";`, `use maths;` or `use sin, cos from maths;`.";
        // `use "file.doll" [as x];`
        if let T::Text(path) = self.kind().clone() {
            let span = self.advance().span;
            let alias = self.use_alias()?;
            self.expect_semicolon();
            return Ok(StmtKind::Use(Use {
                names: Vec::new(),
                source: UseSource::File { path, span },
                alias,
            }));
        }
        let first = self.expect_name("a file in quotes, a module or a name")?;
        // `use maths [as m];`
        if matches!(self.kind(), T::Semicolon | T::Eof)
            || (self.at_kw(K::As) && *self.nth_kind(2) != T::Name && !self.nth_is_word(2, "from"))
        {
            let alias = self.use_alias()?;
            self.expect_semicolon();
            return Ok(StmtKind::Use(Use {
                names: Vec::new(),
                source: UseSource::Module(first),
                alias,
            }));
        }
        // `use a [as b], c from "file.doll";`
        let mut names = Vec::new();
        let mut current = first;
        loop {
            let alias = self.use_alias()?;
            names.push((current, alias));
            if *self.kind() == T::Comma {
                self.advance();
                current = self.expect_name("a name")?;
            } else {
                break;
            }
        }
        self.expect_word("from", Some(help))?;
        let source = if let T::Text(path) = self.kind().clone() {
            let span = self.advance().span;
            UseSource::File { path, span }
        } else {
            UseSource::Module(self.expect_name("a file in quotes or a module")?)
        };
        self.expect_semicolon();
        Ok(StmtKind::Use(Use {
            names,
            source,
            alias: None,
        }))
    }

    fn use_alias(&mut self) -> PResult<Option<Name>> {
        if self.at_kw(K::As) {
            self.advance();
            Ok(Some(self.expect_name("a name after `as`")?))
        } else {
            Ok(None)
        }
    }

    fn test_stmt(&mut self, top_level: bool) -> PResult<StmtKind> {
        let keyword = self.advance().span;
        self.top_level_only(keyword, "test", top_level);
        let name = match self.kind().clone() {
            T::Text(name) => {
                self.advance();
                name
            }
            _ => {
                let found = self.describe_current();
                return Err(self.error_here(
                    format!("A test needs a name in quotes, but found {found}."),
                    Some("write `test \"payment matches the bank\" { expect …; }`."),
                ));
            }
        };
        self.test_depth += 1;
        let body = self.block("test \"name\"");
        self.test_depth -= 1;
        Ok(StmtKind::Test { name, body: body? })
    }

    fn expect_stmt(&mut self) -> PResult<StmtKind> {
        let span = self.advance().span;
        if self.test_depth == 0 {
            self.report(
                span,
                "`expect` can only be used inside a test.",
                Some("write `test \"name\" { expect …; }`."),
            );
        }
        let condition = self.expr()?;
        self.expect_semicolon();
        Ok(StmtKind::Expect(condition))
    }

    fn top_level_only(&mut self, keyword: Span, what: &str, top_level: bool) {
        if !top_level {
            self.report(
                keyword,
                format!("A {what} can't be defined inside a block."),
                Some(&format!("move the {what} to the top level of the file.")),
            );
        }
    }

    fn record_stmt(&mut self, top_level: bool) -> PResult<StmtKind> {
        let keyword = self.advance().span;
        self.top_level_only(keyword, "record", top_level);
        let name = self.expect_name("the record's name")?;
        let help = "write `record Account { id as text; balance as money; }`.";
        self.expect(T::LBrace, "`{`", Some(help))?;
        let mut fields = Vec::new();
        while *self.kind() != T::RBrace {
            if *self.kind() == T::Eof {
                return Err(self.error(keyword, "This `record` is never closed with `}`.", None));
            }
            let field = self.expect_name("a field name")?;
            self.expect_kw(K::As, Some("write each field as `name as kind;`."))?;
            let ty = self.parse_type()?;
            let ty = self.with_decimals(ty)?;
            self.expect_semicolon();
            fields.push(Field { name: field, ty });
        }
        self.advance();
        if fields.is_empty() {
            self.report(name.span, "A record needs at least one field.", Some(help));
        }
        Ok(StmtKind::Record { name, fields })
    }

    fn choice_stmt(&mut self, top_level: bool) -> PResult<StmtKind> {
        let keyword = self.advance().span;
        self.top_level_only(keyword, "choice", top_level);
        let name = self.expect_name("the choice's name")?;
        self.expect_kw(
            K::Is,
            Some("write `choice LoanStatus is active, closed, defaulted;`."),
        )?;
        let mut options = vec![self.expect_name("an option")?];
        while *self.kind() == T::Comma {
            self.advance();
            options.push(self.expect_name("an option")?);
        }
        self.expect_semicolon();
        Ok(StmtKind::Choice { name, options })
    }

    /// An optional `with N decimals`.
    fn decimals(&mut self) -> PResult<Option<u32>> {
        if !self.at_word("with") {
            return Ok(None);
        }
        self.advance();
        let help = "write `with 2 decimals`.";
        let t = self.peek().clone();
        let places = match &t.kind {
            T::Number(n) if !n.contains('.') => n.parse::<u32>().ok().filter(|p| *p <= 30),
            _ => {
                let found = self.describe_current();
                return Err(self.error_here(
                    format!("Doll expected a number of decimal places here, but found {found}."),
                    Some(help),
                ));
            }
        };
        let Some(places) = places else {
            return Err(self.error_here("A value can have at most 30 decimal places.", None));
        };
        self.advance();
        self.expect_word("decimals", Some(help))?;
        Ok(Some(places))
    }

    fn with_decimals(&mut self, mut ty: Type) -> PResult<Type> {
        if let Some(places) = self.decimals()? {
            ty.decimals = Some(places);
            ty.span = self.span_from(ty.span.start);
        }
        Ok(ty)
    }

    // ===== types =====

    fn parse_type(&mut self) -> PResult<Type> {
        let base = self.base_type()?;
        if self.at_kw(K::Or) && *self.nth_kind(1) == T::Keyword(K::Missing) {
            self.advance();
            self.advance();
            let start = base.span.start;
            return Ok(Type {
                kind: TypeKind::Maybe(Box::new(base)),
                decimals: None,
                span: self.span_from(start),
            });
        }
        Ok(base)
    }

    fn base_type(&mut self) -> PResult<Type> {
        let t = self.peek().clone();
        let start = t.span.start;
        let word = self.text(&t);
        let kind = match (&t.kind, word) {
            (T::Name, "decimal") => TypeKind::Decimal,
            (T::Name, "whole") => TypeKind::Whole,
            (T::Name, "approximate") => TypeKind::Approximate,
            (T::Name, "money") => TypeKind::Money,
            (T::Name, "percent") => TypeKind::Percent,
            (T::Name, "text") => TypeKind::Text,
            (T::Name, "yes_no") => TypeKind::YesNo,
            (T::Name, "date") => TypeKind::Date,
            (T::Name, "time") => TypeKind::Time,
            (T::Name, "random") => TypeKind::Random,
            (T::Name, "matrix") => {
                self.advance();
                let inner = if self.at_kw(K::Of) {
                    self.advance();
                    self.base_type()?
                } else {
                    Type {
                        kind: TypeKind::Decimal,
                        decimals: None,
                        span: t.span,
                    }
                };
                return Ok(Type {
                    kind: TypeKind::Matrix(Box::new(inner)),
                    decimals: None,
                    span: self.span_from(start),
                });
            }
            (T::Name, "lookup") => {
                let help =
                    "write `lookup from text to money`: the kind of the keys, then of the values.";
                self.advance();
                self.expect_word("from", Some(help))?;
                let key = self.base_type()?;
                self.expect_word("to", Some(help))?;
                let value = self.base_type()?;
                return Ok(Type {
                    kind: TypeKind::Lookup(Box::new(key), Box::new(value)),
                    decimals: None,
                    span: self.span_from(start),
                });
            }
            (T::Name, "list") => {
                self.advance();
                self.expect_kw(K::Of, Some("write `list of money`."))?;
                let inner = self.base_type()?;
                return Ok(Type {
                    kind: TypeKind::List(Box::new(inner)),
                    decimals: None,
                    span: self.span_from(start),
                });
            }
            (T::Keyword(K::Yes), _) => {
                return Err(self.error_here(
                    "That isn't a kind of value.",
                    Some("the kind for yes/no values is written `yes_no`."),
                ));
            }
            // A record or choice, perhaps from another file (`loans.Loan`); the type
            // checker makes sure it exists.
            (T::Name, name) => {
                if *self.nth_kind(1) == T::Dot && *self.nth_kind(2) == T::Name {
                    let qualified =
                        format!("{name}.{}", self.text(&self.tokens[self.pos + 2].clone()));
                    self.advance();
                    self.advance();
                    self.advance();
                    return Ok(Type {
                        kind: TypeKind::Named(qualified),
                        decimals: None,
                        span: self.span_from(start),
                    });
                }
                TypeKind::Named(name.to_string())
            }
            _ => {
                let found = self.describe_current();
                return Err(self.error_here(
                    format!("{found} isn't a kind of value."),
                    Some("the kinds are `decimal`, `whole`, `approximate`, `money`, `percent`, `text`, `yes_no`, `list of …` and the names of records and choices."),
                ));
            }
        };
        self.advance();
        Ok(Type {
            kind,
            decimals: None,
            span: t.span,
        })
    }

    // ===== expressions =====

    fn expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let result = self.or_expr();
        self.leave();
        result
    }

    fn binary(left: Expr, op: BinaryOp, right: Expr) -> Expr {
        let span = Span::new(left.span.start, right.span.end);
        Expr {
            kind: ExprKind::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            },
            span,
        }
    }

    fn or_expr(&mut self) -> PResult<Expr> {
        let mut left = self.and_expr()?;
        while self.at_kw(K::Or) {
            if self.per_item > 0 && matches!(self.nth_kind(1), T::Keyword(K::Else | K::Stop)) {
                break;
            }
            match self.nth_kind(1) {
                T::Keyword(K::Else) => {
                    self.advance();
                    self.advance();
                    let fallback = self.and_expr()?;
                    let span = Span::new(left.span.start, fallback.span.end);
                    left = Expr {
                        kind: ExprKind::OrElse {
                            value: Box::new(left),
                            fallback: Box::new(fallback),
                        },
                        span,
                    };
                    continue;
                }
                T::Keyword(K::Stop) => {
                    self.advance();
                    let end = self.advance().span.end;
                    let span = Span::new(left.span.start, end);
                    left = Expr {
                        kind: ExprKind::OrStop(Box::new(left)),
                        span,
                    };
                    continue;
                }
                _ => {}
            }
            self.advance();
            let right = self.and_expr()?;
            left = Self::binary(left, BinaryOp::Or, right);
        }
        Ok(left)
    }

    fn and_expr(&mut self) -> PResult<Expr> {
        let mut left = self.not_expr()?;
        while self.at_kw(K::And) {
            self.advance();
            let right = self.not_expr()?;
            left = Self::binary(left, BinaryOp::And, right);
        }
        Ok(left)
    }

    fn not_expr(&mut self) -> PResult<Expr> {
        if self.at_kw(K::Not) {
            let start = self.advance().span.start;
            self.enter()?;
            let operand = self.not_expr();
            self.leave();
            let operand = operand?;
            return Ok(Expr {
                span: Span::new(start, operand.span.end),
                kind: ExprKind::Unary {
                    op: UnaryOp::Not,
                    operand: Box::new(operand),
                },
            });
        }
        self.comparison()
    }

    fn comparison_op(&self) -> Option<BinaryOp> {
        Some(match self.kind() {
            T::EqualEqual => BinaryOp::Equal,
            T::NotEqual => BinaryOp::NotEqual,
            T::Less => BinaryOp::Less,
            T::Greater => BinaryOp::Greater,
            T::LessEqual => BinaryOp::LessEqual,
            T::GreaterEqual => BinaryOp::GreaterEqual,
            _ => return None,
        })
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let mut left = self.sum()?;
        // `30 days after invoice_date`
        if *self.kind() == T::Name
            && (self.nth_is_word(1, "after") || self.nth_is_word(1, "before"))
            && let Some(unit) = DateUnit::from_word(self.text(&self.peek().clone()))
        {
            self.advance();
            let later = self.at_word("after");
            self.advance();
            let date = self.sum()?;
            left = Expr {
                span: Span::new(left.span.start, date.span.end),
                kind: ExprKind::DateShift {
                    amount: Box::new(left),
                    unit,
                    later,
                    date: Box::new(date),
                },
            };
        }
        if self.at_kw(K::Is) {
            return self.is_missing(left);
        }
        let Some(op) = self.comparison_op() else {
            return Ok(left);
        };
        self.advance();
        let right = self.sum()?;
        if self.comparison_op().is_some() {
            return Err(self.error_here(
                "Comparisons can't be chained.",
                Some("write `a < b and b < c`."),
            ));
        }
        Ok(Self::binary(left, op, right))
    }

    /// `value is missing` or `value is not missing`. Any other `is` here is a mistake
    /// for `==`.
    fn is_missing(&mut self, value: Expr) -> PResult<Expr> {
        let negated = *self.nth_kind(1) == T::Keyword(K::Not);
        let missing_at = if negated { 2 } else { 1 };
        if *self.nth_kind(missing_at) != T::Keyword(K::Missing) {
            return Err(self.error_here(
                "`is` names a value; it doesn't compare.",
                Some("to compare, write `==`, such as `if total == 50 USD { … }`."),
            ));
        }
        for _ in 0..=missing_at {
            self.advance();
        }
        Ok(Expr {
            span: self.span_from(value.span.start),
            kind: ExprKind::IsMissing {
                value: Box::new(value),
                negated,
            },
        })
    }

    fn sum(&mut self) -> PResult<Expr> {
        let mut left = self.product()?;
        loop {
            let op = match self.kind() {
                T::Plus => BinaryOp::Add,
                T::Minus => BinaryOp::Subtract,
                _ => return Ok(left),
            };
            self.advance();
            let right = self.product()?;
            left = Self::binary(left, op, right);
        }
    }

    fn product(&mut self) -> PResult<Expr> {
        let mut left = self.unary()?;
        loop {
            let op = match self.kind() {
                T::Star => BinaryOp::Multiply,
                T::Slash => BinaryOp::Divide,
                _ => return Ok(left),
            };
            self.advance();
            let right = self.unary()?;
            left = Self::binary(left, op, right);
        }
    }

    fn unary(&mut self) -> PResult<Expr> {
        if *self.kind() == T::Minus {
            let start = self.advance().span.start;
            self.enter()?;
            let operand = self.unary();
            self.leave();
            let operand = operand?;
            return Ok(Expr {
                span: Span::new(start, operand.span.end),
                kind: ExprKind::Unary {
                    op: UnaryOp::Negate,
                    operand: Box::new(operand),
                },
            });
        }
        self.power()
    }

    fn power(&mut self) -> PResult<Expr> {
        let base = self.postfix()?;
        if *self.kind() == T::Caret {
            self.advance();
            // Right-associative, and the exponent may be negative: `2 ^ -1`.
            self.enter()?;
            let exponent = self.unary();
            self.leave();
            return Ok(Self::binary(base, BinaryOp::Power, exponent?));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            if self.at_kw(K::As) {
                self.advance();
                let ty = self.parse_type()?;
                e = Expr {
                    span: Span::new(e.span.start, ty.span.end),
                    kind: ExprKind::As {
                        value: Box::new(e),
                        ty,
                    },
                };
            } else if *self.kind() == T::Dot {
                self.advance();
                let field = self.expect_name("a field name after `.`")?;
                e = Expr {
                    span: Span::new(e.span.start, field.span.end),
                    kind: ExprKind::Field {
                        value: Box::new(e),
                        field,
                    },
                };
            } else if self.per_item == 0
                && let Some(next) = self.list_phrase(e.clone())?
            {
                e = next;
            } else {
                return Ok(e);
            }
        }
    }

    /// The operand of `total of`, `item … of` and other phrases on lists: a value, its
    /// fields, and the list phrases after it, as in `total of sales where amount > 0 USD`.
    fn list_operand(&mut self) -> PResult<Expr> {
        let saved = std::mem::take(&mut self.per_item);
        let result = self.list_operand_inner();
        self.per_item = saved;
        result
    }

    fn list_operand_inner(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            if *self.kind() == T::Dot {
                self.advance();
                let field = self.expect_name("a field name after `.`")?;
                e = Expr {
                    span: Span::new(e.span.start, field.span.end),
                    kind: ExprKind::Field {
                        value: Box::new(e),
                        field,
                    },
                };
            } else if let Some(next) = self.list_phrase(e.clone())? {
                e = next;
            } else {
                return Ok(e);
            }
        }
    }

    /// A calculation worked out for each item of a list phrase.
    fn per_item_expr(&mut self) -> PResult<Expr> {
        self.per_item += 1;
        let e = self.expr();
        self.per_item -= 1;
        e
    }

    /// `where …`, `sorted [by …]` or `grouped by …` after the list `list`, if one comes
    /// next.
    fn list_phrase(&mut self, list: Expr) -> PResult<Option<Expr>> {
        let start = list.span.start;
        let kind = if self.at_word("where") {
            self.advance();
            let condition = self.per_item_expr()?;
            ExprKind::Where {
                list: Box::new(list),
                condition: Box::new(condition),
            }
        } else if self.at_word("sorted") {
            self.advance();
            let mut keys = Vec::new();
            if self.at_word("by") {
                self.advance();
                loop {
                    let key = self.per_item_expr()?;
                    let descending = self.sort_direction();
                    keys.push(SortKey {
                        key: Some(Box::new(key)),
                        descending,
                    });
                    if self.at_word("then") {
                        self.advance();
                    } else {
                        break;
                    }
                }
            } else {
                let descending = self.sort_direction();
                keys.push(SortKey {
                    key: None,
                    descending,
                });
            }
            ExprKind::Sorted {
                list: Box::new(list),
                keys,
            }
        } else if self.at_word("keyed") {
            self.advance();
            self.expect_word(
                "by",
                Some("write `accounts keyed by id`: a lookup that finds each account by its id."),
            )?;
            let key = self.per_item_expr()?;
            ExprKind::Keyed {
                list: Box::new(list),
                key: Box::new(key),
            }
        } else if self.at_word("grouped") {
            self.advance();
            self.expect_word(
                "by",
                Some("write `sales grouped by region`: one group for each region."),
            )?;
            let key = self.per_item_expr()?;
            ExprKind::Grouped {
                list: Box::new(list),
                key: Box::new(key),
            }
        } else {
            return Ok(None);
        };
        Ok(Some(Expr {
            kind,
            span: self.span_from(start),
        }))
    }

    /// `descending` or `ascending` after a sort key; ascending if neither is written.
    fn sort_direction(&mut self) -> bool {
        if self.at_word("descending") {
            self.advance();
            true
        } else {
            if self.at_word("ascending") {
                self.advance();
            }
            false
        }
    }

    /// A calculation that ends at `in`, such as in `each … in`: there `or else` can't
    /// be mistaken for a fallback of the whole phrase.
    fn calculation_before_in(&mut self) -> PResult<Expr> {
        let saved = std::mem::take(&mut self.per_item);
        let e = self.expr();
        self.per_item = saved;
        e
    }

    /// `each amount * 2 in sales`, after `each`.
    fn each_phrase(&mut self) -> PResult<ExprKind> {
        let help = "write `each amount in sales`: the calculation, `in`, then the list.";
        let value = self.calculation_before_in()?;
        self.expect_word("in", Some(help))?;
        let list = self.list_operand()?;
        Ok(ExprKind::Each {
            value: Box::new(value),
            list: Box::new(list),
        })
    }

    /// The list of an aggregate such as `total of`: `total of sales`, or
    /// `total of amount in sales`, which works out `amount` for each item first.
    fn aggregate_operand(&mut self) -> PResult<Expr> {
        // A whole calculation, if `in` and a list follow it: `total of price * quantity
        // in orders`. Otherwise just the list, so `total of a + b` is `(total of a) + b`.
        let saved = (self.pos, self.diagnostics.len());
        let first = match self.calculation_before_in() {
            Ok(e) if self.at_word("in") => e,
            _ => {
                self.pos = saved.0;
                self.diagnostics.truncate(saved.1);
                return self.list_operand();
            }
        };
        self.advance();
        let list = self.list_operand()?;
        Ok(Expr {
            span: Span::new(first.span.start, list.span.end),
            kind: ExprKind::Each {
                value: Box::new(first),
                list: Box::new(list),
            },
        })
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.peek().clone();
        let start = t.span.start;
        let kind = match &t.kind {
            T::Number(n) => {
                self.advance();
                if *self.kind() == T::Currency {
                    let cur = self.advance();
                    ExprKind::Money {
                        amount: n.clone(),
                        currency: self.text(&cur).to_string(),
                    }
                } else {
                    ExprKind::Number(n.clone())
                }
            }
            T::Percent(p) => {
                self.advance();
                ExprKind::Percent(p.clone())
            }
            T::Text(s) => {
                self.advance();
                ExprKind::Text(s.clone())
            }
            T::Keyword(K::Yes) => {
                self.advance();
                ExprKind::YesNo(true)
            }
            T::Keyword(K::No) => {
                self.advance();
                ExprKind::YesNo(false)
            }
            T::LParen => {
                self.advance();
                let saved = std::mem::take(&mut self.per_item);
                let inner = self.expr();
                self.per_item = saved;
                let inner = inner?;
                if *self.kind() != T::RParen {
                    let found = self.describe_current();
                    return Err(self.error(
                        t.span,
                        format!("This `(` isn't closed: Doll found {found} where `)` should be."),
                        Some("add the missing `)`."),
                    ));
                }
                self.advance();
                // Keep the inner expression, but let its span cover the brackets.
                return Ok(Expr {
                    kind: inner.kind,
                    span: self.span_from(start),
                });
            }
            T::Keyword(K::Each) => {
                self.advance();
                self.each_phrase()?
            }
            T::Keyword(K::Round) => self.round_phrase()?,
            T::Keyword(K::Convert) => self.convert_phrase()?,
            T::Keyword(K::Split) => self.split_phrase()?,
            T::Keyword(K::Missing) => {
                self.advance();
                ExprKind::Missing
            }
            T::Date => {
                self.advance();
                let date = self.date_literal(&t)?;
                if *self.kind() == T::Time {
                    self.time_literal(date)?
                } else {
                    date
                }
            }
            T::Keyword(K::Is) if self.nth_is_word(1, "business") && self.nth_is_word(2, "day") => {
                self.advance();
                self.advance();
                self.advance();
                let date = self.primary()?;
                ExprKind::BusinessDay(Box::new(date))
            }
            T::Currency => {
                let code = self.text(&t);
                let help = format!("put an amount before it, such as `10 {code}`.");
                return Err(self.error(
                    t.span,
                    format!("`{code}` is a currency code on its own."),
                    Some(&help),
                ));
            }
            T::Name => self.name_primary(&t)?,
            T::Semicolon => {
                return Err(self.error_here(
                    "Something is missing before this `;`.",
                    Some("a value or calculation is needed here."),
                ));
            }
            _ => {
                let found = self.describe_current();
                return Err(self.error_here(
                    format!("Doll expected a value here, but found {found}."),
                    None,
                ));
            }
        };
        Ok(Expr {
            kind,
            span: self.span_from(start),
        })
    }

    /// The time of day and zone after a date: `14:30:05 UTC`, `09:30 in "Europe/London"`.
    fn time_literal(&mut self, date: ExprKind) -> PResult<ExprKind> {
        let ExprKind::Date { year, month, day } = date else {
            unreachable!("called after a date")
        };
        let t = self.advance();
        let text = self.text(&t);
        let part = |r: std::ops::Range<usize>| text.get(r).and_then(|s| s.parse::<u64>().ok());
        let (hour, minute) = (part(0..2).unwrap_or(99), part(3..5).unwrap_or(99));
        let second = if text.len() >= 8 {
            part(6..8).unwrap_or(99)
        } else {
            0
        };
        let fraction = text.get(9..).unwrap_or("");
        if hour > 23 || minute > 59 || second > 59 {
            return Err(self.error(
                t.span,
                format!("{text} isn't a time of day."),
                Some("times run from 00:00 to 23:59:59.999999999."),
            ));
        }
        let frac_nanos = if fraction.is_empty() {
            0
        } else {
            format!("{fraction:0<9}").parse::<u64>().unwrap_or(0)
        };
        let nanos = ((hour * 60 + minute) * 60 + second) * 1_000_000_000 + frac_nanos;
        let zone = if *self.kind() == T::Currency && self.text(&self.peek().clone()) == "UTC" {
            self.advance();
            None
        } else if self.at_word("in") && matches!(self.nth_kind(1), T::Text(_)) {
            self.advance();
            let T::Text(z) = self.advance().kind else {
                unreachable!("checked above")
            };
            Some(z)
        } else {
            return Err(self.error_here(
                "Say which time zone this time is in.",
                Some(
                    "write `UTC` or the zone, such as `2026-12-13 09:30 in \"America/New_York\"`.",
                ),
            ));
        };
        Ok(ExprKind::Time {
            year,
            month,
            day,
            nanos,
            zone,
        })
    }

    fn date_literal(&mut self, t: &Token) -> PResult<ExprKind> {
        let text = self.text(t);
        let year: i32 = text[0..4].parse().unwrap_or(0);
        let month: u32 = text[5..7].parse().unwrap_or(0);
        let day: u32 = text[8..10].parse().unwrap_or(0);
        if !(1..=12).contains(&month) {
            return Err(self.error(
                t.span,
                format!("{text} isn't a real date: there is no month {month}."),
                Some("dates are written year-month-day, such as `2026-12-03`."),
            ));
        }
        let days = days_in_month(year, month);
        if day == 0 || day > days {
            const MONTHS: [&str; 12] = [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ];
            return Err(self.error(
                t.span,
                format!(
                    "{text} isn't a real date: {} {year} has {days} days.",
                    MONTHS[month as usize - 1]
                ),
                None,
            ));
        }
        if year == 0 {
            return Err(self.error(t.span, "Years start at 0001.", None));
        }
        Ok(ExprKind::Date { year, month, day })
    }

    /// A primary expression that starts with a name: a plain name, a call, or a phrase
    /// such as `total of sales` or `item 2 of payments`.
    fn name_primary(&mut self, t: &Token) -> PResult<ExprKind> {
        let word = self.text(t);
        // `read from "sales.csv" as Sale`
        if word == "read" && self.nth_is_word(1, "from") {
            self.advance();
            self.advance();
            return self.read_phrase();
        }
        if let Some(kind) = self.maths_phrase(word)? {
            return Ok(kind);
        }
        if let Some(kind) = self.lookup_phrase(word)? {
            return Ok(kind);
        }
        // `backtest crossover over bars for es starting with 100_000 USD`
        if word == "backtest" && *self.nth_kind(1) == T::Name && self.nth_is_word(2, "over") {
            let help =
                "write `backtest strategy over bars for instrument starting with 100_000 USD`.";
            self.advance();
            let strategy = self.expect_name("the strategy's name")?;
            self.advance();
            let bars = self.expr()?;
            self.expect(T::Keyword(K::For), "`for`", Some(help))?;
            let instrument = self.expr()?;
            self.expect_word("starting", Some(help))?;
            self.expect_word("with", Some(help))?;
            let cash = self.expr()?;
            return Ok(ExprKind::Backtest {
                strategy,
                bars: Box::new(bars),
                instrument: Box::new(instrument),
                cash: Box::new(cash),
            });
        }

        // `standard deviation of sales`
        if word == "standard"
            && self.nth_is_word(1, "deviation")
            && *self.nth_kind(2) == T::Keyword(K::Of)
        {
            self.advance();
            self.advance();
            self.advance();
            let list = self.aggregate_operand()?;
            return Ok(ExprKind::Aggregate {
                kind: Aggregate::StandardDeviation,
                list: Box::new(list),
            });
        }
        // `seconds between a and b`
        if word == "seconds" && self.nth_is_word(1, "between") {
            self.advance();
            self.advance();
            let from = self.sum()?;
            self.expect_kw(K::And, Some("write `seconds between start and end`."))?;
            let to = self.sum()?;
            return Ok(ExprKind::SecondsBetween {
                from: Box::new(from),
                to: Box::new(to),
            });
        }
        // `days between a and b`
        if word == "days" && self.nth_is_word(1, "between") {
            self.advance();
            self.advance();
            let from = self.sum()?;
            self.expect_kw(K::And, Some("write `days between start and end`."))?;
            let to = self.sum()?;
            return Ok(ExprKind::DaysBetween {
                from: Box::new(from),
                to: Box::new(to),
            });
        }
        // `random with seed 42`
        if word == "random" && self.nth_is_word(1, "with") && self.nth_is_word(2, "seed") {
            self.advance();
            self.advance();
            self.advance();
            let seed = self.primary()?;
            return Ok(ExprKind::NewRandom(Box::new(seed)));
        }
        // `next normal from rng`
        if word == "next"
            && (self.nth_is_word(1, "normal") || self.nth_is_word(1, "uniform"))
            && self.nth_is_word(2, "from")
        {
            self.advance();
            let distribution = if self.at_word("normal") {
                Distribution::Normal
            } else {
                Distribution::Uniform
            };
            self.advance();
            self.advance();
            let generator = self.expect_name("the name of a random generator")?;
            return Ok(ExprKind::NextRandom {
                distribution,
                generator,
            });
        }

        if *self.nth_kind(1) == T::Keyword(K::Of) {
            if let Some(kind) = Aggregate::from_word(word) {
                self.advance();
                self.advance();
                let list = self.aggregate_operand()?;
                return Ok(ExprKind::Aggregate {
                    kind,
                    list: Box::new(list),
                });
            }
            if word == "value" {
                self.advance();
                self.advance();
                let inner = self.primary()?;
                return Ok(ExprKind::ValueOf(Box::new(inner)));
            }
            if word == "text" {
                self.advance();
                self.advance();
                let inner = self.list_operand()?;
                return Ok(ExprKind::TextOf(Box::new(inner)));
            }
            let part = match word {
                "year" => Some(DatePart::Year),
                "month" => Some(DatePart::Month),
                "day" => Some(DatePart::Day),
                _ => None,
            };
            if let Some(part) = part
                && self.item_index == 0
            {
                self.advance();
                self.advance();
                let date = self.primary()?;
                return Ok(ExprKind::DatePart {
                    part,
                    date: Box::new(date),
                });
            }
            if word != "item" && self.item_index == 0 {
                let help = "the phrases include `keys of`, `values of`, `total of`, `average of`, `largest of`, `smallest of`, `count of`, `median of`, `first of`, `last of`, `item … of`, `value of`, `text of`, `year of` and `transpose of`.";
                return Err(self.error(
                    t.span,
                    format!("`{word} of …` isn't something Doll knows."),
                    Some(help),
                ));
            }
        }

        if word == "item" && matches!(self.nth_kind(1), T::Number(_) | T::Name | T::LParen) {
            self.advance();
            self.item_index += 1;
            let index = self.sum();
            self.item_index -= 1;
            let index = index?;
            // `item r, c of m`: a second index, if `of` follows it.
            if *self.kind() == T::Comma {
                let saved = (self.pos, self.diagnostics.len());
                self.advance();
                self.item_index += 1;
                let column = self.sum();
                self.item_index -= 1;
                match column {
                    Ok(column) if self.at_kw(K::Of) => {
                        self.advance();
                        let m = self.primary()?;
                        return Ok(ExprKind::MatrixOp {
                            op: MatrixOp::Element,
                            args: vec![index, column, m],
                        });
                    }
                    _ => {
                        self.pos = saved.0;
                        self.diagnostics.truncate(saved.1);
                    }
                }
            }
            self.expect_kw(K::Of, Some("write `item 1 of payments`."))?;
            let list = self.list_operand()?;
            return Ok(ExprKind::Item {
                index: Box::new(index),
                list: Box::new(list),
            });
        }

        // `loans.monthly_payment(…)` and `loans.Loan with …`: a name from a module used
        // with `as`.
        let qualified = *self.nth_kind(1) == T::Dot
            && *self.nth_kind(2) == T::Name
            && (*self.nth_kind(3) == T::LParen
                || (self.nth_is_word(3, "with") && *self.nth_kind(4) == T::Name));
        let name = if qualified {
            let member = self.tokens[self.pos + 2].clone();
            let text = format!("{word}.{}", self.text(&member));
            self.advance();
            self.advance();
            self.advance();
            Name {
                text,
                span: Span::new(t.span.start, member.span.end),
            }
        } else {
            self.advance();
            Name {
                text: word.to_string(),
                span: t.span,
            }
        };

        if *self.kind() == T::LParen {
            self.advance();
            let mut args = Vec::new();
            if *self.kind() != T::RParen {
                loop {
                    let saved = std::mem::take(&mut self.per_item);
                    let arg = self.expr();
                    self.per_item = saved;
                    args.push(arg?);
                    if *self.kind() == T::Comma {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            self.expect(
                T::RParen,
                "`)` or `,`",
                Some("separate inputs with commas and close them with `)`."),
            )?;
            return Ok(ExprKind::Call { callee: name, args });
        }

        // `Account with id "A-1", balance 10 USD`: `with` followed by a field name.
        if self.no_record == 0 && self.at_word("with") && *self.nth_kind(1) == T::Name {
            self.advance();
            let mut fields = Vec::new();
            loop {
                let field = self.expect_name("a field name")?;
                let value = self.or_expr()?;
                fields.push((field, value));
                // A comma continues the record only if a field name and its value follow.
                if *self.kind() == T::Comma
                    && *self.nth_kind(1) == T::Name
                    && starts_value(self.nth_kind(2))
                {
                    self.advance();
                } else {
                    break;
                }
            }
            return Ok(ExprKind::Construct {
                record: name,
                fields,
            });
        }

        Ok(ExprKind::Name(name.text))
    }

    /// `lookup { "EUR" to 1.08; … }`, `lookup key in table`, `keys of table` and
    /// `values of table`, when `word` starts one of them.
    fn lookup_phrase(&mut self, word: &str) -> PResult<Option<ExprKind>> {
        if (word == "keys" || word == "values") && *self.nth_kind(1) == T::Keyword(K::Of) {
            let part = if word == "keys" {
                LookupPart::Keys
            } else {
                LookupPart::Values
            };
            self.advance();
            self.advance();
            let table = self.list_operand()?;
            return Ok(Some(ExprKind::LookupPart {
                part,
                table: Box::new(table),
            }));
        }
        if word != "lookup" {
            return Ok(None);
        }
        if *self.nth_kind(1) == T::LBrace {
            let help = "inside `lookup { }`, write each key, `to`, its value and `;`, such as `lookup { \"EUR\" to 1.08; }`.";
            let open = self.advance().span;
            self.advance();
            let mut entries = Vec::new();
            while *self.kind() != T::RBrace {
                if *self.kind() == T::Eof {
                    return Err(self.error(open, "This `lookup {` is never closed.", None));
                }
                let key = self.expr()?;
                self.expect_word("to", Some(help))?;
                let value = self.expr()?;
                self.expect(T::Semicolon, "`;` after the value", Some(help))?;
                entries.push((key, value));
            }
            self.advance();
            if entries.is_empty() {
                return Err(self.error(
                    open,
                    "A lookup needs at least one key and value.",
                    Some("Doll works out the kinds of the keys and values from them."),
                ));
            }
            return Ok(Some(ExprKind::Lookup(entries)));
        }
        // `lookup "EUR" in rates`. A bracket straight after would be a call of a formula
        // named `lookup`, and `-` its subtraction.
        // Nor do the words that may follow a value named `lookup`.
        const AFTER_VALUE: &[&str] = &[
            "where",
            "sorted",
            "grouped",
            "keyed",
            "then",
            "descending",
            "ascending",
            "to",
            "in",
            "times",
            "decimals",
            "at",
            "by",
            "into",
            "with",
            "until",
        ];
        let after_value = AFTER_VALUE.iter().any(|w| self.nth_is_word(1, w));
        if starts_value(self.nth_kind(1))
            && !matches!(self.nth_kind(1), T::LParen | T::Minus)
            && !after_value
        {
            let help = "write `lookup \"EUR\" in rates`: the key, `in`, then the lookup.";
            self.advance();
            let key = self.sum()?;
            self.expect_word("in", Some(help))?;
            let table = self.list_operand()?;
            return Ok(Some(ExprKind::LookupKey {
                key: Box::new(key),
                table: Box::new(table),
            }));
        }
        Ok(None)
    }

    /// Parses an operand of a phrase where `name with …` doesn't make a record.
    /// The rest of `read from PATH as KIND …`, after `from`.
    fn read_phrase(&mut self) -> PResult<ExprKind> {
        let help = "write `read from \"sales.csv\" as Sale`, where `Sale` is a record with a field for each column.";
        let path = self.primary()?;
        self.expect_kw(K::As, Some(help))?;
        let ty = self.parse_type()?;
        let mut data = ReadData {
            path,
            ty,
            currency: None,
            place: None,
            column: None,
            folder: String::new(),
        };
        loop {
            let text_next = matches!(self.nth_kind(1), T::Text(_));
            if self.at_word("in") && *self.nth_kind(1) == T::Currency {
                let start = self.advance().span.start;
                let code = self.advance();
                if data.currency.is_some() {
                    return Err(self.error(
                        self.span_from(start),
                        "The currency is given twice.",
                        None,
                    ));
                }
                data.currency = Some(self.text(&code).to_string());
                continue;
            }
            let place = match self.peek().kind {
                T::Name if text_next => match self.text(&self.peek().clone()) {
                    "sheet" => Some(ReadPlace::Sheet),
                    "table" => Some(ReadPlace::Table),
                    "query" => Some(ReadPlace::Query),
                    _ => None,
                },
                _ => None,
            };
            if let Some(place) = place {
                let start = self.advance().span.start;
                let T::Text(name) = self.advance().kind else {
                    unreachable!("checked above")
                };
                if let Some((before, _)) = data.place {
                    return Err(self.error(
                        self.span_from(start),
                        format!(
                            "This already says `{}`, so it can't also say `{}`.",
                            before.word(),
                            place.word()
                        ),
                        Some("data comes from one sheet, one table or one query"),
                    ));
                }
                data.place = Some((place, name));
                continue;
            }
            if self.at_word("column") && text_next {
                let start = self.advance().span.start;
                let T::Text(name) = self.advance().kind else {
                    unreachable!("checked above")
                };
                if data.column.is_some() {
                    return Err(self.error(
                        self.span_from(start),
                        "The column is given twice.",
                        None,
                    ));
                }
                data.column = Some(name);
                continue;
            }
            break;
        }
        Ok(ExprKind::Read(Box::new(data)))
    }

    fn phrase_operand(&mut self) -> PResult<Expr> {
        self.no_record += 1;
        let e = self.sum();
        self.no_record -= 1;
        e
    }

    /// `by x`
    fn by_name(&mut self, help: &str) -> PResult<Name> {
        self.expect_word("by", Some(help))?;
        self.expect_name("the name of the variable after `by`")
    }

    fn bound(&mut self) -> PResult<Bound> {
        if self.at_word("infinity") {
            self.advance();
            return Ok(Bound::Infinity);
        }
        if *self.kind() == T::Minus && self.nth_is_word(1, "infinity") {
            self.advance();
            self.advance();
            return Ok(Bound::MinusInfinity);
        }
        Ok(Bound::Value(Box::new(self.sum()?)))
    }

    /// The phrases of calculus, solving, matrices and signals. `None` if `word` doesn't
    /// start one here.
    fn maths_phrase(&mut self, word: &str) -> PResult<Option<ExprKind>> {
        let of_next = *self.nth_kind(1) == T::Keyword(K::Of);
        let value_next = starts_value(self.nth_kind(1));
        let one = |op: MatrixOp, args: Vec<Expr>| Ok(Some(ExprKind::MatrixOp { op, args }));

        // derivative of E by x at v; second derivative of …
        let second = word == "second"
            && self.nth_is_word(1, "derivative")
            && *self.nth_kind(2) == T::Keyword(K::Of);
        if (word == "derivative" && of_next) || second {
            let help = "write `derivative of x ^ 2 by x at 3`.";
            if second {
                self.advance();
            }
            self.advance();
            self.advance();
            let expr = self.sum()?;
            let var = self.by_name(help)?;
            self.expect_word("at", Some(help))?;
            let at = self.sum()?;
            return Ok(Some(ExprKind::Derivative {
                second,
                expr: Box::new(expr),
                var,
                at: Box::new(at),
            }));
        }
        if word == "gradient" && of_next {
            let help = "write `gradient of f(a, b) by a, b at 1, 2`.";
            self.advance();
            self.advance();
            let expr = self.sum()?;
            self.expect_word("by", Some(help))?;
            let mut vars = vec![self.expect_name("a variable")?];
            while *self.kind() == T::Comma {
                self.advance();
                vars.push(self.expect_name("a variable")?);
            }
            self.expect_word("at", Some(help))?;
            let mut at = vec![self.sum()?];
            while *self.kind() == T::Comma {
                self.advance();
                at.push(self.sum()?);
            }
            return Ok(Some(ExprKind::Gradient {
                expr: Box::new(expr),
                vars,
                at,
            }));
        }
        if word == "integral" && of_next {
            let help = "write `integral of x ^ 2 by x from 0 to 3`.";
            self.advance();
            self.advance();
            let expr = self.sum()?;
            let var = self.by_name(help)?;
            self.expect_word("from", Some(help))?;
            let from = self.bound()?;
            self.expect_word("to", Some(help))?;
            let to = self.bound()?;
            let tolerance = if self.at_word("with") && self.nth_is_word(1, "tolerance") {
                self.advance();
                self.advance();
                Some(Box::new(self.primary()?))
            } else {
                None
            };
            return Ok(Some(ExprKind::Integral {
                expr: Box::new(expr),
                var,
                from,
                to,
                tolerance,
            }));
        }
        if word == "solve" && value_next {
            let help =
                "write `solve x ^ 2 == 2 by x between 0 and 2`, or `solve m with v` for a matrix.";
            self.advance();
            let left = self.phrase_operand()?;
            if self.at_word("with") {
                self.advance();
                let v = self.sum()?;
                return one(MatrixOp::LinearSolve, vec![left, v]);
            }
            self.expect(T::EqualEqual, "`==`", Some(help))?;
            let right = self.sum()?;
            let var = self.by_name(help)?;
            let search = if self.at_word("between") {
                self.advance();
                let low = self.sum()?;
                self.expect_kw(K::And, Some(help))?;
                let high = self.sum()?;
                Search::Between(Box::new(low), Box::new(high))
            } else if self.at_word("starting") {
                self.advance();
                self.expect_word("at", Some(help))?;
                Search::StartingAt(Box::new(self.sum()?))
            } else {
                let found = self.describe_current();
                return Err(self.error_here(
                    format!("Doll expected `between` or `starting at` here, but found {found}."),
                    Some(help),
                ));
            };
            return Ok(Some(ExprKind::Solve {
                left: Box::new(left),
                right: Box::new(right),
                var,
                search,
            }));
        }
        if matches!(word, "minimise" | "maximise" | "minimize" | "maximize") && value_next {
            let maximise = word.starts_with("max");
            let help = "write `minimise (x - 1) ^ 2 by x between 0 and 3`.";
            self.advance();
            let expr = self.sum()?;
            let var = self.by_name(help)?;
            self.expect_word("between", Some(help))?;
            let low = self.sum()?;
            self.expect_kw(K::And, Some(help))?;
            let high = self.sum()?;
            return Ok(Some(ExprKind::Optimise {
                maximise,
                expr: Box::new(expr),
                var,
                low: Box::new(low),
                high: Box::new(high),
            }));
        }

        // matrix { 2, 1; 1, 3; }
        if word == "matrix" && *self.nth_kind(1) == T::LBrace {
            let open = self.advance().span;
            self.advance();
            let mut rows = Vec::new();
            while *self.kind() != T::RBrace {
                if *self.kind() == T::Eof {
                    return Err(self.error(open, "This `matrix {` is never closed.", None));
                }
                let mut row = vec![self.expr()?];
                while *self.kind() == T::Comma {
                    self.advance();
                    row.push(self.expr()?);
                }
                self.expect(
                    T::Semicolon,
                    "`;` at the end of the row",
                    Some("inside `matrix { }`, separate items with `,` and end each row with `;`."),
                )?;
                rows.push(row);
            }
            self.advance();
            if rows.is_empty() {
                return Err(self.error(open, "A matrix needs at least one row.", None));
            }
            return Ok(Some(ExprKind::Matrix(rows)));
        }
        // matrix from rows r1, r2
        if word == "matrix" && self.nth_is_word(1, "from") && self.nth_is_word(2, "rows") {
            self.advance();
            self.advance();
            self.advance();
            let mut rows = vec![self.sum()?];
            while *self.kind() == T::Comma {
                self.advance();
                rows.push(self.sum()?);
            }
            return one(MatrixOp::FromRows, rows);
        }
        if word == "identity" && value_next {
            self.advance();
            let n = self.primary()?;
            return one(MatrixOp::Identity, vec![n]);
        }
        if word == "zeros" && value_next {
            let help = "write `zeros 2 by 3`.";
            self.advance();
            let r = self.primary()?;
            self.expect_word("by", Some(help))?;
            let c = self.primary()?;
            return one(MatrixOp::Zeros, vec![r, c]);
        }
        if of_next && self.item_index == 0 {
            let op = match word {
                "rows" => Some(MatrixOp::Rows),
                "columns" => Some(MatrixOp::Columns),
                "transpose" => Some(MatrixOp::Transpose),
                "determinant" => Some(MatrixOp::Determinant),
                "inverse" => Some(MatrixOp::Inverse),
                "norm" => Some(MatrixOp::Norm),
                _ => None,
            };
            if let Some(op) = op {
                self.advance();
                self.advance();
                let m = self.primary()?;
                return one(op, vec![m]);
            }
            let pair = match word {
                "dot" => Some(MatrixOp::Dot),
                "cross" => Some(MatrixOp::Cross),
                _ => None,
            };
            if let Some(op) = pair {
                self.advance();
                self.advance();
                let a = self.sum()?;
                self.expect_kw(K::And, Some("write `dot of u and v`."))?;
                let b = self.sum()?;
                return one(op, vec![a, b]);
            }
            if word == "difference" {
                self.advance();
                self.advance();
                let x = self.primary()?;
                return Ok(Some(ExprKind::Signal {
                    op: SignalOp::Difference,
                    args: vec![x],
                }));
            }
        }
        // elementwise product of a and b
        if word == "elementwise"
            && (self.nth_is_word(1, "product") || self.nth_is_word(1, "quotient"))
            && *self.nth_kind(2) == T::Keyword(K::Of)
        {
            let op = if self.nth_is_word(1, "product") {
                MatrixOp::ElementwiseProduct
            } else {
                MatrixOp::ElementwiseQuotient
            };
            self.advance();
            self.advance();
            self.advance();
            let a = self.sum()?;
            self.expect_kw(K::And, Some("write `elementwise product of a and b`."))?;
            let b = self.sum()?;
            return one(op, vec![a, b]);
        }
        // covariance matrix of m
        if (word == "covariance" || word == "correlation")
            && self.nth_is_word(1, "matrix")
            && *self.nth_kind(2) == T::Keyword(K::Of)
        {
            let op = if word == "covariance" {
                MatrixOp::CovarianceMatrix
            } else {
                MatrixOp::CorrelationMatrix
            };
            self.advance();
            self.advance();
            self.advance();
            let m = self.primary()?;
            return one(op, vec![m]);
        }
        // row 2 of m, column 1 of m
        if (word == "row" || word == "column")
            && matches!(self.nth_kind(1), T::Number(_) | T::Name | T::LParen)
            && self.of_follows_index()
        {
            let op = if word == "row" {
                MatrixOp::Row
            } else {
                MatrixOp::Column
            };
            self.advance();
            self.item_index += 1;
            let i = self.sum();
            self.item_index -= 1;
            let i = i?;
            self.expect_kw(K::Of, None)?;
            let m = self.primary()?;
            return one(op, vec![i, m]);
        }

        // signal phrases
        let signal = |op: SignalOp, args: Vec<Expr>| Ok(Some(ExprKind::Signal { op, args }));
        if (word == "convolve" || word == "correlate") && value_next {
            let help = "write `convolve prices with weights`.";
            self.advance();
            let a = self.phrase_operand()?;
            self.expect_word("with", Some(help))?;
            let b = self.phrase_operand()?;
            if word == "convolve" && self.at_word("keeping") && self.nth_is_word(1, "size") {
                self.advance();
                self.advance();
                return signal(SignalOp::ConvolveSame, vec![a, b]);
            }
            let op = if word == "convolve" {
                SignalOp::Convolve
            } else {
                SignalOp::Correlate
            };
            return signal(op, vec![a, b]);
        }
        if (word == "moving" || word == "exponential")
            && self.nth_is_word(1, "average")
            && *self.nth_kind(2) == T::Keyword(K::Of)
        {
            self.advance();
            self.advance();
            self.advance();
            let x = self.phrase_operand()?;
            if word == "moving" {
                self.expect_word("over", Some("write `moving average of prices over 20`."))?;
                let n = self.primary()?;
                return signal(SignalOp::MovingAverage, vec![x, n]);
            }
            let help = "write `exponential average of prices with weight 10%`.";
            self.expect_word("with", Some(help))?;
            self.expect_word("weight", Some(help))?;
            let w = self.primary()?;
            return signal(SignalOp::ExponentialAverage, vec![x, w]);
        }
        if word == "cumulative"
            && self.nth_is_word(1, "total")
            && *self.nth_kind(2) == T::Keyword(K::Of)
        {
            self.advance();
            self.advance();
            self.advance();
            let x = self.primary()?;
            return signal(SignalOp::CumulativeTotal, vec![x]);
        }
        if word == "lag" && value_next && self.lag_follows() {
            self.advance();
            let x = self.phrase_operand()?;
            self.expect_word("by", Some("write `lag prices by 1`."))?;
            let n = self.primary()?;
            return signal(SignalOp::Lag, vec![x, n]);
        }
        Ok(None)
    }

    /// Whether `of` comes after the index that starts at the next token, as in
    /// `row 2 of m` (and not `row * 2`).
    fn of_follows_index(&self) -> bool {
        let mut depth = 0usize;
        for t in &self.tokens[self.pos + 1..] {
            match &t.kind {
                T::LParen => depth += 1,
                T::RParen => depth = depth.saturating_sub(1),
                T::Keyword(K::Of) if depth == 0 => return true,
                T::Semicolon | T::LBrace | T::RBrace | T::Comma | T::Eof => return false,
                _ => {}
            }
        }
        false
    }

    /// Whether `by` follows the next value, as in `lag prices by 1`.
    fn lag_follows(&self) -> bool {
        let mut depth = 0usize;
        for t in &self.tokens[self.pos + 1..] {
            match &t.kind {
                T::LParen => depth += 1,
                T::RParen => depth = depth.saturating_sub(1),
                T::Name if depth == 0 && self.text(t) == "by" => return true,
                T::Semicolon | T::LBrace | T::RBrace | T::Comma | T::Eof => return false,
                _ => {}
            }
        }
        false
    }

    fn round_phrase(&mut self) -> PResult<ExprKind> {
        self.advance();
        let mode = if self.at_word("half") && self.nth_is_word(1, "up") {
            self.advance();
            self.advance();
            RoundMode::HalfUp
        } else if (self.at_word("up") || self.at_word("down")) && !self.nth_is_word(1, "to") {
            let up = self.at_word("up");
            self.advance();
            if up { RoundMode::Up } else { RoundMode::Down }
        } else {
            RoundMode::HalfEven
        };
        let value = self.sum()?;
        self.expect_word("to", Some("write `round amount to 2 decimals`."))?;

        let places_token = self.peek().clone();
        let places = match &places_token.kind {
            T::Number(n) if !n.contains('.') => match n.parse::<u32>() {
                Ok(p) => p,
                Err(_) => {
                    return Err(self.error_here("That's far too many decimal places.", None));
                }
            },
            _ => {
                let found = self.describe_current();
                return Err(self.error_here(
                    format!("Doll expected the number of decimal places here, but found {found}."),
                    Some("write a whole number, such as `round amount to 2 decimals`."),
                ));
            }
        };
        self.advance();
        if self.at_word("decimal") {
            return Err(self.error_here(
                "Write `decimals` here.",
                Some("write `to 1 decimals`, `to 2 decimals` and so on."),
            ));
        }
        self.expect_word("decimals", Some("write `round amount to 2 decimals`."))?;
        Ok(ExprKind::Round {
            mode,
            value: Box::new(value),
            places,
        })
    }

    fn convert_phrase(&mut self) -> PResult<ExprKind> {
        self.advance();
        let value = self.sum()?;
        let help = "write `convert 100 USD to EUR at 0.92`.";
        self.expect_word("to", Some(help))?;
        let cur = self.expect(T::Currency, "a currency code such as `EUR`", Some(help))?;
        self.expect_word("at", Some(help))?;
        let rate = self.primary()?;
        Ok(ExprKind::Convert {
            value: Box::new(value),
            currency: self.text(&cur).to_string(),
            rate: Box::new(rate),
        })
    }

    fn split_phrase(&mut self) -> PResult<ExprKind> {
        self.advance();
        let value = self.sum()?;
        self.expect_word("into", Some("write `split 100 USD into 3`."))?;
        let parts = self.primary()?;
        Ok(ExprKind::Split {
            value: Box::new(value),
            parts: Box::new(parts),
        })
    }
}

/// Days in a month of the proleptic Gregorian calendar.
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

/// Whether a token can begin a value.
fn starts_value(kind: &T) -> bool {
    matches!(
        kind,
        T::Number(_)
            | T::Percent(_)
            | T::Text(_)
            | T::Name
            | T::LParen
            | T::Minus
            | T::Date
            | T::Time
            | T::Keyword(
                K::Yes | K::No | K::Missing | K::Not | K::Round | K::Convert | K::Split | K::Each
            )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses `src`, asserting there are no problems.
    fn ok(src: &str) -> Program {
        let parsed = parse(src);
        assert!(
            parsed.diagnostics.is_empty(),
            "unexpected problems in {src:?}: {:#?}",
            parsed.diagnostics
        );
        parsed.program
    }

    /// Parses `x is <expr>;` and returns the expression in bracketed form.
    fn expr(src: &str) -> String {
        let program = ok(&format!("x is {src};"));
        match &program.statements[0].kind {
            StmtKind::Binding { value, .. } => value.to_sexpr(),
            other => panic!("expected a binding, got {other:?}"),
        }
    }

    fn problems(src: &str) -> Vec<String> {
        parse(src)
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect()
    }

    // ----- lookups and repeat … until (0.10) -----

    #[test]
    fn lookups() {
        assert_eq!(
            expr("lookup { \"EUR\" to 1.08; \"GBP\" to round r to 2 decimals; }"),
            "(lookup (\"EUR\" 1.08) (\"GBP\" (round r 2)))"
        );
        assert_eq!(
            expr("lookup \"EUR\" in rates or else 1"),
            "(or-else (lookup-key \"EUR\" rates) 1)"
        );
        assert_eq!(expr("lookup a.id in by_id"), "(lookup-key (. a id) by_id)");
        assert_eq!(expr("accounts keyed by id"), "(keyed accounts id)");
        assert_eq!(
            expr("accounts where open keyed by id"),
            "(keyed (where accounts open) id)"
        );
        assert_eq!(expr("keys of rates"), "(keys rates)");
        assert_eq!(expr("total of values of rates"), "(total (values rates))");
        // `lookup`, `keys` and `values` are still names.
        assert_eq!(expr("lookup + 1"), "(+ lookup 1)");
        assert_eq!(expr("lookup - 1"), "(- lookup 1)");
        assert_eq!(expr("lookup(2)"), "(call lookup 2)");
        assert_eq!(expr("keys + values"), "(+ keys values)");
        let p = ok("formula f(t as lookup from text to money) { answer 1; }");
        let StmtKind::Formula { params, .. } = &p.statements[0].kind else {
            panic!("a formula");
        };
        assert_eq!(
            params[0].ty.as_ref().map(Type::to_text).as_deref(),
            Some("lookup from text to money")
        );
        assert!(problems("x is lookup { };")[0].contains("at least one key"));
        assert!(problems("x is lookup { \"a\" 1; };")[0].contains("`to`"));
    }

    #[test]
    fn repeat_until() {
        let p = ok(
            "repeat at most 100 times until change < 0.001 { change becomes change / 2; }\n\
                    repeat at most n times until done { } otherwise { show \"no\"; }\n\
                    at is 3;\n\
                    repeat at times { }",
        );
        let StmtKind::RepeatUntil {
            limit,
            condition,
            otherwise,
            ..
        } = &p.statements[0].kind
        else {
            panic!("repeat … until");
        };
        assert_eq!(limit.to_sexpr(), "100");
        assert_eq!(condition.to_sexpr(), "(< change 0.001)");
        assert!(otherwise.is_none());
        assert!(matches!(
            &p.statements[1].kind,
            StmtKind::RepeatUntil {
                otherwise: Some(_),
                ..
            }
        ));
        assert!(matches!(p.statements[3].kind, StmtKind::Repeat { .. }));
        assert!(problems("repeat at most 5 times { }")[0].contains("`until`"));
    }

    #[test]
    fn strategies() {
        let p = ok("strategy s(bars as list of Bar, position as Position) {\n\
                    limit position to 100;\n\
                    buy 10;\n\
                    sell position.quantity at 182.40 USD;\n\
                    }\n\
                    buy is 3;\n\
                    limit is buy + 1;\n\
                    strategy is 2;\n\
                    r is backtest s over bars for es starting with 100_000 USD;");
        let StmtKind::Formula {
            body,
            strategy: true,
            realtime: false,
            ..
        } = &p.statements[0].kind
        else {
            panic!("strategy");
        };
        let StmtKind::Limit { what, value } = &body.statements[0].kind else {
            panic!("limit");
        };
        assert_eq!(
            (what.text.as_str(), value.to_sexpr()),
            ("position", "100".into())
        );
        assert!(matches!(
            &body.statements[1].kind,
            StmtKind::Order {
                side: Side::Buy,
                price: None,
                ..
            }
        ));
        let StmtKind::Order {
            side: Side::Sell,
            quantity,
            price: Some(price),
        } = &body.statements[2].kind
        else {
            panic!("sell");
        };
        assert_eq!(quantity.to_sexpr(), "(. position quantity)");
        assert_eq!(price.to_sexpr(), "182.40 USD");
        assert!(matches!(p.statements[1].kind, StmtKind::Binding { .. }));
        assert!(matches!(p.statements[2].kind, StmtKind::Binding { .. }));
        assert!(matches!(p.statements[3].kind, StmtKind::Binding { .. }));
        assert_eq!(
            expr("backtest s over bars for es starting with 100_000 USD"),
            "(backtest s bars es 100000 USD)"
        );
        assert!(problems("strategy s(b, p) { limit size to 5; }")[0].contains("not `size`"));
        assert!(problems("x is backtest s over bars for es with 5;")[0].contains("`starting`"));
    }

    // ----- list phrases and write -----

    #[test]
    fn list_phrases_group_as_people_read_them() {
        assert_eq!(
            expr("sales where amount > 100 USD"),
            "(where sales (> amount 100 USD))"
        );
        assert_eq!(
            expr("sales where region == \"EU\" sorted by amount descending then region"),
            "(sorted (where sales (== region \"EU\")) amount desc region)"
        );
        assert_eq!(expr("prices sorted descending"), "(sorted prices it desc)");
        assert_eq!(expr("sales grouped by region"), "(grouped sales region)");
        assert_eq!(
            expr("each amount * 2 in sales"),
            "(each (* amount 2) sales)"
        );
        // The phrase belongs to the list inside `total of`, and `or stop` to the whole.
        assert_eq!(
            expr("total of sales where amount > 0 USD"),
            "(total (where sales (> amount 0 USD)))"
        );
        assert_eq!(
            expr("total of amount in sales where region == \"EU\""),
            "(total (each amount (where sales (== region \"EU\"))))"
        );
        assert_eq!(
            expr("first of sales sorted by amount descending or stop"),
            "(or-stop (first (sorted sales amount desc)))"
        );
        assert_eq!(
            expr("count of customers where (discount or else 0%) > 1%"),
            "(count (where customers (> (or-else discount 0%) 1%)))"
        );
        assert_eq!(expr("total of g.items"), "(total (. g items))");
        assert_eq!(
            expr("total of price * quantity in orders where open"),
            "(total (each (* price quantity) (where orders open)))"
        );
        assert_eq!(expr("total of a + b"), "(+ (total a) b)");
        assert_eq!(
            expr("\"Total: \" + text of sale.amount + \"!\""),
            "(+ (+ \"Total: \" (text (. sale amount))) \"!\")"
        );
        assert_eq!(
            expr("average of discount or else 0% in sales or else 0%"),
            "(or-else (average (each (or-else discount 0%) sales)) 0%)"
        );
        // Inside brackets a list phrase works on its own list.
        assert_eq!(
            expr("customers where id == (first of ids sorted)"),
            "(where customers (== id (first (sorted ids it))))"
        );
    }

    #[test]
    fn words_of_list_phrases_are_still_names() {
        assert_eq!(expr("first + sorted"), "(+ first sorted)");
        ok("write is 5; where starts at 1; where becomes where + write;");
    }

    #[test]
    fn write_statements() {
        let program = ok(
            "write sales where amount > 0 USD to \"out/sales.xlsx\" sheet \"Big\"; write prices to \"p.db\" table \"prices\" column \"price\";",
        );
        let StmtKind::Write(w) = &program.statements[0].kind else {
            panic!("expected write");
        };
        assert_eq!(w.value.to_sexpr(), "(where sales (> amount 0 USD))");
        assert_eq!(w.path.to_sexpr(), "\"out/sales.xlsx\"");
        assert_eq!(w.place, Some((ReadPlace::Sheet, "Big".into())));
        let StmtKind::Write(w) = &program.statements[1].kind else {
            panic!("expected write");
        };
        assert_eq!(w.place, Some((ReadPlace::Table, "prices".into())));
        assert_eq!(w.column.as_deref(), Some("price"));
        assert!(problems("write sales to \"a.db\" query \"x\";")[0].contains("query"));
        assert!(problems("write sales \"a.csv\";")[0].contains("`to`"));
    }

    // ----- expressions -----

    #[test]
    fn literals() {
        assert_eq!(expr("1_000.50"), "1000.50");
        assert_eq!(expr("19.99 USD"), "19.99 USD");
        assert_eq!(expr("8%"), "8%");
        assert_eq!(expr("\"hi\""), "\"hi\"");
        assert_eq!(expr("yes"), "yes");
        assert_eq!(expr("no"), "no");
    }

    #[test]
    fn arithmetic_precedence() {
        assert_eq!(expr("1 + 2 * 3"), "(+ 1 (* 2 3))");
        assert_eq!(expr("(1 + 2) * 3"), "(* (+ 1 2) 3)");
        assert_eq!(expr("10 - 4 - 3"), "(- (- 10 4) 3)");
        assert_eq!(expr("8 / 4 / 2"), "(/ (/ 8 4) 2)");
    }

    #[test]
    fn power_is_right_associative_and_above_negation() {
        assert_eq!(expr("2 ^ 3 ^ 2"), "(^ 2 (^ 3 2))");
        assert_eq!(expr("-2 ^ 2"), "(- (^ 2 2))");
        assert_eq!(expr("2 ^ -1"), "(^ 2 (- 1))");
        assert_eq!(expr("(1 + r) ^ months"), "(^ (+ 1 r) months)");
    }

    #[test]
    fn as_binds_tighter_than_arithmetic() {
        assert_eq!(
            expr("3 as whole + 4 as whole"),
            "(+ (as 3 whole) (as 4 whole))"
        );
        assert_eq!(expr("2 ^ 3 as whole"), "(^ 2 (as 3 whole))");
        assert_eq!(expr("x as list of money"), "(as x list of money)");
    }

    #[test]
    fn logic_and_comparison() {
        assert_eq!(expr("a > 1 and b < 2"), "(and (> a 1) (< b 2))");
        assert_eq!(expr("a or b and not c"), "(or a (and b (not c)))");
        assert_eq!(expr("not a == b"), "(not (== a b))");
        assert_eq!(expr("total >= 50 USD"), "(>= total 50 USD)");
    }

    #[test]
    fn calls() {
        assert_eq!(expr("f()"), "(call f)");
        assert_eq!(
            expr("monthly_payment(200_000 USD, 6%, 360)"),
            "(call monthly_payment 200000 USD 6% 360)"
        );
        assert_eq!(expr("max(a - b, 0) * 2"), "(* (call max (- a b) 0) 2)");
    }

    #[test]
    fn round_phrases() {
        assert_eq!(
            expr("round price * quantity * (1 + tax) to 2 decimals"),
            "(round (* (* price quantity) (+ 1 tax)) 2)"
        );
        assert_eq!(expr("round a to 2 decimals + 1"), "(+ (round a 2) 1)");
        assert_eq!(expr("round half up a to 2 decimals"), "(round-half-up a 2)");
        assert_eq!(expr("round up a to 0 decimals"), "(round-up a 0)");
        assert_eq!(
            expr("round down a * 2 to 3 decimals"),
            "(round-down (* a 2) 3)"
        );
        // `up` as a plain name being rounded
        assert_eq!(expr("round up to 2 decimals"), "(round up 2)");
    }

    #[test]
    fn money_phrases() {
        assert_eq!(
            expr("convert 100 USD to EUR at 0.92"),
            "(convert 100 USD EUR 0.92)"
        );
        assert_eq!(
            expr("convert 100 USD to EUR at rate * 1.01"),
            "(* (convert 100 USD EUR rate) 1.01)"
        );
        assert_eq!(expr("split 100 USD into 3"), "(split 100 USD 3)");
        assert_eq!(
            expr("value of price as approximate"),
            "(as (value price) approximate)"
        );
    }

    #[test]
    fn list_phrases() {
        assert_eq!(expr("total of sales + 5"), "(+ (total sales) 5)");
        assert_eq!(expr("average of returns"), "(average returns)");
        assert_eq!(expr("count of invoices"), "(count invoices)");
        assert_eq!(expr("item 1 of payments"), "(item 1 payments)");
        assert_eq!(expr("item n + 1 of payments"), "(item (+ n 1) payments)");
        assert_eq!(expr("item month of payments"), "(item month payments)");
        assert_eq!(expr("item count of xs of ys"), "(item (count xs) ys)");
        // Contextual words are ordinary names elsewhere.
        assert_eq!(expr("total + item"), "(+ total item)");
    }

    // ----- statements -----

    #[test]
    fn value_statements() {
        let p = ok("price is 19.99 USD;\n\
                    balance starts at 1000 EUR;\n\
                    add 250 EUR to balance;\n\
                    subtract 20 EUR from balance;\n\
                    balance becomes balance - 20 EUR;\n\
                    payments are 1200 USD, 950 USD, 1430 USD;");
        let kinds: Vec<&str> = p
            .statements
            .iter()
            .map(|s| match &s.kind {
                StmtKind::Binding { .. } => "binding",
                StmtKind::Variable { .. } => "variable",
                StmtKind::Add { .. } => "add",
                StmtKind::Subtract { .. } => "subtract",
                StmtKind::Reassign { .. } => "reassign",
                StmtKind::ListBinding { items, .. } => {
                    assert_eq!(items.len(), 3);
                    "list"
                }
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            vec!["binding", "variable", "add", "subtract", "reassign", "list"]
        );
    }

    #[test]
    fn if_chain() {
        let p = ok("if balance < 0 USD { show \"Overdrawn\"; } \
                    otherwise if balance < 100 USD { show \"Low\"; } \
                    otherwise { show \"OK\"; }");
        match &p.statements[0].kind {
            StmtKind::If {
                branches,
                otherwise,
            } => {
                assert_eq!(branches.len(), 2);
                assert!(otherwise.is_some());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn check_with_ranges() {
        let p = ok("check score {\n\
                      when 750 to 900 { show \"Excellent\"; }\n\
                      when 650 to 749, 1 { show \"Good\"; }\n\
                      otherwise { show \"Needs review\"; }\n\
                    }");
        match &p.statements[0].kind {
            StmtKind::Check {
                arms, otherwise, ..
            } => {
                assert_eq!(arms.len(), 2);
                assert_eq!(arms[1].patterns.len(), 2);
                assert!(arms[0].patterns[0].high.is_some());
                assert!(arms[1].patterns[1].high.is_none());
                assert!(otherwise.is_some());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn loops() {
        let p = ok("repeat 12 times { add balance * 0.5% to balance; }\n\
                    for each month from 1 to 12 { show month; }\n\
                    for each payment in payments { show payment; }");
        assert!(matches!(p.statements[0].kind, StmtKind::Repeat { .. }));
        assert!(matches!(p.statements[1].kind, StmtKind::ForRange { .. }));
        assert!(matches!(p.statements[2].kind, StmtKind::ForIn { .. }));
    }

    #[test]
    fn formula_definition() {
        let p = ok(
            "formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {\n\
                      r is yearly_rate / 12;\n\
                      growth is (1 + r) ^ months;\n\
                      answer round loan * r * growth / (growth - 1) to 2 decimals;\n\
                    }\n\
                    payment is monthly_payment(200_000 USD, 6%, 360);",
        );
        match &p.statements[0].kind {
            StmtKind::Formula {
                name, params, body, ..
            } => {
                assert_eq!(name.text, "monthly_payment");
                assert_eq!(params.len(), 3);
                assert_eq!(params[2].ty.as_ref().unwrap().kind, TypeKind::Whole);
                assert_eq!(body.statements.len(), 3);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn shop_example() {
        let p = ok("price is 19.99 USD;\n\
                    quantity is 3;\n\
                    tax is 8%;\n\
                    total is round price * quantity * (1 + tax) to 2 decimals;\n\
                    if total > 50 USD {\n    show \"Free shipping\";\n}\n\
                    show \"Total:\", total;     // Total: 64.77 USD\n");
        assert_eq!(p.statements.len(), 6);
    }

    #[test]
    fn spans_cover_statements() {
        let src = "price is 19.99 USD;";
        let p = ok(src);
        let s = &p.statements[0];
        assert_eq!(&src[s.span.start..s.span.end], src);
        if let StmtKind::Binding { value, .. } = &s.kind {
            assert_eq!(&src[value.span.start..value.span.end], "19.99 USD");
        }
    }

    // ----- problems -----

    #[test]
    fn missing_semicolon_does_not_hide_next_statement() {
        let parsed = parse("a is 1\nb is 2;");
        assert_eq!(
            parsed
                .diagnostics
                .iter()
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>(),
            vec!["This statement needs a `;` at the end."]
        );
        assert_eq!(parsed.program.statements.len(), 2);
    }

    #[test]
    fn one_problem_per_statement_and_recovery() {
        let parsed = parse("a is ;\nb is 2;\nc is * 3;\nd is 4;");
        assert_eq!(parsed.diagnostics.len(), 2);
        assert_eq!(parsed.program.statements.len(), 2);
    }

    #[test]
    fn helpful_messages() {
        assert_eq!(
            problems("a < b < c;").len(),
            1,
            "statement can't start with a name followed by <"
        );
        assert_eq!(
            problems("x is a < b < c;"),
            vec!["Comparisons can't be chained."]
        );
        assert_eq!(
            problems("price 10;"),
            vec![
                "After `price`, Doll expected `is`, `are`, `starts at` or `becomes`, but found `10`."
            ]
        );
        assert_eq!(
            problems("show is 5;"),
            vec!["Doll expected a value here, but found `is`."]
        );
        assert_eq!(
            problems("x is round a to 2;"),
            vec!["Doll expected `decimals` here, but found `;`."]
        );
        assert_eq!(
            problems("answer 5;"),
            vec!["`answer` can only be used inside a formula."]
        );
        assert_eq!(
            problems("if a { formula f() { answer 1; } }"),
            vec!["A formula can't be defined inside a block."]
        );
        assert_eq!(
            problems("x is USD;"),
            vec!["`USD` is a currency code on its own."]
        );
        assert_eq!(
            problems("x is (1 + 2;"),
            vec!["This `(` isn't closed: Doll found `;` where `)` should be."]
        );
        assert_eq!(problems("}"), vec!["This `}` doesn't close anything."]);
        assert_eq!(
            problems("if a { show 1;"),
            vec!["This `{` is never closed."]
        );
        assert_eq!(
            problems("x is foo of bar;"),
            vec!["`foo of …` isn't something Doll knows."]
        );
        assert_eq!(
            problems("check a { otherwise { show 1; } when 1 { show 2; } }"),
            vec!["A `when` can't come after `otherwise`."]
        );
        assert_eq!(problems("f(1);"), vec!["The answer of `f(…)` isn't used."]);
        assert_eq!(problems("x is 1 as 5;"), vec!["`5` isn't a kind of value."]);
        assert_eq!(
            problems("if total is 50 USD { show 1; }"),
            vec!["`is` names a value; it doesn't compare."]
        );
        assert_eq!(
            problems("fail \"no\";"),
            vec!["`fail` can only be used inside a formula."]
        );
        assert_eq!(
            problems("if a { record R { x as text; } }"),
            vec!["A record can't be defined inside a block."]
        );
        assert_eq!(
            problems("s.balance becomes 5 USD;"),
            vec!["The fields of a record can't be changed."]
        );
    }

    #[test]
    fn records_and_choices() {
        let p = ok("record Account {\n\
                      id as text;\n\
                      balance as money with 2 decimals;\n\
                      phone as text or missing;\n\
                    }\n\
                    choice LoanStatus is active, closed, defaulted;");
        match &p.statements[0].kind {
            StmtKind::Record { name, fields } => {
                assert_eq!(name.text, "Account");
                assert_eq!(fields.len(), 3);
                assert_eq!(fields[1].ty.decimals, Some(2));
                assert_eq!(fields[2].ty.to_text(), "text or missing");
            }
            other => panic!("{other:?}"),
        }
        match &p.statements[1].kind {
            StmtKind::Choice { options, .. } => assert_eq!(options.len(), 3),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            expr("Account with id \"A-1\", balance 10 USD"),
            "(new Account (id \"A-1\") (balance 10 USD))"
        );
        assert_eq!(expr("loan.status"), "(. loan status)");
        assert_eq!(expr("a.b.c * 2"), "(* (. (. a b) c) 2)");
        assert_eq!(expr("price with 2 decimals"), "price");
    }

    #[test]
    fn missing_and_failure() {
        assert_eq!(
            expr("largest of s or else 0 EUR"),
            "(or-else (largest s) 0 EUR)"
        );
        assert_eq!(expr("rate(x) or stop"), "(or-stop (call rate x))");
        assert_eq!(expr("best is missing"), "(missing? best)");
        assert_eq!(
            expr("a is not missing and a > 1"),
            "(and (present a) (> a 1))"
        );
        assert_eq!(expr("missing as money"), "(as missing money)");
        let p = ok("formula f(x as percent) { if x < 0% { fail \"negative\"; } answer x; }");
        assert_eq!(p.statements.len(), 1);
    }

    #[test]
    fn later_features_say_when_they_arrive() {
        // `solve` is still an ordinary name elsewhere.
        assert!(problems("solve is 5; x is solve + 1;").is_empty());
    }

    #[test]
    fn deep_nesting_is_reported_not_crashed() {
        let src = format!("x is {}1{};", "(".repeat(500), ")".repeat(500));
        assert_eq!(
            problems(&src),
            vec!["This calculation is nested too deeply."]
        );
        let src = format!("x is {}1;", "-".repeat(500));
        assert_eq!(
            problems(&src),
            vec!["This calculation is nested too deeply."]
        );
    }

    #[test]
    fn dates() {
        assert_eq!(expr("2026-12-03"), "2026-12-03");
        assert_eq!(
            expr("30 days after invoice_date"),
            "(after 30 days invoice_date)"
        );
        assert_eq!(expr("n * 2 months before d"), "(before (* n 2) months d)");
        assert_eq!(expr("days between a and b"), "(days-between a b)");
        assert_eq!(expr("days between a and b > 0"), "(> (days-between a b) 0)");
        assert_eq!(expr("is business day d"), "(business-day d)");
        assert_eq!(expr("year of d + 1"), "(+ (year d) 1)");
        assert_eq!(expr("item day of xs"), "(item day xs)");
        assert_eq!(
            problems("d is 2026-02-30;"),
            vec!["2026-02-30 isn't a real date: February 2026 has 28 days."]
        );
        assert_eq!(
            problems("d is 2026-13-01;"),
            vec!["2026-13-01 isn't a real date: there is no month 13."]
        );
        ok("d is 2024-02-29;");
    }

    #[test]
    fn modules_and_tests() {
        let p = ok("use \"loans.doll\";\n\
                    use \"tax/india.doll\" as india;\n\
                    use monthly_payment, Loan as L from \"loans.doll\";\n\
                    use maths;\n\
                    use finance as fin;\n\
                    use sin, cos from maths;\n\
                    shared rate is 5%;\n\
                    shared formula f(x) { answer x; }\n\
                    test \"f works\" { expect f(1) == 1; }");
        let uses: Vec<String> = p
            .statements
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Use(u) => Some(format!(
                    "{}|{}|{}",
                    u.names
                        .iter()
                        .map(|(n, a)| match a {
                            Some(a) => format!("{} as {}", n.text, a.text),
                            None => n.text.clone(),
                        })
                        .collect::<Vec<_>>()
                        .join(","),
                    match &u.source {
                        UseSource::File { path, .. } => format!("file {path}"),
                        UseSource::Module(m) => format!("module {}", m.text),
                    },
                    u.alias.as_ref().map_or("", |a| a.text.as_str())
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            uses,
            vec![
                "|file loans.doll|",
                "|file tax/india.doll|india",
                "monthly_payment,Loan as L|file loans.doll|",
                "|module maths|",
                "|module finance|fin",
                "sin,cos|module maths|",
            ]
        );
        assert!(p.statements[6].shared && p.statements[7].shared);
        assert!(matches!(p.statements[8].kind, StmtKind::Test { .. }));
        assert_eq!(
            expr("india.gst_for(1000 INR)"),
            "(call india.gst_for 1000 INR)"
        );
        assert_eq!(
            expr("fin.Installment with number 1"),
            "(new fin.Installment (number 1))"
        );
        assert_eq!(expr("fin.call"), "(. fin call)");
        assert_eq!(
            problems("expect 1 == 1;"),
            vec!["`expect` can only be used inside a test."]
        );
        assert_eq!(
            problems("shared x starts at 1;"),
            vec![
                "Only values named with `is` or `are` can be shared, because shared values never change."
            ]
        );
    }

    #[test]
    fn random_and_stats_phrases() {
        assert_eq!(expr("random with seed 42"), "(random 42)");
        assert_eq!(expr("next normal from rng * 2"), "(* (next normal rng) 2)");
        assert_eq!(expr("standard deviation of xs"), "(standard deviation xs)");
        assert_eq!(expr("median of xs"), "(median xs)");
        assert_eq!(expr("quartiles of xs"), "(quartiles xs)");
    }

    #[test]
    fn spans_can_start_later_in_a_combined_text() {
        let parsed = parse_at("x is 1 +;", 100);
        assert_eq!(parsed.diagnostics[0].span.start, 108);
        let parsed = parse_at("x is 1;", 100);
        assert_eq!(parsed.program.statements[0].span, Span::new(100, 107));
    }

    #[test]
    fn calculus_and_solving() {
        assert_eq!(
            expr("derivative of x ^ 3 + 2 * x by x at 2"),
            "(d (+ (^ x 3) (* 2 x)) x 2)"
        );
        assert_eq!(
            expr("second derivative of f(s) by s at 100 USD"),
            "(d2 (call f s) s 100 USD)"
        );
        assert_eq!(
            expr("gradient of risk(a, b) by a, b at 0.4, 0.6"),
            "(gradient (call risk a b) [a b] [0.4 0.6])"
        );
        assert_eq!(
            expr("integral of x ^ 2 by x from 0 to 3 or stop"),
            "(or-stop (integral (^ x 2) x 0 3))"
        );
        assert_eq!(
            expr("integral of exp(-x) by x from 0 to infinity with tolerance 0.001"),
            "(integral (call exp (- x)) x 0 inf tol 0.001)"
        );
        assert_eq!(
            expr("integral of f(x) by x from -infinity to infinity"),
            "(integral (call f x) x -inf inf)"
        );
        assert_eq!(
            expr("solve x ^ 2 == 2 by x starting at 1 or else 0"),
            "(or-else (solve (^ x 2) 2 x from 1) 0)"
        );
        assert_eq!(
            expr("solve npv(r, flows) == 0 USD by r between -99% and 100%"),
            "(solve (call npv r flows) 0 USD r between (- 99%) 100%)"
        );
        assert_eq!(
            expr("minimise (x - 1) ^ 2 by x between 0 and 3"),
            "(min (^ (- x 1) 2) x 0 3)"
        );
    }

    #[test]
    fn matrices() {
        assert_eq!(expr("matrix { 2, 1; 1, 3; }"), "(matrix 2 1 ; 1 3)");
        assert_eq!(
            expr("matrix { 1.0, 0.6; 0.6, 1.0; } as approximate"),
            "(as (matrix 1.0 0.6 ; 0.6 1.0) approximate)"
        );
        assert_eq!(expr("a * a"), "(* a a)");
        assert_eq!(expr("transpose of a"), "(transpose of a)");
        assert_eq!(expr("determinant of a + 1"), "(+ (determinant of a) 1)");
        assert_eq!(
            expr("solve a with v or stop"),
            "(or-stop (solve … with a v))"
        );
        assert_eq!(expr("item 2, 1 of a"), "(item … of 2 1 a)");
        assert_eq!(expr("item 2 of xs"), "(item 2 xs)");
        assert_eq!(expr("identity 3"), "(identity 3)");
        assert_eq!(expr("zeros 2 by 3"), "(zeros 2 3)");
        assert_eq!(expr("matrix from rows r1, r2"), "(matrix from rows r1 r2)");
        assert_eq!(expr("row 2 of m"), "(row … of 2 m)");
        assert_eq!(expr("column j + 1 of m"), "(column … of (+ j 1) m)");
        assert_eq!(expr("dot of u and v"), "(dot of u v)");
        assert_eq!(
            expr("elementwise product of a and b"),
            "(elementwise product of a b)"
        );
        assert_eq!(expr("covariance matrix of m"), "(covariance matrix of m)");
        assert_eq!(expr("row * 2"), "(* row 2)");
        let p = ok("record R { m as matrix; n as matrix of approximate; }");
        match &p.statements[0].kind {
            StmtKind::Record { fields, .. } => {
                assert_eq!(fields[0].ty.to_text(), "matrix of decimal");
                assert_eq!(fields[1].ty.to_text(), "matrix of approximate");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            problems("m is matrix { 1, 2 };"),
            vec!["Doll expected `;` at the end of the row here, but found `}`."]
        );
    }

    #[test]
    fn signal_phrases() {
        assert_eq!(
            expr("convolve prices with weights"),
            "(convolve prices weights)"
        );
        assert_eq!(
            expr("convolve prices with weights keeping size"),
            "(convolve same prices weights)"
        );
        assert_eq!(expr("correlate a with b"), "(correlate a b)");
        assert_eq!(
            expr("moving average of prices over 20"),
            "(moving average of prices 20)"
        );
        assert_eq!(
            expr("exponential average of prices with weight 10%"),
            "(exponential average of prices 10%)"
        );
        assert_eq!(expr("difference of xs"), "(difference of xs)");
        assert_eq!(expr("cumulative total of xs"), "(cumulative total of xs)");
        assert_eq!(expr("lag prices by 1"), "(lag prices 1)");
        // Records are still made with `with` elsewhere.
        assert_eq!(expr("P with x 1"), "(new P (x 1))");
    }

    #[test]
    fn read_phrases() {
        assert_eq!(
            expr(r#"read from "sales.csv" as Sale"#),
            r#"(read "sales.csv" Sale)"#
        );
        assert_eq!(
            expr(r#"read from "book.xlsx" as Sale in USD sheet "2026" or stop"#),
            r#"(or-stop (read "book.xlsx" Sale in USD sheet "2026"))"#
        );
        assert_eq!(
            expr(r#"read from file as money in EUR column "Amount""#),
            r#"(read file money in EUR column "Amount")"#
        );
        assert_eq!(
            expr(r#"read from "shop.db" as Sale in USD query "select * from sales" or else none"#),
            r#"(or-else (read "shop.db" Sale in USD query "select * from sales") none)"#
        );
        assert_eq!(
            expr(r#"read from "a.csv" as decimal or missing column "x""#),
            r#"(read "a.csv" decimal or missing column "x")"#
        );
        // `read` is still an ordinary name.
        assert_eq!(expr("read + 1"), "(+ read 1)");
        assert_eq!(
            problems(r#"x is read from "a.db" as T table "a" query "b";"#),
            vec!["This already says `table`, so it can't also say `query`."]
        );
        assert_eq!(
            problems(r#"x is read from "a.csv" Sale;"#)[0],
            "Doll expected `as` here, but found `Sale`."
        );
    }

    #[test]
    fn speed_statements() {
        let p = ok(
            "realtime formula spread(bid as whole, ask as whole) { answer ask - bid; }
                    shared realtime formula mid(a, b) { answer a; }
                    for each loan in loans at the same time { show loan; }
                    for each loan in loans { show loan; }",
        );
        assert!(matches!(
            p.statements[0].kind,
            StmtKind::Formula { realtime: true, .. }
        ));
        assert!(matches!(
            p.statements[1].kind,
            StmtKind::Formula { realtime: true, .. }
        ));
        assert!(p.statements[1].shared);
        assert!(matches!(
            p.statements[2].kind,
            StmtKind::ForIn { parallel: true, .. }
        ));
        assert!(matches!(
            p.statements[3].kind,
            StmtKind::ForIn {
                parallel: false,
                ..
            }
        ));
        assert_eq!(
            problems("realtime x is 1;"),
            vec!["`realtime` goes before `formula`, but found `x`."]
        );
    }
}
