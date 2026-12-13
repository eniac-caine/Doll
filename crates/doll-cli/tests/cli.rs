//! The `doll` command end to end: `run`, `check`, `test`, `build` and packages.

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

#[test]
fn test_runs_a_programs_tests() {
    let mortgage = examples().join("mortgage.doll");
    let out = doll(&["test", mortgage.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let shown = text(&out.stdout);
    assert!(
        shown.contains("✓ the schedule pays off the loan"),
        "{shown}"
    );
    assert!(shown.ends_with("3 tests passed\n"), "{shown}");

    let dir = Scratch::new("test-fail");
    let source = dir.file(
        "t.doll",
        "x is 2;\ntest \"x is three\" {\n    expect x == 3;\n}\n",
    );
    let out = doll(&["test", source.to_str().unwrap()]);
    assert!(!out.status.success());
    let shown = text(&out.stdout);
    assert!(shown.contains("✗ x is three"), "{shown}");
    assert!(
        shown.contains("the left side is 2 and the right side is 3"),
        "{shown}"
    );
    assert!(shown.ends_with("0 tests passed, 1 failed\n"), "{shown}");
}

#[test]
fn build_carries_every_file_of_the_program() {
    let dir = Scratch::new("build-modules");
    std::fs::create_dir_all(dir.0.join("lib")).unwrap();
    dir.file(
        "lib/tax.doll",
        "shared formula with_tax(amount as money) { answer amount * (1 + 18%); }\n",
    );
    let source = dir.file(
        "main.doll",
        "use \"lib/tax.doll\";\nshow with_tax(100 INR);\n",
    );
    let program = dir.0.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    let out = doll(&["build", source.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    std::fs::remove_dir_all(dir.0.join("lib")).unwrap();
    std::fs::remove_file(&source).unwrap();
    let run = Command::new(&program)
        .output()
        .expect("run the built program");
    assert_eq!(text(&run.stdout), "118.00 INR\n", "{}", text(&run.stderr));
}

/// Runs doll in folder `dir`.
fn doll_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(DOLL)
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run doll")
}

fn succeeds(out: &Output) -> String {
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout)
}

#[test]
fn packages_from_folders() {
    let dir = Scratch::new("packages");
    succeeds(&doll_in(&dir.0, &["new", "loan_tools"]));
    succeeds(&doll_in(&dir.0, &["new", "loan_app"]));
    let app = dir.0.join("loan_app");
    // A new package runs and tests with no file named.
    assert_eq!(succeeds(&doll_in(&app, &["run"])), "1 + 1 = 2\n");
    assert!(succeeds(&doll_in(&app, &["test"])).contains("✓ adding works"));

    std::fs::write(
        app.join("main.doll"),
        "use loan_tools as tools;\nshow tools.monthly_payment(100_000 USD, 5%, 360);\n",
    )
    .unwrap();
    let out = doll_in(&app, &["run"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("add it with `doll add loan_tools"));

    let added = succeeds(&doll_in(
        &app,
        &["add", "loan_tools", "--path", "../loan_tools"],
    ));
    assert!(added.contains("Added `loan_tools`"), "{added}");
    let lock = std::fs::read_to_string(app.join("doll.lock")).unwrap();
    assert!(lock.contains("source = \"path+../loan_tools\""), "{lock}");
    assert_eq!(succeeds(&doll_in(&app, &["run"])), "536.82 USD\n");
    // From another folder, with the file named.
    assert_eq!(
        succeeds(&doll_in(&dir.0, &["run", "loan_app/main.doll"])),
        "536.82 USD\n"
    );
    assert!(succeeds(&doll_in(&dir.0, &["check", "loan_app/main.doll"])).contains("No problems"));

    // A dependency that isn't a package leaves doll.toml as it was.
    let before = std::fs::read_to_string(app.join("doll.toml")).unwrap();
    let out = doll_in(&app, &["add", "nothing", "--path", "../nowhere"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("doll.toml is unchanged"));
    assert_eq!(
        std::fs::read_to_string(app.join("doll.toml")).unwrap(),
        before
    );

    // A built program carries its packages and reads data next to itself.
    std::fs::write(
        app.join("main.doll"),
        "use loan_tools as tools;\n\
         amounts are read from \"loans.csv\" as money in USD or stop;\n\
         for each a in amounts { show tools.monthly_payment(a, 5%, 360); }\n",
    )
    .unwrap();
    succeeds(&doll_in(&app, &["build", "--output", "../dist/loans.exe"]));
    std::fs::write(dir.0.join("dist/loans.csv"), "amount\n100000\n").unwrap();
    let built = Command::new(dir.0.join("dist/loans.exe"))
        .current_dir(&dir.0)
        .output()
        .unwrap();
    assert_eq!(succeeds(&built), "536.82 USD\n");
}

#[test]
fn package_commands_need_a_package() {
    let dir = Scratch::new("no-package");
    let out = doll_in(&dir.0, &["run"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("needs a file"));
    let out = doll_in(&dir.0, &["add", "x", "--path", "y"]);
    assert!(text(&out.stderr).contains("works inside a package"));
    let out = doll_in(&dir.0, &["new", "Bad-Name"]);
    assert!(text(&out.stderr).contains("can't be a package name"));
    let out = doll_in(&dir.0, &["new", "finance"]);
    assert!(text(&out.stderr).contains("standard library module"));
}

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Doll",
            "-c",
            "user.email=doll@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn packages_from_git() {
    let dir = Scratch::new("git-packages");
    if !git(&dir.0, &["--version"]) {
        eprintln!("git isn't installed; skipping");
        return;
    }
    succeeds(&doll_in(&dir.0, &["new", "rates"]));
    let rates = dir.0.join("rates");
    std::fs::write(rates.join("lib.doll"), "shared base_rate is 4%;\n").unwrap();
    assert!(git(&rates, &["init", "--quiet"]));
    assert!(git(&rates, &["add", "."]));
    assert!(git(&rates, &["commit", "--quiet", "-m", "first"]));
    assert!(git(&rates, &["tag", "v1"]));

    succeeds(&doll_in(&dir.0, &["new", "app"]));
    let app = dir.0.join("app");
    std::fs::write(app.join("main.doll"), "use rates;\nshow base_rate;\n").unwrap();
    succeeds(&doll_in(
        &app,
        &["add", "rates", "--git", "../rates", "--tag", "v1"],
    ));
    assert_eq!(succeeds(&doll_in(&app, &["run"])), "4%\n");
    let lock = std::fs::read_to_string(app.join("doll.lock")).unwrap();
    assert!(lock.contains("?tag=v1#"), "{lock}");

    // New commits don't change a locked build until `doll update`.
    std::fs::write(rates.join("lib.doll"), "shared base_rate is 5%;\n").unwrap();
    assert!(git(&rates, &["commit", "--quiet", "-am", "second"]));
    assert!(git(&rates, &["tag", "-f", "v1"]));
    assert_eq!(succeeds(&doll_in(&app, &["run"])), "4%\n");
    succeeds(&doll_in(&app, &["update"]));
    assert_eq!(succeeds(&doll_in(&app, &["run"])), "5%\n");
}

#[test]
fn the_example_package_runs() {
    let app = examples().join("packages/loan_app");
    let expected = std::fs::read_to_string(app.join("main.out"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(succeeds(&doll_in(&app, &["run"])), expected);
    let tests = succeeds(&doll_in(&app, &["test"]));
    assert!(tests.contains("2 tests passed"), "{tests}");
}

#[test]
fn native_code_and_the_interpreter_agree() {
    let trading = examples().join("trading.doll");
    let path = trading.to_str().unwrap();
    let native = succeeds(&doll(&["run", path]));
    let interpreted = succeeds(&doll(&["run", "--interpret", path]));
    assert_eq!(native, interpreted);
    assert!(native.contains("Net exposure: 100.00 USD"), "{native}");

    let dir = Scratch::new("native-build");
    let out = dir.0.join("trading.exe");
    let built = succeeds(&doll(&["build", path, "--output", out.to_str().unwrap()]));
    assert!(
        built.contains("3 formulas run as native machine code."),
        "{built}"
    );
    let run = Command::new(&out).output().unwrap();
    assert_eq!(succeeds(&run), native);
}

#[test]
fn doll_on_its_own_welcomes() {
    for args in [&[][..], &["welcome"][..]] {
        let out = succeeds(&doll(args));
        assert!(out.contains(r"|____/   \___/  |_____| |_____|"), "{out}");
        assert!(out.contains(&format!("doll {} is installed", env!("CARGO_PKG_VERSION"))));
        assert!(out.contains("doll hello"));
        assert!(out.contains("1 + 1 = 2"));
        // Not a terminal, so no colour codes and no leftover colour tags.
        assert!(!out.contains('\x1b') && !out.contains("{c}"), "{out}");
    }
    assert!(succeeds(&doll(&["upgrade"])).contains("install.sh"));
    assert!(succeeds(&doll(&["help"])).starts_with("Usage: doll"));
}

#[test]
fn the_welcome_examples_do_what_it_says() {
    let dir = Scratch::new("welcome-examples");
    let file = dir.file(
        "try.doll",
        "show 0.1 + 0.2;\nlatte is 4.50 USD;\nshow latte * 3;\n",
    );
    assert_eq!(
        succeeds(&doll(&["run", file.to_str().unwrap()])),
        "0.3\n13.50 USD\n"
    );
    let file = dir.file("oops.doll", "oops is 10 USD + 5 EUR;\n");
    assert!(!doll(&["run", file.to_str().unwrap()]).status.success());
}

#[test]
fn hello_makes_a_first_program_and_runs_it() {
    let dir = Scratch::new("hello");
    let out = succeeds(&doll_in(&dir.0, &["hello"]));
    assert!(
        out.contains("1 + 1 = 2\n3 lattes: 13.50 USD\n0.1 + 0.2 = 0.3\n"),
        "{out}"
    );
    assert!(dir.0.join("hello.doll").is_file());

    // A second time it leaves the file alone.
    std::fs::write(dir.0.join("hello.doll"), "show \"mine\";\n").unwrap();
    let out = succeeds(&doll_in(&dir.0, &["hello"]));
    assert!(
        out.contains("already here") && out.contains("mine"),
        "{out}"
    );

    // `doll run hello` finds hello.doll, even beside a folder called hello.
    std::fs::create_dir(dir.0.join("hello")).unwrap();
    assert_eq!(succeeds(&doll_in(&dir.0, &["run", "hello"])), "mine\n");
}

#[test]
fn run_explains_what_it_could_not_find() {
    let dir = Scratch::new("not-found");
    dir.file("shop.doll", "show 1;\n");
    std::fs::create_dir(dir.0.join("stuff")).unwrap();
    let err = text(&doll_in(&dir.0, &["run"]).stderr);
    assert!(
        err.contains("doll hello") && err.contains("shop.doll"),
        "{err}"
    );
    let err = text(&doll_in(&dir.0, &["run", "nope"]).stderr);
    assert!(
        err.contains("Can't find `nope`") && err.contains("shop.doll"),
        "{err}"
    );
    let err = text(&doll_in(&dir.0, &["run", "stuff"]).stderr);
    assert!(
        err.contains("is a folder") && !err.contains("Usage:"),
        "{err}"
    );
    succeeds(&doll_in(&dir.0, &["new", "app"]));
    let err = text(&doll_in(&dir.0, &["new", "app"]).stderr);
    assert!(err.contains("doll new app_app"), "{err}");
    assert_eq!(succeeds(&doll_in(&dir.0, &["run", "app"])), "1 + 1 = 2\n");
}

#[test]
fn fmt_lays_out_files_and_check_only_reports() {
    let dir = Scratch::new("fmt");
    dir.file("a.doll", "show  1+1 ;\n");
    std::fs::create_dir(dir.0.join(".doll")).unwrap();
    dir.file(".doll/skip.doll", "show  2;\n");

    let out = doll_in(&dir.0, &["fmt", "--check"]);
    assert!(!out.status.success());
    assert!(
        text(&out.stdout).contains("a.doll isn't formatted"),
        "{}",
        text(&out.stdout)
    );
    assert_eq!(
        std::fs::read_to_string(dir.0.join("a.doll")).unwrap(),
        "show  1+1 ;\n"
    );

    succeeds(&doll_in(&dir.0, &["fmt"]));
    assert_eq!(
        std::fs::read_to_string(dir.0.join("a.doll")).unwrap(),
        "show 1 + 1;\n"
    );
    // Hidden folders, where Git dependencies live, are left alone.
    assert_eq!(
        std::fs::read_to_string(dir.0.join(".doll/skip.doll")).unwrap(),
        "show  2;\n"
    );
    assert!(succeeds(&doll_in(&dir.0, &["fmt", "--check"])).contains("already formatted"));

    dir.file("bad.doll", "show \"open;\n");
    assert!(!doll_in(&dir.0, &["fmt", "bad.doll"]).status.success());
}

#[test]
fn lsp_answers_an_editor() {
    use std::io::{BufRead, BufReader, Read, Write};
    let mut server = Command::new(DOLL)
        .arg("lsp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("start doll lsp");
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let mut send = |body: &str| {
        write!(input, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        input.flush().unwrap();
    };
    send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#);
    let mut length = 0;
    loop {
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        if let Some(n) = line.strip_prefix("Content-Length: ") {
            length = n.trim().parse().unwrap();
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    output.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();
    assert!(
        body.contains("hoverProvider") && body.contains("documentFormattingProvider"),
        "{body}"
    );
    send(r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#);
    send(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#);
    send(r#"{"jsonrpc":"2.0","method":"exit"}"#);
    drop(send);
    drop(input);
    assert!(server.wait().unwrap().success());
}

#[test]
fn write_makes_files_that_read_back_exactly() {
    let dir = Scratch::new("write");
    dir.file(
        "sales.csv",
        "month,region,amount,discount,paid\n2026-01-31,EU,\"1,200.50\",5%,yes\n2026-02-28,US,0.10,,no\n2026-03-31,\"Rivera, A.\",123456789012345678.25,2.5%,yes\n",
    );
    let program = dir.file(
        "main.doll",
        r#"record Sale {
    month as date;
    region as text;
    amount as money with 2 decimals;
    discount as percent or missing;
    paid as yes_no;
}
sales are read from "sales.csv" as Sale in EUR or stop;
ranked are sales sorted by amount descending;
write ranked to "out/ranked.csv";
write ranked to "out/ranked.xlsx" sheet "Ranked";
write ranked to "out/shop.db" table "ranked";
write sales where amount > 1_000_000_000_000_000_000 EUR to "out/none.db" table "none";
write each amount in sales to "out/amounts.tsv" column "amount";
files are "out/ranked.csv", "out/ranked.xlsx";
for each file in files {
    back are read from file as Sale in EUR or stop;
    show count of back, total of amount in back, (first of back or stop).region;
}
back are read from "out/shop.db" as Sale in EUR table "ranked" or stop;
show total of amount in back, (last of back or stop).discount;
none are read from "out/none.db" as Sale in EUR table "none" or stop;
show count of none;
"#,
    );
    let out = doll(&["run", program.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let total = "123456789012346878.85 EUR";
    assert_eq!(
        text(&out.stdout),
        format!("3 {total} Rivera, A.\n3 {total} Rivera, A.\n{total} missing\n0\n")
    );
    let csv = std::fs::read_to_string(dir.0.join("out/ranked.csv")).unwrap();
    assert_eq!(
        csv.lines().take(2).collect::<Vec<_>>(),
        [
            "month,region,amount,discount,paid",
            "2026-03-31,\"Rivera, A.\",123456789012345678.25,2.5%,yes"
        ]
    );
    let tsv = std::fs::read_to_string(dir.0.join("out/amounts.tsv")).unwrap();
    assert_eq!(tsv, "amount\n1200.50\n0.10\n123456789012345678.25\n");
    // Nothing is left half-written.
    let leftovers: Vec<_> = std::fs::read_dir(dir.0.join("out"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains("doll-writing"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    // A workbook with other sheets isn't replaced, and the program says why.
    let again = dir.file(
        "again.doll",
        "xs are 1, 2;\nwrite xs to \"out/ranked.xlsx\" sheet \"Other\";\n",
    );
    let out = doll(&["run", again.to_str().unwrap()]);
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("also has the sheet \"Ranked\""), "{err}");
    assert!(dir.0.join("out/ranked.xlsx").exists());
}
