//! Doll 0.10 end to end: lookups and `repeat at most … until`, loaded as a program is.

use doll_load::load_text;

fn problems(src: &str) -> Vec<String> {
    load_text("main.doll", src)
        .check()
        .into_iter()
        .map(|d| d.message)
        .collect()
}

fn has_problem(src: &str, part: &str) {
    let p = problems(src);
    assert!(
        p.iter().any(|m| m.contains(part)),
        "wanted {part:?} for {src}\ngot {p:#?}"
    );
}

fn output(src: &str) -> Result<String, String> {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {problems:#?}");
    let mut out = Vec::new();
    match doll_run::run(&loaded.program, &mut out) {
        Ok(()) => Ok(String::from_utf8(out).expect("utf-8")),
        Err(d) => Err(d.message),
    }
}

fn shows(src: &str, expected: &str) {
    assert_eq!(output(src).as_deref(), Ok(expected), "program: {src}");
}

const ACCOUNTS: &str = "choice Region is europe, americas;
record Account { id as text; owner as text; balance as money with 2 decimals; region as Region; }
accounts are (Account with id \"A-1\", owner \"Ana\", balance 1200 USD, region europe),
    (Account with id \"B-7\", owner \"Ben\", balance 350.5 USD, region americas);
";

#[test]
fn lookups_from_written_keys() {
    shows(
        "rates is lookup { \"EUR\" to 1.08; \"GBP\" to 1.27; };\nshow rates;\nshow lookup \"GBP\" in rates, lookup \"CHF\" in rates, lookup \"CHF\" in rates or else 1;",
        "lookup { \"EUR\" to 1.08; \"GBP\" to 1.27; }\n1.27 missing 1\n",
    );
    shows(
        "r is lookup { 2026 to 5%; 2027 to 6%; };\nshow keys of r, values of r, count of r, total of values of r;",
        "2026, 2027 5%, 6% 2 11%\n",
    );
    // Keys that are equal numbers are the same key, however they are written.
    shows(
        "r is lookup { 1.50 to \"a\"; };\nshow lookup 1.5 in r;",
        "a\n",
    );
    shows(
        "choice Side is buy, sell;\nsigns is lookup { buy to 1; sell to -1; };\nshow lookup sell in signs or stop;",
        "-1\n",
    );
    shows(
        "days is lookup { 2026-12-25 to \"Christmas\"; };\nshow lookup 2026-12-25 in days or else \"\", lookup 2026-12-24 in days is missing;",
        "Christmas yes\n",
    );
    // A value named `lookup` still works.
    shows("lookup is 5;\nshow lookup + 1, lookup;", "6 5\n");
}

#[test]
fn lookups_from_lists() {
    let src = format!(
        "{ACCOUNTS}by_id is accounts keyed by id;\nshow (lookup \"B-7\" in by_id or stop).owner, lookup \"Z\" in by_id is missing;\nshow keys of (accounts where region == europe) keyed by owner;"
    );
    shows(&src, "Ben yes\nAna\n");
    let src = format!("{ACCOUNTS}show count of accounts keyed by region;");
    shows(&src, "2\n");
}

#[test]
fn lookups_as_formula_inputs() {
    shows(
        "formula fee(region as text, amount as money, fees as lookup from text to percent) {\n    answer round amount * (lookup region in fees or else 1%) to 2 decimals;\n}\nshow fee(\"EU\", 250 EUR, lookup { \"EU\" to 2%; }), fee(\"XX\", 250 EUR, lookup { \"EU\" to 2%; });",
        "5.00 EUR 2.50 EUR\n",
    );
}

#[test]
fn lookup_mistakes() {
    has_problem(
        "r is lookup { \"EUR\" to 1; \"EUR\" to 2; };",
        "The key \"EUR\" is already in this lookup",
    );
    has_problem(
        "r is lookup { \"EUR\" to 1.08; \"GBP\" to 2 USD; };",
        "Every value of a lookup must be the same kind",
    );
    has_problem(
        "r is lookup { \"EUR\" to 1.08; };\nshow lookup 3 in r;",
        "The keys of this lookup are texts",
    );
    has_problem(
        "r is lookup { \"EUR\" to 1.08; };\nshow lookup \"EUR\" in r + 1;",
        "might be missing",
    );
    has_problem(
        "r is lookup { \"EUR\" to 1.08; };\nfor each k in r { show k; }",
        "this is a lookup",
    );
    has_problem(
        "r is lookup { 1.5 USD to 1; };",
        "needs keys that are numbers, text",
    );
    has_problem(
        "r is lookup { \"a\" to 1; };\nshow total of r;",
        "`total of` needs a list, but this is a lookup",
    );
    has_problem(
        "a is lookup { \"a\" to 1; };\nb is lookup { \"a\" to 1; };\nshow a == b;",
        "Lookups can't be compared",
    );
    has_problem(
        "x are 1, 2;\nshow lookup 1 in x;",
        "`lookup … in` needs a lookup",
    );
    has_problem(
        "realtime formula f(x as whole) { r is lookup { 1 to 2; }; answer x; }",
        "can't make a new list",
    );
    // Two items with one key.
    let src = "record A { id as text; }\nitems are (A with id \"x\"), (A with id \"x\");\nshow count of items keyed by id;";
    assert!(
        output(src)
            .unwrap_err()
            .contains("Two items have the key \"x\"")
    );
}

#[test]
fn repeat_until() {
    // Newton's method for the square root of 2.
    shows(
        "guess starts at 1;\nchange starts at 1;\nrepeat at most 50 times until change < 0.000000001 {\n    next is (guess + 2 / guess) / 2;\n    change becomes abs(next - guess);\n    guess becomes next;\n}\nshow round guess to 9 decimals;",
        "1.414213562\n",
    );
    // The condition comes first: already yes, the body never runs.
    shows(
        "n starts at 5;\nrepeat at most 3 times until n >= 5 { add 1 to n; }\nshow n;",
        "5\n",
    );
    // It is checked after the last pass too.
    shows(
        "n starts at 0;\nrepeat at most 3 times until n >= 3 { add 1 to n; }\nshow n;",
        "3\n",
    );
    shows(
        "n starts at 0;\nrepeat at most 3 times until n > 5 { add 1 to n; } otherwise { show \"gave up at\", n; }\nshow n;",
        "gave up at 3\n3\n",
    );
    let e =
        output("n starts at 0;\nrepeat at most 3 times until n > 5 { add 1 to n; }").unwrap_err();
    assert!(e.contains("ran 3 times, its limit"), "{e}");
    let e = output(
        "n starts at 0;\nlimit is 0 - 1;\nrepeat at most limit times until n > 5 { add 1 to n; }",
    )
    .unwrap_err();
    assert!(e.contains("zero or more"), "{e}");
    // An answer inside ends the formula.
    shows(
        "formula first_over(xs as list of decimal, level as decimal) {\n    i starts at 1;\n    repeat at most count of xs times until i > count of xs {\n        if item i of xs > level { answer item i of xs; }\n        add 1 to i;\n    }\n    answer 0;\n}\nxs are 1, 5, 9;\nshow first_over(xs, 4), first_over(xs, 10);",
        "5 0\n",
    );
}

#[test]
fn repeat_until_mistakes() {
    has_problem(
        "x starts at 1;\nrepeat at most 10 times until x > 5 { y is x + 1; }",
        "Nothing inside this loop changes `x`",
    );
    has_problem(
        "x starts at 1;\nrepeat at most 10 times until 1 > 5 { add 1 to x; }",
        "reads no named value",
    );
    has_problem(
        "x starts at 1;\nrepeat at most 10 times until x { add 1 to x; }",
        "A condition must be yes or no",
    );
    has_problem(
        "x starts at 1;\nrepeat at most 2.5 USD times until x > 3 { add 1 to x; }",
        "must be a whole number",
    );
    // A change in an inner loop counts.
    assert!(
        problems(
            "x starts at 1;\nrepeat at most 10 times until x > 5 { repeat 2 times { add 1 to x; } }"
        )
        .is_empty()
    );
}
