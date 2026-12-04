//! Every program in `examples/` must pass the type checker.

use doll_syntax::SourceFile;
use std::path::Path;

#[test]
fn example_programs_check() {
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
        let mut problems = parsed.diagnostics;
        if problems.is_empty() {
            problems = doll_types::check(&parsed.program, &text);
        }
        let file = SourceFile::new(path.display().to_string(), text);
        for d in &problems {
            failures.push_str(&d.render(&file));
            failures.push('\n');
        }
    }
    assert!(count >= 3, "expected example programs in {}", dir.display());
    assert!(failures.is_empty(), "{failures}");
}
