//! `doll fmt`: lays out Doll code the same way everywhere.
//!
//! The formatter keeps the lines people wrote and every comment. It changes only the
//! space around them: four spaces of indentation per `{`, one more for a statement
//! that goes on to the next line, one space between words and around operators, none
//! inside brackets or before `,` and `;`, at most one blank line in a row, and a
//! newline at the end. It never changes what a program means: if the result doesn't
//! have exactly the same tokens as the original, it refuses.

use crate::diagnostic::Diagnostic;
use crate::lexer::lex;
use crate::span::Span;
use crate::token::{Token, TokenKind};

const INDENT: &str = "    ";

/// One line of the result.
#[derive(Default)]
struct Line {
    /// Tokens on the line, by index.
    tokens: Vec<usize>,
    /// A comment at the end of the line, or the whole line: its text and the column
    /// (in characters, from 0) where it was.
    comment: Option<(String, usize)>,
}

impl Line {
    fn is_blank(&self) -> bool {
        self.tokens.is_empty() && self.comment.is_none()
    }
}

/// Formats Doll source text. A file with grammar problems the lexer finds (such as an
/// unfinished text) is refused with the first of them, unchanged.
pub fn format(text: &str) -> Result<String, Diagnostic> {
    let lexed = lex(text);
    if let Some(d) = lexed.diagnostics.first() {
        return Err(d.clone());
    }
    let tokens: Vec<&Token> = lexed
        .tokens
        .iter()
        .filter(|t| t.kind != TokenKind::Eof)
        .collect();
    let lines = split_lines(text, &tokens);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let out = render(text, &tokens, &lines, newline);

    // The layout may change; the program may not.
    let again = lex(&out);
    let same = again.diagnostics.is_empty()
        && again
            .tokens
            .iter()
            .filter(|t| t.kind != TokenKind::Eof)
            .map(|t| &out[t.span.start..t.span.end])
            .eq(tokens.iter().map(|t| &text[t.span.start..t.span.end]));
    if !same {
        return Err(Diagnostic::new(
            "Doll couldn't format this file without changing it, so it left it as it is. Please report this.",
            Span::new(0, 0),
        ));
    }
    Ok(out)
}

/// Splits the file into lines of tokens and comments, as written.
fn split_lines(text: &str, tokens: &[&Token]) -> Vec<Line> {
    let mut lines = vec![Line::default()];
    let mut at = 0;
    for (i, token) in tokens.iter().enumerate() {
        gap(text, at, token.span.start, &mut lines);
        lines.last_mut().expect("a line").tokens.push(i);
        at = token.span.end;
    }
    gap(text, at, text.len(), &mut lines);
    lines
}

/// Reads the space and comments between two tokens into `lines`.
fn gap(text: &str, from: usize, to: usize, lines: &mut Vec<Line>) {
    let gap = &text[from..to];
    let mut offset = from;
    for (n, segment) in gap.split('\n').enumerate() {
        if n > 0 {
            lines.push(Line::default());
        }
        if let Some(at) = segment.find("//") {
            let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
            let column = text[line_start..offset + at].chars().count();
            let comment = segment[at..].trim_end().to_string();
            lines.last_mut().expect("a line").comment = Some((comment, column));
        }
        offset += segment.len() + 1;
    }
}

fn render(text: &str, tokens: &[&Token], lines: &[Line], newline: &str) -> String {
    let slice = |i: usize| &text[tokens[i].span.start..tokens[i].span.end];
    let kind = |i: usize| &tokens[i].kind;

    let mut out: Vec<String> = Vec::new();
    let mut depth: usize = 0;
    // Whether the last line with code left a statement unfinished.
    let mut unfinished = false;
    let mut last_was_blank = true;
    for line in lines {
        if line.is_blank() {
            // One blank line at most, none at the start or just inside a `{`.
            let after_open = out.last().is_some_and(|l| l.trim_end().ends_with('{'));
            if !last_was_blank && !after_open {
                out.push(String::new());
                last_was_blank = true;
            }
            continue;
        }
        let closes_first = line
            .tokens
            .first()
            .is_some_and(|&i| *kind(i) == TokenKind::RBrace);
        if closes_first && last_was_blank && !out.is_empty() {
            // No blank line just before a `}`.
            out.pop();
        }
        let level = depth.saturating_sub(usize::from(closes_first))
            + usize::from(unfinished && !closes_first);
        let mut code = INDENT.repeat(level);
        let mut previous: Option<usize> = None;
        for &i in &line.tokens {
            if let Some(p) = previous
                && spaced(tokens, p, i)
            {
                code.push(' ');
            }
            code.push_str(slice(i));
            previous = Some(i);
            match kind(i) {
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if let Some((comment, column)) = &line.comment {
            if line.tokens.is_empty() {
                code = INDENT.repeat(level) + comment;
            } else {
                // Keep comments lined up where they were, if they still fit.
                let width = code.chars().count();
                let pad = column.saturating_sub(width).max(1);
                code.push_str(&" ".repeat(pad));
                code.push_str(comment);
            }
        }
        if let Some(&last) = line.tokens.last() {
            unfinished = !matches!(
                kind(last),
                TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace
            );
        }
        out.push(code);
        last_was_blank = false;
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    let mut result = out.join(newline);
    if !result.is_empty() {
        result.push_str(newline);
    }
    result
}

/// Whether there is a space between tokens `a` and `b`, next to each other on a line.
fn spaced(tokens: &[&Token], a: usize, b: usize) -> bool {
    use TokenKind as K;
    let (ka, kb) = (&tokens[a].kind, &tokens[b].kind);
    if matches!(kb, K::Comma | K::Semicolon | K::RParen | K::Dot) {
        return false;
    }
    if matches!(ka, K::LParen | K::Dot) {
        return false;
    }
    if *kb == K::LParen && *ka == K::Name {
        // A call: `npv(rate, flows)`.
        return false;
    }
    if *ka == K::Minus {
        // A minus sign in front of a value, such as `-months`, sits against it.
        match a.checked_sub(1).map(|i| &tokens[i].kind) {
            Some(before) if unary_after(before) => return false,
            // After a name it could be either (`a - b`, `between -99%`): keep what
            // was written.
            Some(K::Name) => return tokens[a].span.end != tokens[b].span.start,
            Some(_) => {}
            // At the start of the file, keep what was written.
            None => return tokens[a].span.end != tokens[b].span.start,
        }
    }
    true
}

/// Whether a `-` after this token is a sign rather than a subtraction.
fn unary_after(kind: &TokenKind) -> bool {
    use TokenKind as K;
    matches!(
        kind,
        K::Plus
            | K::Minus
            | K::Star
            | K::Slash
            | K::Caret
            | K::LParen
            | K::LBrace
            | K::Comma
            | K::Semicolon
            | K::RBrace
            | K::Greater
            | K::Less
            | K::GreaterEqual
            | K::LessEqual
            | K::EqualEqual
            | K::NotEqual
            | K::Keyword(_)
    )
}

#[cfg(test)]
mod tests {
    use super::format;

    fn fmt(text: &str) -> String {
        format(text).expect("formats")
    }

    #[test]
    fn spaces_and_indents() {
        assert_eq!(
            fmt(
                "formula pay( amount as money,rate as percent ){\nr is rate/12 ;\n  answer round amount*r to 2 decimals;\n}\nshow pay(100 USD , 5%);"
            ),
            "formula pay(amount as money, rate as percent) {\n    r is rate / 12;\n    answer round amount * r to 2 decimals;\n}\nshow pay(100 USD, 5%);\n"
        );
    }

    #[test]
    fn signs_stay_against_their_values() {
        assert_eq!(
            fmt(
                "x is - 5;\ny is (1 + r) ^ - months;\nz is a - b;\nflows are -1000 USD, - 300 USD;\n"
            ),
            "x is -5;\ny is (1 + r) ^ -months;\nz is a - b;\nflows are -1000 USD, -300 USD;\n"
        );
        assert_eq!(
            fmt("r is solve f(r) == 0 by r between -99% and 100% or stop;\n"),
            "r is solve f(r) == 0 by r between -99% and 100% or stop;\n"
        );
    }

    #[test]
    fn keeps_comments_and_one_blank_line() {
        let text = "// top\n\n\n\nprice is 5 USD;   // a price\nif x > 1 {\n\n// inside\nshow x;\n\n}\n\n\n";
        assert_eq!(
            fmt(text),
            "// top\n\nprice is 5 USD;   // a price\nif x > 1 {\n    // inside\n    show x;\n}\n"
        );
    }

    #[test]
    fn continues_long_statements() {
        assert_eq!(
            fmt("flows are 1 USD,\n2 USD,\n3 USD;\nshow flows;\n"),
            "flows are 1 USD,\n    2 USD,\n    3 USD;\nshow flows;\n"
        );
    }

    #[test]
    fn otherwise_and_nested_blocks() {
        assert_eq!(
            fmt("check x > 0 {\nif y {\nshow 1;\n}\n} otherwise {\nshow 2;\n}\n"),
            "check x > 0 {\n    if y {\n        show 1;\n    }\n} otherwise {\n    show 2;\n}\n"
        );
    }

    #[test]
    fn keeps_windows_line_endings() {
        assert_eq!(fmt("show 1;\r\nshow  2;\r\n"), "show 1;\r\nshow 2;\r\n");
    }

    #[test]
    fn texts_and_fields_are_untouched() {
        assert_eq!(
            fmt("show \"a  b //not a comment\" , savings . balance;\n"),
            "show \"a  b //not a comment\", savings.balance;\n"
        );
    }

    #[test]
    fn refuses_broken_text() {
        assert!(format("show \"unfinished;\n").is_err());
    }

    #[test]
    fn formatting_twice_changes_nothing() {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut seen = 0;
        for entry in std::fs::read_dir(examples).expect("examples") {
            let path = entry.expect("entry").path();
            if path.extension().is_some_and(|e| e == "doll") {
                let text = std::fs::read_to_string(&path).expect("read");
                let once = fmt(&text);
                assert_eq!(fmt(&once), once, "{}", path.display());
                seen += 1;
            }
        }
        assert!(seen > 5);
    }
}
