//! Doll 0.6 end to end: native code, `realtime` formulas and parallel loops.

use doll_load::load_text;

/// Runs `src`, with native code or entirely in the interpreter.
fn output(src: &str, interpret_only: bool) -> Result<String, String> {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {problems:#?}");
    let mut out = Vec::new();
    let options = doll_run::Options {
        interpret_only,
        ..Default::default()
    };
    match doll_run::run_with(&loaded.program, &mut out, &options) {
        Ok(()) => Ok(String::from_utf8(out).expect("utf-8")),
        // What was shown before the problem counts too.
        Err(d) => Err(format!(
            "{} at {}..{} after {:?}",
            d.message,
            d.span.start,
            d.span.end,
            String::from_utf8_lossy(&out)
        )),
    }
}

/// Native code and the interpreter give exactly the same output or problem.
fn same(src: &str) -> Result<String, String> {
    let native = output(src, false);
    let interpreted = output(src, true);
    assert_eq!(native, interpreted, "program: {src}");
    native
}

fn native_names(src: &str) -> (Vec<String>, Vec<(String, String)>) {
    let loaded = load_text("main.doll", src);
    assert!(loaded.check().is_empty());
    let n = doll_run::compile_native(&loaded.program);
    (
        n.compiled_names().into_iter().map(String::from).collect(),
        n.interpreted.clone(),
    )
}

const FORMULAS: &str = "
realtime formula spread(bid as whole, ask as whole) {
    answer ask - bid;
}

realtime formula sum_squares(n as whole) {
    total starts at 0 as whole;
    for each i from 1 to n {
        add i * i to total;
    }
    answer total;
}

realtime formula grow(x as approximate, rate as approximate, years as whole) {
    v starts at x;
    repeat years times {
        v becomes v * (1 + rate);
    }
    answer v;
}

formula band(x as whole) {
    check x {
        when 0 { answer 0 as whole; }
        when 1 to 9 { answer 1 as whole; }
        when 10 to 99 { answer 2 as whole; }
        otherwise { }
    }
    if x < 0 { fail \"negative\"; }
    answer 3 as whole;
}

formula between(x as approximate, low as approximate, high as approximate) {
    answer x >= low and x <= high or not (low < high);
}

formula curve(x as approximate) {
    answer sqrt(x) + exp(x / 10) - power(x, 1.5) + x ^ 2 + abs(-x);
}

formula pick(a as whole, b as whole, c as whole) {
    answer max(a, b, c) - min(a, b) + quotient(a, 3) + remainder(b, 4) + abs(c);
}

formula halve(x as whole) {
    answer x as approximate / 2;
}

formula whole_of(x as approximate) {
    answer x as whole;
}

formula twice(x as whole) {
    answer spread(0 as whole, x) * 2;
}

formula money_formula(price as money) {
    answer price * 2;
}
";

#[test]
fn number_formulas_become_native_code() {
    let (compiled, interpreted) = native_names(FORMULAS);
    for f in [
        "spread",
        "sum_squares",
        "grow",
        "band",
        "between",
        "curve",
        "pick",
        "halve",
        "whole_of",
        "twice",
    ] {
        assert!(
            compiled.contains(&f.to_string()),
            "{f} isn't native: {interpreted:?}"
        );
    }
    assert_eq!(interpreted.len(), 1, "{interpreted:?}");
    assert_eq!(interpreted[0].0, "money_formula");
    assert!(
        interpreted[0].1.contains("input `price`"),
        "{interpreted:?}"
    );
}

#[test]
fn native_code_gives_the_interpreters_answers() {
    let calls = "
show spread(18_240 as whole, 18_243 as whole), sum_squares(1000 as whole), sum_squares(0 as whole);
show grow(100 as approximate, 0.05 as approximate, 10 as whole);
show band(0 as whole) or stop, band(5 as whole) or stop, band(42 as whole) or stop, band(1000 as whole) or stop;
show band(-3 as whole) or else 99 as whole;
show between(0.5 as approximate, 0 as approximate, 1 as approximate), between(2 as approximate, 0 as approximate, 1 as approximate);
show curve(2.25 as approximate), curve(0.1 as approximate);
show pick(7 as whole, -9 as whole, 3 as whole), pick(-7 as whole, 9 as whole, -3 as whole);
show halve(7 as whole), whole_of(42 as approximate), twice(21 as whole);
show money_formula(2.50 USD);
";
    let out = same(&format!("{FORMULAS}{calls}")).expect("runs");
    assert!(out.starts_with("3 333833500 0\n162.8894626777442"), "{out}");
}

#[test]
fn problems_are_the_interpreters_own() {
    for call in [
        "show sum_squares(10_000_000_000 as whole);",
        "show spread(-9_223_372_036_854_775_807 as whole, 9 as whole);",
        "show curve(-1 as approximate);",
        "show grow(1 as approximate, 10000000000 as approximate, 100 as whole);",
        "show band(-1 as whole) or stop;",
        // abs of the most negative whole number has no whole answer.
        "show pick(1 as whole, 2 as whole, -9_223_372_036_854_775_807 as whole - 1);",
        "show whole_of(2.5 as approximate);",
        "show grow(1 as approximate, 0.1 as approximate, -1 as whole);",
    ] {
        let result = same(&format!("{FORMULAS}{call}"));
        assert!(result.is_err(), "{call} should stop: {result:?}");
    }
}

#[test]
fn parallel_loops_give_the_sequential_result() {
    let src = "
record Loan { id as decimal; amount as money; months as decimal; }

formula payment(loan as Loan) {
    r is 0.5%;
    answer round loan.amount * r / (1 - (1 + r) ^ -loan.months) to 2 decimals;
}

items are 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20;
total starts at 0 USD;
count starts at 0 as whole;
for each i in items at the same time {
    loan is Loan with id i, amount i * 1000 USD, months i * 6;
    p is payment(loan);
    show i, p;
    add p to total;
    subtract 1 from count;
}
show total, count;
"
    .to_string();
    let parallel = same(&src).expect("runs");
    let sequential = output(&src.replace(" at the same time", ""), false).expect("runs");
    assert_eq!(parallel, sequential);
    assert!(
        parallel.starts_with("1 169.60 USD\n2 172.13 USD\n"),
        "{parallel}"
    );
    assert!(parallel.ends_with(" -20\n"), "{parallel}");
}

#[test]
fn a_problem_in_one_item_stops_after_the_items_before_it() {
    let src = "
xs are 4, 2, 0, 1, 5;
total starts at 0;
for each x in xs at the same time {
    show 100 / x;
    add x to total;
}
show total;
";
    // The same problem, at the same place (the sequential text is shorter, so its
    // position is 17 characters earlier).
    let parallel = same(src).unwrap_err();
    let sequential = output(&src.replace(" at the same time", ""), false).unwrap_err();
    assert!(
        parallel.starts_with("You can't divide by zero. at 87..94"),
        "{parallel}"
    );
    assert!(
        sequential.starts_with("You can't divide by zero. at 70..77"),
        "{sequential}"
    );
    // What was shown first: 100 / 4 and 100 / 2, written as `{:?}` shows them.
    let shown = r#"after "25\n50\n""#;
    assert!(parallel.ends_with(shown), "{parallel}");
    assert!(sequential.ends_with(shown), "{sequential}");
}

#[test]
fn parallel_monte_carlo_is_repeatable() {
    let src = "
use random;
seeds are 1, 2, 3, 4, 5, 6, 7, 8;
total starts at 0 as approximate;
for each s in seeds at the same time {
    g starts at random with seed s;
    sum starts at 0 as approximate;
    repeat 1000 times {
        sum becomes sum + next normal from g;
    }
    add sum to total;
}
show total;
";
    let first = same(src).expect("runs");
    assert_eq!(first, same(src).expect("runs"));
    assert_eq!(
        first,
        output(&src.replace(" at the same time", ""), false).unwrap()
    );
}
