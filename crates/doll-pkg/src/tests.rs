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
    let index = dir.join("index");
    fs::create_dir_all(index.join("packages")).unwrap();
    let err = resolve_with(
        &dir.join("g"),
        false,
        &index.to_string_lossy(),
        &dir.join("cache"),
    )
    .unwrap_err();
    assert!(
        err.contains("no package called `h` in the registry"),
        "{err}"
    );
}

#[test]
fn versions_and_requirements() {
    use registry::{Requirement, Version};
    let v = |s: &str| Version::parse(s).unwrap();
    let req = |s: &str| Requirement::parse(s).unwrap();
    assert_eq!(Version::parse("1.02.0"), None);
    assert_eq!(Version::parse("1.2"), None);
    assert_eq!(v("10.0.3").to_string(), "10.0.3");
    assert!(req("1.2").matches(v("1.2.0")));
    assert!(req("1.2").matches(v("1.9.4")));
    assert!(!req("1.2").matches(v("1.1.9")));
    assert!(!req("1.2").matches(v("2.0.0")));
    assert!(req("1").matches(v("1.0.0")) && !req("1").matches(v("2.0.0")));
    assert!(req("0.3").matches(v("0.3.7")) && !req("0.3").matches(v("0.4.0")));
    assert!(req("0.0.3").matches(v("0.0.3")) && !req("0.0.3").matches(v("0.0.4")));
    assert!(req("=1.2.3").matches(v("1.2.3")) && !req("=1.2.3").matches(v("1.2.4")));
    assert!(req("^1.2.3").matches(v("1.4.0")));
    assert_eq!(Requirement::parse("=1.2"), None);
    assert_eq!(Requirement::parse("one"), None);
    assert_eq!(Requirement::parse("1.2.3.4"), None);
}

#[test]
fn registry_dependencies() {
    if !git_available() {
        eprintln!("git isn't installed; skipping");
        return;
    }
    let dir = scratch("registry");
    let repo = dir.join("rates");
    package(&repo, "rates", "");
    run_git(&repo, &["init", "--quiet"]);
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "--quiet", "-m", "first"]);
    run_git(&repo, &["tag", "v1.2.0"]);
    write(
        &repo.join(MANIFEST),
        "[package]\nname = \"rates\"\nversion = \"1.3.0\"\n",
    );
    write(&repo.join(LIB), "shared rate is 6%;\n");
    run_git(&repo, &["commit", "--quiet", "-am", "second"]);
    run_git(&repo, &["tag", "v1.3.0"]);
    write(
        &repo.join(MANIFEST),
        "[package]\nname = \"rates\"\nversion = \"2.0.0\"\n",
    );
    run_git(&repo, &["commit", "--quiet", "-am", "third"]);
    run_git(&repo, &["tag", "v2.0.0"]);

    let url = repo.to_string_lossy().replace('\\', "/");
    let index = dir.join("index");
    let entry = registry::Entry {
        name: "rates".into(),
        description: "Central bank rates".into(),
        repository: url.clone(),
        versions: ["1.2.0", "1.3.0", "2.0.0"]
            .iter()
            .map(|v| registry::Release {
                version: registry::Version::parse(v).unwrap(),
                tag: format!("v{v}"),
                commit: None,
            })
            .collect(),
    };
    write(&index.join("packages/rates.toml"), &entry.to_toml());
    let location = index.to_string_lossy().into_owned();
    let cache = dir.join("cache");

    // "1.2" takes the newest compatible version: 1.3.0, not 2.0.0.
    let app = dir.join("app");
    package(&app, "app", "rates = \"1.2\"\n");
    let r = resolve_with(&app, false, &location, &cache).unwrap();
    assert_eq!(
        lib_text(&r.packages[0].dependencies["rates"]),
        "shared rate is 6%;"
    );
    let lock = fs::read_to_string(app.join(LOCK)).unwrap();
    assert!(lock.contains("version = \"1.3.0\""), "{lock}");
    assert!(lock.contains("?version=1.3.0#"), "{lock}");

    // Locked: the index isn't needed again.
    let gone = dir.join("no-index");
    let again = resolve_with(&app, false, &gone.to_string_lossy(), &dir.join("no-cache")).unwrap();
    assert_eq!(
        again.packages[0].dependencies["rates"],
        r.packages[0].dependencies["rates"]
    );

    // An exact version, and versions the registry doesn't have.
    package(&app, "app", "rates = \"=1.2.0\"\n");
    let exact = resolve_with(&app, false, &location, &cache).unwrap();
    assert_eq!(
        lib_text(&exact.packages[0].dependencies["rates"]),
        "shared rate is 5%;"
    );
    package(&app, "app", "rates = \"3\"\n");
    let err = resolve_with(&app, false, &location, &cache).unwrap_err();
    assert!(
        err.contains("the registry has 1.2.0, 1.3.0, 2.0.0"),
        "{err}"
    );
    package(&app, "app", "rates = \"soon\"\n");
    let err = resolve_with(&app, false, &location, &cache).unwrap_err();
    assert!(err.contains("isn't a version Doll understands"), "{err}");

    // A tag that moved since it was published is refused.
    let mut moved = entry.clone();
    for r in &mut moved.versions {
        r.commit = Some("0".repeat(40));
    }
    write(&index.join("packages/rates.toml"), &moved.to_toml());
    package(&app, "app", "rates = \"2\"\n");
    let err = resolve_with(&app, true, &location, &cache).unwrap_err();
    assert!(err.contains("won't use a tag that moved"), "{err}");

    // Search reads names and descriptions.
    let opened = registry::Index::open(&location, &cache, false).unwrap();
    assert_eq!(opened.search(&["bank".into()]).unwrap().len(), 1);
    assert!(opened.search(&["bonds".into()]).unwrap().is_empty());

    // Publishing: the entry for the tagged version, added to what the index has.
    assert!(
        registry::entry_to_publish(&repo, &opened)
            .unwrap_err()
            .contains("`origin`")
    );
    run_git(&repo, &["remote", "add", "origin", &url]);
    let err = registry::entry_to_publish(&repo, &opened).unwrap_err();
    assert!(err.contains("2.0.0 is already published"), "{err}");
    write(&index.join("packages/rates.toml"), &{
        let mut e = entry.clone();
        e.versions.truncate(2);
        e.to_toml()
    });
    let published = registry::entry_to_publish(&repo, &opened).unwrap();
    let newest = published.newest().unwrap();
    assert_eq!(newest.version.to_string(), "2.0.0");
    assert_eq!(
        newest.commit.as_deref().map(str::len),
        Some(newest_len(&repo))
    );
    assert_eq!(published.versions.len(), 3);
    write(
        &repo.join(MANIFEST),
        "[package]\nname = \"rates\"\nversion = \"2.1.0\"\n",
    );
    let err = registry::entry_to_publish(&repo, &opened).unwrap_err();
    assert!(err.contains("git tag v2.1.0"), "{err}");
}

/// How long the repository's commit names are: SHA-1 or SHA-256.
fn newest_len(repo: &Path) -> usize {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().len()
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
