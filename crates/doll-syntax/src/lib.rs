//! Lexer and parser for the Doll programming language.
//!
//! The grammar this crate implements is defined in `docs/grammar.md`.

pub mod ast;
pub mod diagnostic;
pub mod lexer;
pub mod parser;
pub mod span;
pub mod token;

pub use diagnostic::Diagnostic;
pub use lexer::{Lexed, lex};
pub use parser::{Parsed, parse};
pub use span::{SourceFile, Span};
pub use token::{Keyword, Token, TokenKind};
