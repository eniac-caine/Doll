//! Tokens produced by the lexer. See `docs/grammar.md` §2.

use crate::span::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// A name, including contextual words such as `total` or `to`.
    Name,
    /// A reserved word.
    Keyword(Keyword),
    /// A number literal such as `1_000.50`. The digits, without underscores, are stored.
    Number(String),
    /// A percentage such as `8%`. The number before `%`, without underscores, is stored.
    Percent(String),
    /// A currency code: exactly three capital letters, such as `USD`.
    Currency,
    /// A date such as `2026-12-03`.
    Date,
    /// A time of day such as `14:30` or `14:30:05.25`.
    Time,
    /// A text literal. The text after escapes are processed is stored.
    Text(String),

    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Semicolon,
    Dot,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    EqualEqual,
    NotEqual,

    /// The end of the file.
    Eof,
}

impl TokenKind {
    /// A short description for error messages and the `doll tokens` command.
    pub fn describe(&self) -> &'static str {
        match self {
            TokenKind::Name => "name",
            TokenKind::Keyword(_) => "keyword",
            TokenKind::Number(_) => "number",
            TokenKind::Percent(_) => "percent",
            TokenKind::Currency => "currency",
            TokenKind::Date => "date",
            TokenKind::Time => "time of day",
            TokenKind::Text(_) => "text",
            TokenKind::Eof => "end of file",
            _ => "symbol",
        }
    }
}

macro_rules! keywords {
    ($($variant:ident => $word:literal),* $(,)?) => {
        /// Reserved words. They can never be used as names (`docs/grammar.md` §2.2).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Keyword {
            $($variant),*
        }

        impl Keyword {
            pub const ALL: &'static [Keyword] = &[$(Keyword::$variant),*];

            pub fn from_word(word: &str) -> Option<Keyword> {
                match word {
                    $($word => Some(Keyword::$variant),)*
                    _ => None,
                }
            }

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Keyword::$variant => $word),*
                }
            }
        }
    };
}

keywords! {
    Add => "add",
    And => "and",
    Answer => "answer",
    Are => "are",
    As => "as",
    Becomes => "becomes",
    Check => "check",
    Choice => "choice",
    Convert => "convert",
    Each => "each",
    Else => "else",
    Expect => "expect",
    Fail => "fail",
    For => "for",
    Formula => "formula",
    If => "if",
    Is => "is",
    Missing => "missing",
    No => "no",
    Not => "not",
    Of => "of",
    Or => "or",
    Otherwise => "otherwise",
    Realtime => "realtime",
    Record => "record",
    Repeat => "repeat",
    Round => "round",
    Shared => "shared",
    Show => "show",
    Split => "split",
    Starts => "starts",
    Stop => "stop",
    Subtract => "subtract",
    Test => "test",
    Use => "use",
    When => "when",
    Yes => "yes",
}
