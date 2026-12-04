//! Every Doll code block in the README and design document must lex without problems.
//!
//! This keeps the documentation and the lexer in step: if the grammar changes, the
//! examples have to change with it.

use doll_syntax::{SourceFile, lex};
use std::path::Path;

/// Returns the contents of every ```doll fenced block in a markdown file.
fn doll_blocks(markdown: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for (i, line) in markdown.lines().enumerate() {
        let trimmed = line.trim_start();
        match &mut current {
            None if trimmed.starts_with("```doll") => current = Some((i + 1, String::new())),
            Some(_) if trimmed.starts_with("```") => blocks.push(current.take().unwrap()),
            Some((_, text)) => {
                text.push_str(line);
                text.push('\n');
            }
            None => {}
        }
    }
    blocks
}

fn check_file(relative: &str) -> usize {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    let markdown = std::fs::read_to_string(&path).expect("read markdown file");
    let blocks = doll_blocks(&markdown);
    assert!(!blocks.is_empty(), "no doll blocks found in {relative}");

    let mut failures = String::new();
    for (line, code) in &blocks {
        let lexed = lex(code);
        if !lexed.diagnostics.is_empty() {
            let file = SourceFile::new(format!("{relative} (block at line {line})"), code.clone());
            for d in &lexed.diagnostics {
                failures.push_str(&d.render(&file));
                failures.push('\n');
            }
        }
    }
    assert!(failures.is_empty(), "{failures}");
    blocks.len()
}

#[test]
fn readme_examples_lex() {
    check_file("README.md");
}

#[test]
fn design_examples_lex() {
    check_file("docs/DESIGN.md");
}

#[test]
fn grammar_examples_lex() {
    check_file("docs/grammar.md");
}

/// Every program in `examples/` must parse without problems.
#[test]
fn example_programs_parse() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut count = 0;
    let mut failures = String::new();
    for entry in std::fs::read_dir(&dir).expect("read examples folder") {
        let path = entry.expect("read entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("doll") {
            continue;
        }
        count += 1;
        let text = std::fs::read_to_string(&path).expect("read example");
        let parsed = doll_syntax::parse(&text);
        let file = SourceFile::new(path.display().to_string(), text);
        for d in &parsed.diagnostics {
            failures.push_str(&d.render(&file));
            failures.push('\n');
        }
    }
    assert!(count >= 3, "expected example programs in {}", dir.display());
    assert!(failures.is_empty(), "{failures}");
}
