//! Every program in `examples/` must run and show exactly what its `.out` file says.

use doll_syntax::SourceFile;
use std::path::Path;

#[test]
fn example_programs_show_the_expected_output() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).expect("read examples folder") {
        let path = entry.expect("read entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("doll") {
            continue;
        }
        count += 1;
        let text = std::fs::read_to_string(&path).expect("read example");
        let expected = std::fs::read_to_string(path.with_extension("out"))
            .unwrap_or_else(|_| panic!("{} needs a matching .out file", path.display()))
            .replace("\r\n", "\n");

        let parsed = doll_syntax::parse(&text);
        assert!(
            parsed.diagnostics.is_empty(),
            "{} doesn't parse",
            path.display()
        );
        assert!(
            doll_types::check(&parsed.program, &text).is_empty(),
            "{} doesn't type-check",
            path.display()
        );
        let mut out = Vec::new();
        if let Err(problem) = doll_run::run(&parsed.program, &mut out) {
            let file = SourceFile::new(path.display().to_string(), text);
            panic!("{}", problem.render(&file));
        }
        assert_eq!(
            String::from_utf8(out).expect("utf-8"),
            expected,
            "output of {}",
            path.display()
        );
    }
    assert!(count >= 3, "expected example programs in {}", dir.display());
}
