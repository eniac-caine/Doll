//! Lexer and parser for the Doll programming language.
//!
//! The grammar this crate implements is defined in `docs/grammar.md`.

pub mod ast;
pub mod diagnostic;
pub mod format;
pub mod lexer;
pub mod library;
pub mod parser;
pub mod span;
pub mod time;
pub mod token;

pub use diagnostic::Diagnostic;
pub use lexer::{Lexed, lex};
pub use parser::{Parsed, days_in_month, parse, parse_at};
pub use span::{SourceFile, Span};
pub use token::{Keyword, Token, TokenKind};

/// Separates a name from the tag that makes it unique across files, such as `Loan`
/// from `loans.doll`. Source text can never contain it, so tagged names never clash
/// with names people write.
pub const TAG: char = '\u{1F}';

/// A name as people wrote it, without its file tag.
pub fn display_name(name: &str) -> String {
    match name.split_once(TAG) {
        Some((base, _)) => base.to_string(),
        None => name.to_string(),
    }
}

/// Removes file tags from a message, so it shows names as people wrote them.
pub fn untag(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == TAG {
            while chars
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
            {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}
