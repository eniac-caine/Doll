//! Plain-English error messages, as described in `docs/DESIGN.md` §20.

use crate::span::{SourceFile, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// What is wrong, in plain English.
    pub message: String,
    /// Where it is.
    pub span: Span,
    /// How to fix it, if there is a clear suggestion.
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Diagnostic {
            message: message.into(),
            span,
            help: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Formats the problem for people:
    ///
    /// ```text
    /// Problem on line 3 of shop.doll:
    ///
    ///     total = 5;
    ///           ^
    ///     Doll doesn't use `=` on its own.
    ///
    ///     Try: use `is` to name a value, `becomes` to change it, or `==` to compare.
    /// ```
    pub fn render(&self, file: &SourceFile) -> String {
        let (line, col) = file.line_col(self.span.start);
        let line_text = file.line_text(line);

        // Underline the span, limited to the end of the first line it covers.
        let line_chars = line_text.chars().count();
        let span_chars = file
            .text
            .get(self.span.start..self.span.end)
            .map(|s| s.lines().next().unwrap_or("").chars().count())
            .unwrap_or(0);
        let width = span_chars.clamp(1, (line_chars + 1).saturating_sub(col).max(1));

        // Keep tabs in the indentation so the caret lines up.
        let indent: String = line_text
            .chars()
            .take(col - 1)
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .collect();

        let mut out = format!(
            "Problem on line {line} of {}:\n\n    {line_text}\n    {indent}{}\n    {}\n",
            file.name,
            "^".repeat(width),
            self.message
        );
        if let Some(help) = &self.help {
            out.push_str(&format!("\n    Try: {help}\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_with_caret_and_help() {
        let file = SourceFile::new("shop.doll", "price is 5;\ntotal = 5;\n");
        let d = Diagnostic::new("Doll doesn't use `=` on its own.", Span::new(18, 19))
            .with_help("use `is` to name a value.");
        let text = d.render(&file);
        assert_eq!(
            text,
            "Problem on line 2 of shop.doll:\n\n    total = 5;\n          ^\n    Doll doesn't use `=` on its own.\n\n    Try: use `is` to name a value.\n"
        );
    }
}
