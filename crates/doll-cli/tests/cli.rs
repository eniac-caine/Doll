//! The `doll` command end to end: `run`, `check` and `build`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DOLL: &str = env!("CARGO_BIN_EXE_doll");

/// A fresh folder for one test, removed when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("doll-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch folder");
        Scratch(dir)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).expect("write file");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn doll(args: &[&str]) -> Output {
    Command::new(DOLL).args(args).output().expect("run doll")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

#[test]
fn run_shows_the_output() {
    let shop = examples().join("shop.doll");
    let out = doll(&["run", shop.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "Free shipping\nTotal: 64.77 USD\n");
}

#[test]
fn check_reports_problems_and_fails() {
    let dir = Scratch::new("check");
    let bad = dir.file("bad.doll", "total is 10 USD + 5 EUR;\n");
    let out = doll(&["check", bad.to_str().unwrap()]);
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("Problem on line 1"), "{err}");
    assert!(err.contains("You can't add USD and EUR."), "{err}");
}

#[test]
fn build_makes_a_program_that_runs_on_its_own() {
    let dir = Scratch::new("build");
    let source = dir.file(
        "rates.doll",
        "formula monthly_rate(yearly as percent) {\n\
             if yearly < 0% { fail \"A rate can't be negative\"; }\n\
             answer yearly / 12;\n\
         }\n\
         show monthly_rate(6%) or else 0%;\n\
         show monthly_rate(-1%) or stop;\n",
    );
    let program = dir.0.join(format!("rates{}", std::env::consts::EXE_SUFFIX));
    let out = doll(&["build", source.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(program.exists(), "{} wasn't made", program.display());

    // The source can go: the program carries its own copy.
    std::fs::remove_file(&source).unwrap();
    let run = Command::new(&program)
        .output()
        .expect("run the built program");
    assert_eq!(text(&run.stdout), "0.5%\n");
    assert!(!run.status.success());
    let err = text(&run.stderr);
    assert!(err.contains("Problem on line 6 of rates.doll"), "{err}");
    assert!(
        err.contains("`monthly_rate` failed: A rate can't be negative"),
        "{err}"
    );
}

#[test]
fn build_refuses_a_program_with_problems() {
    let dir = Scratch::new("build-bad");
    let source = dir.file("bad.doll", "x is 5 USD + 1;\n");
    let out = doll(&["build", source.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("Nothing was built."));
    assert!(
        !dir.0
            .join(format!("bad{}", std::env::consts::EXE_SUFFIX))
            .exists()
    );
}

#[test]
fn build_with_output_path() {
    let dir = Scratch::new("build-out");
    let source = dir.file("a.doll", "show 1 + 1;\n");
    let target = dir.0.join(format!("two{}", std::env::consts::EXE_SUFFIX));
    let out = doll(&[
        "build",
        source.to_str().unwrap(),
        "--output",
        target.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let run = Command::new(&target)
        .output()
        .expect("run the built program");
    assert_eq!(text(&run.stdout), "2\n");
}
