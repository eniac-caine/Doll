use super::*;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A new empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "doll-pkg-{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn package(dir: &Path, name: &str, deps: &str) {
    write(
        &dir.join(MANIFEST),
        &format!("[package]\nname = \"{name}\"\nversion = \"1.2.0\"\n\n[dependencies]\n{deps}"),
    );
    write(&dir.join(LIB), "shared rate is 5%;\n");
}

#[test]
fn names() {
    assert!(check_name("loan_tools").is_ok());
    assert!(check_name("Loans").unwrap_err().contains("lower-case"));
    assert!(check_name("2x").is_err());
    assert!(
        check_name("maths")
            .unwrap_err()
            .contains("standard library")
    );
    assert!(check_name("record").unwrap_err().contains("reserved"));
}

#[test]
fn manifests() {
    let dir = scratch("manifest");
    write(
        &dir.join(MANIFEST),
        "[package]\nname = \"app\"\n\n[dependencies]\n\
         a = { path = \"../a\" }\n\
         b = { git = \"https://example.com/b\", tag = \"v1\" }\n\
         c = \"2.1\"\n",
    );
    let m = read_manifest(&dir).unwrap();
    assert_eq!(m.name, "app");
    assert_eq!(m.version, "0.0.0");
    assert_eq!(
        m.dependencies,
        vec![
            ("a".into(), Source::Path("../a".into())),
            (
                "b".into(),
                Source::Git {
                    url: "https://example.com/b".into(),
                    reference: GitRef::Tag("v1".into())
                }
            ),
            ("c".into(), Source::Registry("2.1".into())),
        ]
    );
    write(
        &dir.join(MANIFEST),
        "[package]\nname = \"app\"\n[dependencies]\na = { path = \"x\", git = \"y\" }\n",
    );
    assert!(
        read_manifest(&dir)
            .unwrap_err()
            .contains("both `path` and `git`")
    );
    write(&dir.join(MANIFEST), "[package]\nversion = \"1\"\n");
    assert!(read_manifest(&dir).unwrap_err().contains("needs `name"));
    write(&dir.join(MANIFEST), "[package\n");
    assert!(
        read_manifest(&dir)
            .unwrap_err()
            .contains("isn't valid TOML")
    );
}

#[test]
fn new_packages_and_adding() {
    let dir = scratch("new");
    let app = create(&dir, "app").unwrap();
    assert!(app.join(LIB).is_file() && app.join(MAIN).is_file());
    assert!(create(&dir, "app").unwrap_err().contains("already exists"));
    package(&dir.join("tools"), "tools", "");
    add_dependency(&app, "tools", &Source::Path("../tools".into())).unwrap();
    let text = fs::read_to_string(app.join(MANIFEST)).unwrap();
    assert!(text.contains("tools = { path = \"../tools\" }"), "{text}");
    assert!(add_dependency(&app, "app", &Source::Path(".".into())).is_err());

    let r = resolve(&app, false).unwrap();
    assert_eq!(r.packages.len(), 2);
    assert_eq!(r.packages[0].name, "app");
    assert_eq!(r.packages[0].dependencies["tools"], app.join("../tools"));
    let lock = fs::read_to_string(app.join(LOCK)).unwrap();
    assert!(
        lock.contains("name = \"tools\"\nversion = \"1.2.0\"\nsource = \"path+../tools\""),
        "{lock}"
    );
}

#[test]
fn problems_while_resolving() {
    let dir = scratch("problems");
    package(&dir.join("a"), "a", "b = { path = \"../b\" }\n");
    package(&dir.join("b"), "b", "a = { path = \"../a\" }\n");
    assert!(
        resolve(&dir.join("a"), false)
            .unwrap_err()
            .contains("circle: a → b → a")
    );

    package(&dir.join("c"), "c", "d = { path = \"../nowhere\" }\n");
    assert!(
        resolve(&dir.join("c"), false)
            .unwrap_err()
            .contains("no doll.toml there")
    );

    package(&dir.join("e"), "e", "f = { path = \"../b\" }\n");
    assert!(
        resolve(&dir.join("e"), false)
            .unwrap_err()
            .contains("is called `b`, not `f`")
    );

    package(&dir.join("g"), "g", "h = \"1.0\"\n");
    assert!(
        resolve(&dir.join("g"), false)
            .unwrap_err()
            .contains("registry")
    );
}

/// A package's lib.doll, whatever line endings Git gave it.
fn lib_text(dir: &Path) -> String {
    fs::read_to_string(dir.join(LIB))
        .unwrap()
        .trim()
        .to_string()
}

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn run_git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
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
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn git_dependencies_are_locked() {
    if !git_available() {
        eprintln!("git isn't installed; skipping");
        return;
    }
    let dir = scratch("git");
    let repo = dir.join("rates");
    package(&repo, "rates", "");
    run_git(&repo, &["init", "--quiet"]);
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "--quiet", "-m", "first"]);
    run_git(&repo, &["tag", "v1"]);
    write(&repo.join(LIB), "shared rate is 6%;\n");
    run_git(&repo, &["commit", "--quiet", "-am", "second"]);

    let app = dir.join("app");
    package(
        &app,
        "app",
        "rates = { git = \"../rates\", tag = \"v1\" }\n",
    );
    let r = resolve(&app, false).unwrap();
    let rates = &r.packages[0].dependencies["rates"];
    assert_eq!(lib_text(rates), "shared rate is 5%;");
    let lock = fs::read_to_string(app.join(LOCK)).unwrap();
    assert!(lock.contains("?tag=v1#"), "{lock}");

    // Locked: the same commit again, without fetching.
    let again = resolve(&app, false).unwrap();
    assert_eq!(&again.packages[0].dependencies["rates"], rates);

    // Following the default branch gives the latest commit.
    package(&app, "app", "rates = { git = \"../rates\" }\n");
    let latest = resolve(&app, true).unwrap();
    let dir2 = &latest.packages[0].dependencies["rates"];
    assert_eq!(lib_text(dir2), "shared rate is 6%;");

    package(
        &app,
        "app",
        "rates = { git = \"../rates\", tag = \"v9\" }\n",
    );
    assert!(resolve(&app, false).unwrap_err().contains("no tag \"v9\""));
}
