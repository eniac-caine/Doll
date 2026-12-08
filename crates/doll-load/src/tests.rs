use super::*;

const LOANS: &str = "// loans.doll
shared record Loan {
    amount as money;
    yearly_rate as percent;
    months as whole;
}

shared formula monthly_payment(loan as Loan) {
    r is monthly_rate(loan.yearly_rate);
    growth is (1 + r) ^ loan.months;
    answer round loan.amount * r * growth / (growth - 1) to 2 decimals;
}

formula monthly_rate(yearly as percent) {
    answer yearly / 12;
}

shared max_term is 480 as whole;

shared choice Status is open, closed;
";

fn files(list: &[(&str, &str)]) -> MemoryFiles {
    let mut f = MemoryFiles::default();
    for (name, text) in list {
        f.files.insert(normalise(name), text.to_string());
    }
    f
}

/// The problems of a program made of `list`; the first file is the main one.
fn problems(list: &[(&str, &str)]) -> Vec<String> {
    let f = files(list);
    let loaded = load(list[0].0, &f).expect("main file exists");
    loaded
        .check()
        .into_iter()
        .map(|d| match d.help {
            Some(h) => format!("{} | {h}", d.message),
            None => d.message,
        })
        .collect()
}

fn ok(list: &[(&str, &str)]) {
    let p = problems(list);
    assert!(p.is_empty(), "{p:#?}");
}

fn one(list: &[(&str, &str)], needle: &str) {
    let p = problems(list);
    assert_eq!(p.len(), 1, "expected one problem, got {p:#?}");
    for part in needle.split(" | ") {
        assert!(p[0].contains(part), "expected {part:?} in {:?}", p[0]);
    }
}

#[test]
fn the_design_example() {
    ok(&[
        (
            "main.doll",
            "use \"loans.doll\";
            home is Loan with amount 200_000 USD, yearly_rate 6%, months 360;
            show monthly_payment(home), max_term;
            s is open;
            check s { when open { show 1; } when closed { show 2; } }",
        ),
        ("loans.doll", LOANS),
    ]);
}

#[test]
fn use_forms() {
    ok(&[
        (
            "app/main.doll",
            "use monthly_payment, Loan as L from \"lib/loans.doll\";
            home is L with amount 1000 USD, yearly_rate 6%, months 12;
            show monthly_payment(home);",
        ),
        ("app/lib/loans.doll", LOANS),
    ]);
    ok(&[
        (
            "main.doll",
            "use \"loans.doll\" as loans;
            home is loans.Loan with amount 1000 USD, yearly_rate 6%, months 12;
            show loans.monthly_payment(home), loans.max_term, loans.open;
            formula f(x as loans.Loan) { answer x.months; }
            show f(home);",
        ),
        ("loans.doll", LOANS),
    ]);
    // A choice brings its options.
    ok(&[
        (
            "main.doll",
            "use Status from \"loans.doll\"; s is closed; show s == open;",
        ),
        ("loans.doll", LOANS),
    ]);
}

#[test]
fn private_names_stay_private() {
    one(
        &[
            ("main.doll", "use monthly_rate from \"loans.doll\";"),
            ("loans.doll", LOANS),
        ],
        "`monthly_rate` isn't shared by loans.doll. | write `shared`",
    );
    one(
        &[
            ("main.doll", "use \"loans.doll\"; show monthly_rate(6%);"),
            ("loans.doll", LOANS),
        ],
        "There's no formula called `monthly_rate`.",
    );
    one(
        &[
            ("main.doll", "use monthly_paymnt from \"loans.doll\";"),
            ("loans.doll", LOANS),
        ],
        "loans.doll has no `monthly_paymnt`. | did you mean `monthly_payment`?",
    );
}

#[test]
fn problems_with_files() {
    one(
        &[("main.doll", "use \"nope.doll\";")],
        "Can't use \"nope.doll\": there is no such file (nope.doll).",
    );
    one(
        &[("a.doll", "use \"b.doll\";"), ("b.doll", "use \"a.doll\";")],
        "These files use each other in a circle: a.doll → b.doll → a.doll.",
    );
    one(
        &[
            ("main.doll", "use \"lib.doll\";"),
            ("lib.doll", "shared x is 1; show x;"),
        ],
        "lib.doll is used by another file, so it can only define things",
    );
    one(
        &[
            ("main.doll", "use \"a.doll\"; use \"b.doll\";"),
            ("a.doll", "shared rate is 1%;"),
            ("b.doll", "shared rate is 2%;"),
        ],
        "`rate` is brought in from both a.doll and b.doll.",
    );
    one(
        &[
            ("main.doll", "use \"a.doll\"; rate is 5%;"),
            ("a.doll", "shared rate is 1%;"),
        ],
        "`rate` is defined in this file as a value and is also brought in from a.doll.",
    );
    // A problem in a used file is reported in that file.
    let f = files(&[
        ("main.doll", "use \"a.doll\";\nshow 1;"),
        (
            "a.doll",
            "shared formula f(x) {\n    answer x + 1 USD;\n}\nshared y is f(5 EUR);",
        ),
    ]);
    let loaded = load("main.doll", &f).unwrap();
    let p = loaded.check();
    assert_eq!(p.len(), 1, "{p:?}");
    let shown = loaded.map.render(&p[0]);
    assert!(shown.starts_with("Problem on line 2 of a.doll:"), "{shown}");
    assert!(shown.contains("You can't add EUR and USD."), "{shown}");
}

#[test]
fn same_names_in_different_files_dont_clash() {
    ok(&[
        (
            "main.doll",
            "use \"a.doll\" as a;
            formula helper(x) { answer x * 2; }
            show helper(1), a.double(2);",
        ),
        (
            "a.doll",
            "formula helper(x) { answer x + x; }
            shared formula double(x) { answer helper(x); }",
        ),
    ]);
}

#[test]
fn standard_modules() {
    ok(&[("main.doll", "use maths; show sin(pi / 6), sqrt(2), ln(10);")]);
    ok(&[("main.doll", "use sin from maths; show sin(1);")]);
    ok(&[(
        "main.doll",
        "use maths as m; show m.cos(0), m.factorial(5);",
    )]);
    ok(&[(
        "main.doll",
        "use finance; p is pmt(0.5%, 360, 200_000 USD); show round p to 2 decimals;",
    )]);
    ok(&[("main.doll", "use maths; use stats; show normal_cdf(1.96);")]);
    one(
        &[("main.doll", "show sin(1);")],
        "`sin` comes from module `maths`. | add `use maths;`",
    );
    one(
        &[("main.doll", "use magic;")],
        "There's no standard module called `magic`.",
    );
    one(
        &[("main.doll", "use text;")],
        "Module `text` isn't available yet: it arrives in Doll a later version.",
    );
    one(
        &[("main.doll", "rng starts at random with seed 1;")],
        "`random with seed` comes from module `random`. | add `use random;`",
    );
    one(
        &[(
            "main.doll",
            "xs are 1, 2, 3; show standard deviation of xs;",
        )],
        "`standard deviation of` comes from module `stats`.",
    );
    ok(&[(
        "main.doll",
        "use stats; xs are 1, 2, 3; show standard deviation of xs, median of xs;",
    )]);
    one(
        &[("main.doll", "use maths; use finance;")],
        "`gamma` is brought in from both module `maths` and module `finance`.",
    );
    ok(&[(
        "main.doll",
        "use maths; use black_scholes, call from finance; show gamma(5);",
    )]);
}

#[test]
fn shared_records_and_options_from_modules() {
    ok(&[(
        "main.doll",
        "use finance;
        price is black_scholes(call, 100 USD, 105 USD, 5%, 20%, 1);
        plan are amortisation(1000 USD, 1%, 3);
        for each row in plan { show row.number, row.balance; }",
    )]);
}

#[test]
fn modules_for_04_phrases() {
    one(
        &[("main.doll", "xs are 1, 2, 3; show cumulative total of xs;")],
        "`cumulative total of` comes from module `signal`. | add `use signal;`",
    );
    ok(&[(
        "main.doll",
        "use signal; xs are 1, 2, 3; show cumulative total of xs;",
    )]);
    one(
        &[(
            "main.doll",
            "m is matrix { 1, 2; 3, 4; }; show covariance matrix of m;",
        )],
        "`covariance matrix of` comes from module `stats`.",
    );
    ok(&[(
        "main.doll",
        "use cholesky from matrix; m is matrix { 4, 2; 2, 3; }; l is cholesky(m) or stop; show l;",
    )]);
    one(
        &[(
            "main.doll",
            "m is matrix { 4, 2; 2, 3; }; show cholesky(m) or stop;",
        )],
        "`cholesky` comes from module `matrix`.",
    );
    // A bound variable can't hide a name from another file.
    one(
        &[
            (
                "main.doll",
                "use \"a.doll\"; show derivative of rate * 2 by rate at 1;",
            ),
            ("a.doll", "shared rate is 5%;"),
        ],
        "`rate` already means something brought in from a.doll.",
    );
}

fn packages(list: &[(&str, &[(&str, &str)])]) -> Packages {
    Packages {
        roots: list
            .iter()
            .map(|(dir, deps)| PackageRoot {
                dir: dir.to_string(),
                deps: deps
                    .iter()
                    .map(|(n, d)| (n.to_string(), d.to_string()))
                    .collect(),
            })
            .collect(),
    }
}

fn package_problems(list: &[(&str, &str)], pkgs: &Packages) -> Vec<String> {
    let f = files(list);
    load_with(list[0].0, &f, pkgs)
        .expect("main file exists")
        .check()
        .into_iter()
        .map(|d| match d.help {
            Some(h) => format!("{} | {h}", d.message),
            None => d.message,
        })
        .collect()
}

#[test]
fn packages_are_used_like_modules() {
    let pkgs = packages(&[
        ("app", &[("loans", "../loans")]),
        ("../loans", &[("rates", "../loans/vendor/rates")]),
        ("../loans/vendor/rates", &[]),
    ]);
    let program = [
        (
            "app/main.doll",
            "use loans; use loans as l; use monthly_payment as pay from loans;
             home is Loan with amount 200_000 USD, yearly_rate 6%, months 360;
             show monthly_payment(home), l.monthly_payment(home), pay(home), l.base;",
        ),
        (
            "../loans/lib.doll",
            &*format!(
                "use rates; use \"helpers.doll\";\n{LOANS}\nshared base is rates_base + bump;"
            ),
        ),
        ("../loans/helpers.doll", "shared bump is 1%;"),
        ("../loans/vendor/rates/lib.doll", "shared rates_base is 4%;"),
    ];
    let p = package_problems(&program, &pkgs);
    assert!(p.is_empty(), "{p:#?}");

    // A package's own dependencies aren't visible to the program that uses it.
    let p = package_problems(
        &[
            ("app/main.doll", "use rates; show rates_base;"),
            ("../loans/vendor/rates/lib.doll", "shared rates_base is 4%;"),
        ],
        &pkgs,
    );
    assert!(
        p[0].contains("There's no standard module or package called `rates`"),
        "{p:#?}"
    );

    // A package without lib.doll.
    let p = package_problems(&[("app/main.doll", "use loans;")], &pkgs);
    assert!(
        p[0].contains("Can't use package `loans`: its lib.doll can't be read"),
        "{p:#?}"
    );
}

#[test]
fn used_files_never_read_data() {
    one(
        &[
            ("main.doll", "use \"data.doll\"; show count of xs;"),
            (
                "data.doll",
                "shared xs are read from \"x.csv\" as decimal or stop;",
            ),
        ],
        "A file that other files use can't read data",
    );
}
