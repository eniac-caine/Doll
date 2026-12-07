//! Every program in `examples/` must load, pass its checks, run, show exactly what its
//! `.out` file says, and pass its own tests. Files in subfolders are used by them.

use doll_load::{DiskFiles, load};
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
        let shown = path.display().to_string();
        let expected = std::fs::read_to_string(path.with_extension("out"))
            .unwrap_or_else(|_| panic!("{shown} needs a matching .out file"))
            .replace("\r\n", "\n");

        let loaded = load(path.to_str().expect("utf-8 path"), &DiskFiles).expect("read example");
        let problems = loaded.check();
        assert!(
            problems.is_empty(),
            "{shown} has problems:\n{}",
            problems
                .iter()
                .map(|d| loaded.map.render(d))
                .collect::<String>()
        );

        let mut out = Vec::new();
        if let Err(problem) = doll_run::run(&loaded.program, &mut out) {
            panic!("{}", loaded.map.render(&problem));
        }
        assert_eq!(
            String::from_utf8(out).expect("utf-8"),
            expected,
            "output of {shown}"
        );

        for result in doll_run::run_tests(&loaded.program).expect("tests can start") {
            if let Some(problem) = result.problem {
                panic!(
                    "test \"{}\" in {shown} failed:\n{}",
                    result.name,
                    loaded.map.render(&problem)
                );
            }
        }
    }
    assert!(count >= 3, "expected example programs in {}", dir.display());
}
